//! Complete query operation: validate first, bind values, reuse one connection,
//! enforce deadlines and release cancellation registrations before returning.
mod timer;
use crate::execution_policy::{authorize, split_sql};
use crate::query::{NativeFlags, NativeKind, native_target};
use crate::{Credentials, QueryError, QueryService};
use serde_json::Value;
#[cfg(test)]
use std::{sync::mpsc, time::Duration};
use superlink_domain::{Execution, Family, Profile, ResultSet, resolve};
use superlink_drivers::{
    DriverSession, NativeClickHouse, NativeElasticsearch, NativeMysql, NativePostgres,
    NativeSqlite, QueryCancel,
};
use timer::Timer;

pub(crate) enum Connection {
    Sqlite(NativeSqlite),
    Postgres(NativePostgres),
    Mysql(NativeMysql),
    ClickHouse(NativeClickHouse),
    Elasticsearch(NativeElasticsearch),
    Agent(DriverSession),
}

impl Connection {
    pub(crate) fn transactional(&self) -> bool {
        match self {
            Self::Sqlite(_) | Self::Postgres(_) | Self::Mysql(_) => true,
            Self::Agent(agent) => agent.has_sql_session(),
            _ => false,
        }
    }
    pub(crate) fn query_bounded(
        &mut self,
        sql: &str,
        args: &[Value],
        limit: u32,
        memory: &mut superlink_drivers::budget::ResultBudget,
        cancel: &QueryCancel,
    ) -> Result<ResultSet, QueryError> {
        if let Self::Sqlite(driver) = self {
            return Ok(driver.query_with_budget(sql, args, limit, memory)?);
        }
        let mut result = self.query(sql, args, limit)?;
        check_cancel(cancel)?;
        let allowed = result
            .rows
            .iter()
            .take_while(|row| memory.accept(row))
            .count();
        if allowed < result.rows.len() {
            result.rows.truncate(allowed);
            result.truncated = true;
        }
        Ok(result)
    }

    pub(crate) fn query(
        &mut self,
        sql: &str,
        args: &[Value],
        limit: u32,
    ) -> Result<ResultSet, QueryError> {
        Ok(match self {
            Self::Sqlite(d) => d.query(sql, args, limit)?,
            Self::Postgres(d) => d.query(sql, args, limit)?,
            Self::Mysql(d) => d.query(sql, args, limit)?,
            Self::ClickHouse(d) => d.query(sql, args, limit)?,
            Self::Elasticsearch(d) => d.query(sql, args, limit)?,
            Self::Agent(d) => {
                let family = superlink_domain::resolve(d.kind())
                    .map(|d| d.family)
                    .unwrap_or(superlink_domain::Family::Sql);
                if family == Family::Search {
                    return Ok(d.elasticsearch_console(sql)?);
                }
                let first = superlink_sql::tokenize(sql)
                    .into_iter()
                    .find(|t| {
                        !matches!(t.kind, superlink_sql::TokenKind::Comment)
                            && !t.text.trim().is_empty()
                    })
                    .map(|t| t.text.to_ascii_uppercase())
                    .unwrap_or_default();
                let write = if family == superlink_domain::Family::Sql {
                    !matches!(
                        first.as_str(),
                        "SELECT"
                            | "WITH"
                            | "SHOW"
                            | "DESCRIBE"
                            | "DESC"
                            | "EXPLAIN"
                            | "PRAGMA"
                            | "VALUES"
                    ) && !sql.to_ascii_uppercase().contains("RETURNING")
                } else {
                    matches!(family, superlink_domain::Family::Message)
                        && serde_json::from_str::<Value>(sql).is_ok_and(|v| {
                            v.get("publish").is_some()
                                || v.get("op").and_then(Value::as_str).is_some_and(|op| {
                                    matches!(op, "publish" | "send" | "delete" | "ack")
                                })
                        })
                };
                if write {
                    d.exec(sql, args)?
                } else {
                    d.query(sql, args, limit)?
                }
            }
        })
    }
}

pub(crate) struct Operation {
    cancel: QueryCancel,
    timer: Option<Timer>,
}

impl Operation {
    // A socket timeout can beat dispatch of the watchdog interrupt.
    // Recheck the original budget before starting another blocking call.
    pub(crate) fn check(&self) -> Result<&QueryCancel, QueryError> {
        if self.timer.as_ref().is_some_and(Timer::expired) {
            return Err(QueryError::Cancelled);
        }
        check_cancel(&self.cancel)?;
        Ok(&self.cancel)
    }

    pub(crate) fn new(cancel: &QueryCancel, seconds: u32) -> Self {
        cancel.begin();
        Self {
            cancel: cancel.clone(),
            timer: (seconds > 0).then(|| Timer::start(cancel, seconds)),
        }
    }
}

impl Drop for Operation {
    fn drop(&mut self) {
        drop(self.timer.take());
        self.cancel.clear();
        self.cancel.finish();
    }
}

impl QueryService {
    pub fn execute_request(
        &self,
        profile: &Profile,
        credentials: &Credentials,
        request: &Execution,
        cancel: &QueryCancel,
    ) -> Result<Vec<ResultSet>, QueryError> {
        self.execute_inner(profile, credentials, request, cancel, None)
    }

    /// Deliver owned prefixes for a single result-producing read. The final
    /// ResultSet contains its metadata and only the unsent tail. Discard all
    /// prefixes on error. Returning false stops the request without replay.
    pub fn execute_progress(
        &self,
        profile: &Profile,
        credentials: &Credentials,
        request: &Execution,
        cancel: &QueryCancel,
        mut deliver: impl FnMut(ResultSet) -> bool,
    ) -> Result<Vec<ResultSet>, QueryError> {
        let mut send = |chunk| {
            if cancel.is_cancelled() {
                return false;
            }
            if !deliver(chunk) {
                cancel.cancel();
                return false;
            }
            !cancel.is_cancelled()
        };
        self.execute_inner(profile, credentials, request, cancel, Some(&mut send))
    }

    fn execute_inner(
        &self,
        profile: &Profile,
        credentials: &Credentials,
        request: &Execution,
        cancel: &QueryCancel,
        deliver: Option<&mut dyn FnMut(ResultSet) -> bool>,
    ) -> Result<Vec<ResultSet>, QueryError> {
        if request.revision != 0 && request.revision != profile.revision {
            return Err(QueryError::Policy("连接配置已修改，请重新执行".into()));
        }
        let mut current = profile.clone();
        crate::scope::apply(&mut current.config, &request.scope).map_err(QueryError::Policy)?;
        let dialect = current.sql_dialect();
        let sql_family = resolve(&current.config.kind)
            .map(|d| d.family == Family::Sql)
            .unwrap_or(true);
        let statements = if sql_family {
            split_sql(&request.text, dialect).map_err(QueryError::Policy)?
        } else if request.text.trim().is_empty() {
            return Err(QueryError::Empty);
        } else {
            vec![request.text.clone()]
        };
        let batch = crate::batch::Batch::prepare(request, dialect, &statements)?;
        for sql in &statements {
            authorize(&current, sql, request.write, &request.action).map_err(QueryError::Policy)?;
        }
        if !request.args.is_empty() && statements.len() != 1 {
            return Err(QueryError::Policy("绑定参数时请选中一条语句执行".into()));
        }
        // Only SQL accepts placeholder binding. Redis keys and JSON commands
        // can contain literal colons, including ones followed by identifiers.
        let prepared = if sql_family {
            statements
                .iter()
                .map(|sql| bind_named(sql, dialect, &request.parameters))
                .collect::<Result<Vec<_>, _>>()
                .map_err(QueryError::Policy)?
        } else {
            if !request.parameters.is_empty() || !request.args.is_empty() {
                return Err(QueryError::Policy(
                    "非 SQL 命令不支持绑定参数，请清空参数面板".into(),
                ));
            }
            statements
                .into_iter()
                .map(|command| (command, Vec::new()))
                .collect()
        };
        let operation = Operation::new(cancel, current.config.query_timeout);
        check_cancel(cancel)?;
        let single = sql_family
            && prepared.len() == 1
            && matches!(batch, crate::batch::Batch::Normal)
            && prepared[0].0.split_whitespace().next().is_some_and(|word| {
                word.eq_ignore_ascii_case("select") || word.eq_ignore_ascii_case("with")
            })
            && (!request.write || !crate::execution_policy::is_write(&prepared[0].0));
        let limit = request.max_rows.clamp(1, 100_000);
        let mut budget = superlink_drivers::budget::ResultBudget::default();
        if single && let Some(key) = self.reader_key(&current, credentials, &request.scope) {
            let (sql, named) = &prepared[0];
            let args = if request.args.is_empty() {
                named
            } else {
                &request.args
            };
            return self.with_reader(key, cancel, |reader| {
                let rows = match deliver {
                    Some(send) => {
                        superlink_drivers::budget::DisplayRows::new(&mut budget, Some(send))
                    }
                    None => superlink_drivers::budget::DisplayRows::new(&mut budget, None),
                };
                Ok(vec![reader.db.query_display(sql, args, limit, rows)?])
            });
        }
        let poolable = single && crate::readers::server::eligible(&current, &prepared[0].0);
        let key = if poolable {
            self.server_key(&current, credentials, &request.scope)?
        } else {
            None
        };
        let combined = key.is_some()
            && request.schema.is_empty()
            && match current.config.kind.as_str() {
                "mysql" | "mariadb" => !prepared[0].0.contains(';'),
                "postgres" => {
                    request.args.is_empty()
                        && prepared[0].1.is_empty()
                        && NativePostgres::can_combine_reader(&prepared[0].0)
                }
                _ => false,
            };
        let run = |connection: &mut Connection| {
            check_cancel(cancel)?;
            if !request.schema.is_empty()
                && (current.config.kind == "postgres"
                    || matches!(
                        native_target(dialect, NativeFlags::from_env()),
                        Some(NativeKind::Postgres)
                    ))
            {
                let quoted = superlink_sql::quote_identifier(dialect, &request.schema)
                    .map_err(|e| QueryError::Policy(e.to_string()))?;
                connection.query(&format!("SET search_path TO {quoted}"), &[], 1)?;
            }
            if single && let Some(send) = deliver {
                let (sql, named) = &prepared[0];
                let args = if request.args.is_empty() {
                    named
                } else {
                    &request.args
                };
                let rows = superlink_drivers::budget::DisplayRows::new(&mut budget, Some(send));
                let start = std::time::Instant::now();
                let result = match connection {
                    Connection::Sqlite(db) => Some(db.query_display(sql, args, limit, rows)),
                    Connection::Postgres(db) => Some(db.query_display(sql, args, limit, rows)),
                    Connection::Mysql(db) => Some(db.query_display(sql, args, limit, rows)),
                    Connection::Agent(db)
                        if matches!(db.kind(), "postgres" | "mysql" | "mariadb" | "sqlite") =>
                    {
                        Some(db.query_display(sql, args, limit, rows))
                    }
                    _ => None,
                };
                if let Some(result) = result {
                    check_cancel(cancel)?;
                    let mut result = result?;
                    result.duration_ns = start.elapsed().as_nanos() as u64;
                    return Ok(vec![result]);
                }
            }
            batch.run(connection, |connection| {
                let limit = request.max_rows.clamp(1, 100_000);
                let mut results = Vec::new();
                let mut remaining = limit;
                let mut memory = superlink_drivers::budget::ResultBudget::default();
                for (sql, named) in prepared {
                    check_cancel(cancel)?;
                    let args = if request.args.is_empty() {
                        &named
                    } else {
                        &request.args
                    };
                    let start = std::time::Instant::now();
                    let result =
                        connection.query_bounded(&sql, args, remaining.max(1), &mut memory, cancel);
                    check_cancel(cancel)?;
                    let mut result = result?;
                    result.duration_ns = start.elapsed().as_nanos() as u64;
                    if remaining == 0 {
                        result.rows.clear();
                        result.truncated = true;
                    }
                    remaining = remaining.saturating_sub(result.rows.len() as u32);
                    results.push(result);
                }
                check_cancel(cancel)?;
                Ok(results)
            })
        };
        if let Some(key) = key {
            return self.with_server_reader(
                key,
                &current,
                credentials,
                &operation,
                combined,
                |r| run(&mut r.db),
            );
        }
        let mut connection = if current.config.kind == "elasticsearch"
            && !NativeElasticsearch::supports_request(&request.text)
        {
            Connection::Agent(self.open_agent_operation(&current, credentials, cancel)?)
        } else {
            self.open_operation(&current, credentials, cancel)?
        };
        run(&mut connection)
    }

    pub(crate) fn open_agent_operation(
        &self,
        profile: &Profile,
        credentials: &Credentials,
        cancel: &QueryCancel,
    ) -> Result<DriverSession, QueryError> {
        let kind = profile.config.kind.as_str();
        let binary = self.required_agent(kind)?;
        let mut session = DriverSession::open_with_cancel(binary, kind, cancel)?;
        let mut config = credentials.apply(&profile.config);
        if kind == "duckdb" {
            config.read_only |= profile.read_only;
        }
        let connected = session.connect(&config);
        check_cancel(cancel)?;
        connected?;
        if superlink_domain::resolve(&profile.config.kind).is_ok_and(|d| d.family == Family::Sql) {
            session.open_sql_session()?;
        }
        Ok(session)
    }
    pub(crate) fn open_operation(
        &self,
        profile: &Profile,
        credentials: &Credentials,
        cancel: &QueryCancel,
    ) -> Result<Connection, QueryError> {
        let config = credentials.apply(&profile.config);
        let kind = profile.sql_dialect();
        let target = self.operation_target(&config, kind);
        Ok(match target {
            Some(NativeKind::Sqlite) => {
                let driver = NativeSqlite::open(&config)?;
                driver.set_cancellation(cancel);
                Connection::Sqlite(driver)
            }
            Some(NativeKind::Postgres) => {
                let driver = NativePostgres::open(&config)?;
                driver.set_cancellation(cancel);
                Connection::Postgres(driver)
            }
            Some(NativeKind::Mysql) => {
                let driver = NativeMysql::open(&config)?;
                driver.set_cancellation(cancel, &config);
                Connection::Mysql(driver)
            }
            Some(NativeKind::ClickHouse) => {
                let mut driver = NativeClickHouse::open(&config)?;
                driver.set_cancellation(cancel);
                Connection::ClickHouse(driver)
            }
            Some(NativeKind::Elasticsearch) => {
                let mut driver = NativeElasticsearch::open(&config)?;
                driver.set_cancellation(cancel);
                Connection::Elasticsearch(driver)
            }
            None => Connection::Agent(self.open_agent_operation(profile, credentials, cancel)?),
        })
    }
}

fn check_cancel(cancel: &QueryCancel) -> Result<(), QueryError> {
    if cancel.is_cancelled() {
        Err(QueryError::Cancelled)
    } else {
        Ok(())
    }
}

/// Named placeholders are rewritten outside strings/comments/quoted names.
pub fn bind_named(
    sql: &str,
    dialect: &str,
    parameters: &serde_json::Map<String, Value>,
) -> Result<(String, Vec<Value>), String> {
    // Only ':' can introduce a named parameter. Missing parameters must
    // still be checked when the caller supplied an empty parameter map.
    if !sql.contains(':') {
        return Ok((sql.to_owned(), Vec::new()));
    }
    let tokens = superlink_sql::tokenize(sql);
    let mut out = String::with_capacity(sql.len());
    let mut args = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let token = &tokens[index];
        if token.text == ":" && tokens.get(index + 1).is_some_and(|t| t.text == ":") {
            out.push_str("::");
            index += 2;
            continue;
        }
        if token.text == ":"
            && let Some(next) = tokens.get(index + 1)
        {
            let name = &next.text;
            if name
                .chars()
                .next()
                .is_some_and(|c| c.is_alphabetic() || c == '_')
                && name.chars().all(|c| c.is_alphanumeric() || c == '_')
            {
                let value = parameters
                    .get(name)
                    .ok_or_else(|| format!("请填写参数：{name}"))?;
                args.push(
                    if value.get("type").and_then(Value::as_str) == Some("binary") {
                        value.clone()
                    } else {
                        value.get("value").unwrap_or(value).clone()
                    },
                );
                out.push_str(&superlink_sql::placeholder(dialect, args.len()));
                index += 2;
                continue;
            }
        }
        out.push_str(&token.text);
        index += 1;
    }
    Ok((out, args))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn sqlite_statements_share_one_byte_budget_and_preserve_row_limits() {
        let service = QueryService::new("/missing");
        let profile = Profile {
            config: superlink_domain::ConnectionConfig {
                kind: "sqlite".into(),
                database: ":memory:".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let run = |text: &str, max_rows| {
            service
                .execute_request(
                    &profile,
                    &Credentials::default(),
                    &Execution {
                        text: text.into(),
                        max_rows,
                        ..Default::default()
                    },
                    &QueryCancel::new(),
                )
                .unwrap()
        };
        // Each statement alone fits. Together their JSON rows exceed 32 MiB.
        let statement = "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<20) SELECT printf('%.*c',1048576,'x') FROM n";
        let sets = run(&format!("{statement};{statement}"), 100);
        assert_eq!((sets[0].rows.len(), sets[1].rows.len()), (20, 11));
        assert!(!sets[0].truncated && sets[1].truncated);
        drop(sets);
        let sets = run("SELECT 1;SELECT 2", 1);
        assert_eq!(sets[0].rows.len(), 1);
        assert!(sets[1].truncated && sets[1].rows.is_empty());
        let sets = run("SELECT printf('%.*c',1048577,'x')", 1);
        assert!(sets[0].truncated && sets[0].rows.is_empty());
    }

    #[test]
    fn binding_without_a_colon_preserves_text_and_missing_names_still_fail() {
        let sql = "SELECT '中文', $1, ?";
        let (bound, args) = bind_named(sql, "sqlite", &Default::default()).unwrap();
        assert_eq!(bound, sql);
        assert!(args.is_empty());
        assert!(bind_named("SELECT :missing", "sqlite", &Default::default()).is_err());
    }

    #[test]
    fn dollar_quoted_literals_do_not_bind_or_trigger_writes() {
        let sql = "SELECT $body$:missing DELETE FROM t$body$, :id";
        let parameters = serde_json::json!({"id":7});
        let (bound, args) = bind_named(sql, "postgres", parameters.as_object().unwrap()).unwrap();
        assert_eq!(bound, "SELECT $body$:missing DELETE FROM t$body$, $1");
        assert_eq!(args, vec![serde_json::json!(7)]);
        assert!(!crate::execution_policy::is_write(sql));
    }
    #[test]
    fn cancels_sqlite_before_or_during_a_long_statement() {
        let service = QueryService::new("/nonexistent");
        let profile = Profile {
            config: superlink_domain::ConnectionConfig {
                kind: "sqlite".into(),
                database: ":memory:".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let request = Execution { text: "WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<1000000000) SELECT sum(x) FROM n".into(), max_rows: 1, ..Default::default() };
        let cancel = QueryCancel::new();
        let other = cancel.clone();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            other.cancel();
        });
        let started = std::time::Instant::now();
        assert!(matches!(
            service.execute_request(&profile, &Credentials::default(), &request, &cancel),
            Err(QueryError::Cancelled)
        ));
        thread.join().unwrap();
        assert!(started.elapsed() < Duration::from_secs(3));
    }
    #[test]
    fn binds_names_without_touching_literals_or_casts() {
        let params = json!({"id": 9007199254740993i64});
        let (sql, args) = bind_named(
            "SELECT :id::bigint, ':id' -- :other",
            "postgres",
            params.as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(sql, "SELECT $1::bigint, ':id' -- :other");
        assert_eq!(args, vec![json!(9007199254740993i64)]);
    }
    #[test]
    fn sqlite_operation_keeps_a_transaction_and_binds_parameters() {
        let service = QueryService::new("/missing");
        let profile = Profile {
            config: superlink_domain::ConnectionConfig {
                kind: "sqlite".into(),
                database: ":memory:".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let request = Execution {
            text:
                "BEGIN; CREATE TABLE t(id); INSERT INTO t VALUES (:id); SELECT id FROM t; ROLLBACK;"
                    .into(),
            parameters: json!({"id":42}).as_object().unwrap().clone(),
            max_rows: 100,
            write: true,
            ..Default::default()
        };
        let results = service
            .execute_request(
                &profile,
                &Credentials::default(),
                &request,
                &QueryCancel::new(),
            )
            .unwrap();
        assert_eq!(results[3].rows, vec![vec![json!(42)]]);
    }
    #[test]
    fn readonly_is_enforced_before_a_database_file_is_created() {
        let path =
            std::env::temp_dir().join(format!("superlink-denied-{}.db", uuid::Uuid::new_v4()));
        let profile = Profile {
            read_only: true,
            config: superlink_domain::ConnectionConfig {
                kind: "sqlite".into(),
                database: path.to_string_lossy().into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let request = Execution {
            text: "CREATE TABLE t(id)".into(),
            write: true,
            ..Default::default()
        };
        assert!(
            QueryService::new("/missing")
                .execute_request(
                    &profile,
                    &Credentials::default(),
                    &request,
                    &QueryCancel::new()
                )
                .is_err()
        );
        assert!(!path.exists());
    }
}

#[cfg(test)]
mod timeout_tests {
    use super::*;
    use std::net::TcpListener;
    use std::time::Instant;
    use superlink_domain::ConnectionConfig;

    #[test]
    #[ignore = "requires a built PostgreSQL driver"]
    fn postgres_handshake_and_catalog_respect_short_timeouts() {
        let root = std::env::var_os("SUPERLINK_TEST_DRIVERS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bin/drivers")
            });
        let q = QueryService::new(root);
        // Exclude the OS cold executable verification from the handshake test.
        drop(
            superlink_drivers::DriverSession::open(q.agent_path("postgres").unwrap(), "postgres")
                .unwrap(),
        );
        for catalog in [false, true] {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let p = Profile {
                config: ConnectionConfig {
                    kind: "postgres".into(),
                    user: "fixture".into(),
                    host: "127.0.0.1".into(),
                    port: listener.local_addr().unwrap().port(),
                    timeout: 5,
                    query_timeout: 1,
                    ..Default::default()
                },
                ..Default::default()
            };
            // Accept the TCP handshake but never complete database negotiation.
            let (stop, wait) = mpsc::channel();
            let server = std::thread::spawn(move || {
                listener.set_nonblocking(true).unwrap();
                let start = Instant::now();
                while start.elapsed() < Duration::from_secs(5) {
                    if let Ok((_stream, _)) = listener.accept() {
                        let _ = wait.recv_timeout(Duration::from_secs(5));
                        return true;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                false
            });
            let start = Instant::now();
            if catalog {
                assert!(matches!(
                    q.databases(&p, &Credentials::default()),
                    Err(QueryError::Cancelled)
                ));
            } else {
                assert!(
                    q.execute(&p, &Credentials::default(), "SELECT 1", 10)
                        .is_err()
                );
            }
            let _ = stop.send(());
            assert!(server.join().unwrap());
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "handshake exceeded budget"
            );
        }
    }
}
