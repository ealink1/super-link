//! Managed DML batches reuse the same connection and cancellation scope as normal execution.
use crate::{QueryError, execution::Connection, execution_policy};
use superlink_domain::Execution;
use superlink_sql::TokenKind;

pub const COMMIT: &str = "batch-commit";
pub const REHEARSE: &str = "batch-rollback";
pub const PLAN: &str = "query-plan";
fn head(sql: &str) -> String {
    superlink_sql::tokenize(sql)
        .into_iter()
        .find(|t| t.kind != TokenKind::Comment && !t.text.trim().is_empty())
        .map(|t| t.text.to_ascii_uppercase())
        .unwrap_or_default()
}

pub fn explain(dialect: &str, source: &str) -> Result<String, String> {
    let statements = execution_policy::split_sql(source, dialect)?;
    if statements.len() != 1
        || !matches!(head(&statements[0]).as_str(), "SELECT" | "WITH")
        || execution_policy::is_write(&statements[0])
    {
        return Err("执行计划仅支持单条只读 SELECT 或 WITH 查询".into());
    }
    let prefix = match dialect {
        "sqlite" => "EXPLAIN QUERY PLAN",
        "mysql" | "mariadb" | "postgres" => "EXPLAIN",
        _ => return Err("当前方言暂不提供执行计划".into()),
    };
    Ok(format!("{prefix} {}", statements[0]))
}

pub fn validate(dialect: &str, statements: &[String]) -> Result<(), String> {
    if !matches!(dialect, "sqlite" | "postgres") {
        return Err("托管事务仅支持 SQLite 和 PostgreSQL".into());
    }
    if statements.is_empty()
        || statements
            .iter()
            .any(|s| !matches!(head(s).as_str(), "INSERT" | "UPDATE" | "DELETE"))
    {
        return Err("事务批次仅接受 INSERT、UPDATE、DELETE，请移除事务控制语句和 DDL".into());
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(crate) enum Batch {
    Normal,
    Commit,
    Rollback,
}
impl Batch {
    pub fn prepare(
        request: &Execution,
        dialect: &str,
        statements: &[String],
    ) -> Result<Self, QueryError> {
        let mode = match request.action.as_str() {
            COMMIT => Self::Commit,
            REHEARSE => Self::Rollback,
            _ => return Ok(Self::Normal),
        };
        validate(dialect, statements).map_err(QueryError::Policy)?;
        if !request.write || request.confirmation != request.action {
            return Err(QueryError::Policy(
                "请先核对并确认事务模式和变更内容".into(),
            ));
        }
        Ok(mode)
    }

    pub fn run<T>(
        self,
        conn: &mut Connection,
        run: impl FnOnce(&mut Connection) -> Result<T, QueryError>,
    ) -> Result<T, QueryError> {
        if matches!(self, Self::Normal) {
            return run(conn);
        }
        if !conn.transactional() {
            return Err(QueryError::Policy("驱动无法保持事务连接".into()));
        }
        conn.query("BEGIN", &[], 1)?;
        let result = run(conn);
        if result.is_err() || matches!(self, Self::Rollback) {
            if conn.query("ROLLBACK", &[], 1).is_err() {
                return Err(QueryError::Policy(
                    "未能确认回滚结果，请刷新数据核对".into(),
                ));
            }
            return result;
        }
        conn.query("COMMIT", &[], 1)
            .map_err(|_| QueryError::Policy("未能确认提交结果，请刷新核对，避免重复提交".into()))?;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Credentials, QueryCancel, QueryService};
    use superlink_domain::{ConnectionConfig, Profile};

    #[test]
    fn plan_rejects_writes_and_batches() {
        assert!(explain("sqlite", "select 1;delete from t").is_err());
        assert!(
            explain(
                "postgres",
                "with v as (delete from t returning *) select * from v"
            )
            .is_err()
        );
        assert!(explain("mysql", "explain analyze select 1").is_err());
        assert!(
            explain("sqlite", "select 'update'")
                .unwrap()
                .starts_with("EXPLAIN QUERY PLAN ")
        );
        assert!(validate("postgres", &["commit".into()]).is_err());
        assert!(validate("mysql", &["update t set v=1".into()]).is_err());
    }

    #[test]
    fn batch_requires_exact_confirmation_and_write_flag() {
        let statements = vec!["UPDATE t SET a=1".into()];
        let mut req = Execution {
            action: COMMIT.into(),
            write: true,
            confirmation: REHEARSE.into(),
            ..Default::default()
        };
        assert!(Batch::prepare(&req, "sqlite", &statements).is_err());
        req.confirmation = COMMIT.into();
        req.write = false;
        assert!(Batch::prepare(&req, "sqlite", &statements).is_err());
    }
    #[test]
    fn sqlite_plan_commit_rehearsal_and_failure() {
        let path = std::env::temp_dir().join(format!("sl-batch-{}.db", uuid::Uuid::new_v4()));
        let p = Profile {
            config: ConnectionConfig {
                kind: "sqlite".into(),
                database: path.to_string_lossy().into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let service = QueryService::new("/missing");
        let credentials = Credentials::default();
        let execute = |action: &str, text: &str| {
            service.execute_request(
                &p,
                &credentials,
                &Execution {
                    action: action.into(),
                    confirmation: action.into(),
                    text: text.into(),
                    max_rows: 100,
                    write: action != PLAN,
                    ..Default::default()
                },
                &QueryCancel::new(),
            )
        };
        execute("", "CREATE TABLE t(id INTEGER PRIMARY KEY)").unwrap();
        let batch = "INSERT INTO t VALUES(1); INSERT INTO t VALUES(2)";
        execute(REHEARSE, batch).unwrap();
        assert!(execute(COMMIT, "INSERT INTO t VALUES(1); INSERT INTO t VALUES(1)").is_err());
        execute(COMMIT, batch).unwrap();
        let rows = execute("", "SELECT id FROM t ORDER BY id").unwrap();
        assert_eq!(rows[0].rows.len(), 2);
        let plan = execute(
            PLAN,
            &explain("sqlite", "select * from t where id=1").unwrap(),
        )
        .unwrap();
        assert!(!plan[0].rows.is_empty());
        std::fs::remove_file(path).unwrap();
    }
}
