//! One owner thread per manual transaction. The last handle dropping closes
//! the mailbox and rolls back, including when a tab disappears during startup.
use crate::{
    Credentials, QueryCancel, QueryService,
    deadline::Deadline,
    execution::{Operation, bind_named},
    execution_policy,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use superlink_domain::{Execution, Profile, ResultSet};

pub const ACTION: &str = "manual-transaction";
const IDLE_SECONDS: u32 = 180;
type Response = Result<Vec<ResultSet>, String>;
enum Command {
    Run(Box<Execution>),
    End(bool),
}
type Message = (Command, mpsc::Sender<Response>);

#[derive(Clone)]
pub struct Manual {
    sender: mpsc::SyncSender<Message>,
    live: Arc<AtomicBool>,
    pub cancel: QueryCancel,
}

pub fn validate(sql: &str) -> Result<(), String> {
    let first = superlink_sql::tokenize(sql)
        .into_iter()
        .find(|t| t.kind != superlink_sql::TokenKind::Comment && !t.text.trim().is_empty())
        .map(|t| t.text.to_ascii_uppercase())
        .unwrap_or_default();
    if !matches!(first.as_str(), "SELECT" | "UPDATE" | "INSERT" | "DELETE") {
        return Err("手动事务仅接受 SELECT 和数据增删改".into());
    }
    Ok(())
}

// Keep the active connection interrupt registered for the lifetime of the session.
fn session_timer(cancel: &QueryCancel, seconds: u32) -> Operation {
    let deadline = QueryCancel::new();
    let session = cancel.clone();
    deadline.on_cancel(move || session.cancel());
    Operation::new(&deadline, seconds)
}

// A network partition can leave the backend holding locks long after the
// client and SSH tunnel are gone. Respect stricter database policy.
fn bound_postgres_idle(db: &mut crate::execution::Connection) -> Result<(), String> {
    let setting = db.query(
        "SELECT setting FROM pg_catalog.pg_settings WHERE name = 'idle_in_transaction_session_timeout'",
        &[], 1,
    ).map_err(|e| e.to_string())?;
    let millis = setting
        .rows
        .first()
        .and_then(|r| r.first())
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<u64>().ok());
    if millis.is_some_and(|n| n == 0 || n > u64::from(IDLE_SECONDS) * 1000) {
        db.query(
            &format!("SET LOCAL idle_in_transaction_session_timeout = '{IDLE_SECONDS}s'"),
            &[],
            1,
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn run_statement(
    db: &mut crate::execution::Connection,
    profile: &Profile,
    scope: &str,
    schema: &str,
    req: &Execution,
    cancel: &QueryCancel,
) -> Response {
    if req.revision != profile.revision
        || req.scope != scope
        || req.schema != schema
        || req.action != ACTION
    {
        return Err("事务目标已变化".into());
    }
    let statements = execution_policy::split_sql(&req.text, profile.sql_dialect())?;
    let [sql] = statements.as_slice() else {
        return Err("手动事务每次仅执行一条语句".into());
    };
    validate(sql)?;
    execution_policy::authorize(profile, sql, req.write, ACTION)?;
    let (sql, named) = bind_named(sql, profile.sql_dialect(), &req.parameters)?;
    let _timer = session_timer(cancel, profile.config.query_timeout);
    let started = Instant::now();
    let mut set = db
        .query_bounded(
            &sql,
            if req.args.is_empty() {
                &named
            } else {
                &req.args
            },
            req.max_rows.clamp(1, 100000),
            &mut Default::default(),
            cancel,
        )
        .map_err(|e| e.to_string())?;
    if cancel.is_cancelled() {
        return Err("查询超时或已取消".into());
    }
    set.duration_ns = started.elapsed().as_nanos() as u64;
    Ok(vec![set])
}
impl Manual {
    pub fn supports(profile: &Profile) -> bool {
        matches!(profile.sql_dialect(), "sqlite" | "postgres")
            || (matches!(profile.config.kind.as_str(), "oracle" | "sqlserver")
                && !profile.read_only
                && !profile.config.read_only)
    }

    pub fn open(
        queries: Arc<QueryService>,
        mut profile: Profile,
        credentials: Credentials,
        scope: String,
        schema: String,
        cancel: QueryCancel,
    ) -> Result<Self, String> {
        if !Self::supports(&profile) {
            return Err("当前连接不支持手动事务".into());
        }
        crate::scope::apply(&mut profile.config, &scope)?;
        let (sender, rx) = mpsc::sync_channel::<Message>(1);
        let (ready, opened) = mpsc::channel();
        let alive = Arc::new(AtomicBool::new(true));
        let handle = Self {
            sender,
            live: alive.clone(),
            cancel: cancel.clone(),
        };
        std::thread::Builder::new()
            .name("manual-transaction".into())
            .spawn(move || {
                let lifetime = Deadline::seconds(1800);
                let _operation = Operation::new(&cancel, 1800);
                let finish_timeout = match profile.config.query_timeout {
                    0 => 30,
                    seconds => seconds,
                };
                if profile.config.kind == "postgres" && profile.config.query_timeout == 0 {
                    // An unlimited statement still belongs to the 30-minute session.
                    profile.config.query_timeout = 1800;
                }
                let start = (|| {
                    let _timer = session_timer(
                        &cancel,
                        profile
                            .config
                            .timeout
                            .max(20)
                            .saturating_add(finish_timeout),
                    );
                    let mut db = queries
                        .open_operation(&profile, &credentials, &cancel)
                        .map_err(|e| e.to_string())?;
                    if !db.transactional() {
                        return Err("驱动无法保持事务".to_owned());
                    }
                    let readonly = profile.read_only || profile.config.read_only;
                    if profile.sql_dialect() == "sqlite" {
                        db.query("PRAGMA foreign_keys = ON", &[], 1)
                            .map_err(|e| e.to_string())?;
                        if readonly {
                            db.query("PRAGMA query_only = ON", &[], 1)
                                .map_err(|e| e.to_string())?;
                        }
                    }
                    let begin = if readonly && profile.sql_dialect() == "postgres" {
                        "BEGIN READ ONLY"
                    } else {
                        "BEGIN"
                    };
                    db.query(begin, &[], 1).map_err(|e| e.to_string())?;
                    if matches!(
                        profile.config.kind.as_str(),
                        "postgres" | "postgresql" | "pg"
                    ) {
                        bound_postgres_idle(&mut db)?;
                    }
                    if profile.sql_dialect() == "postgres" && !schema.is_empty() {
                        let name = superlink_sql::quote_identifier("postgres", &schema)
                            .map_err(|e| e.to_string())?;
                        db.query(&format!("SET LOCAL search_path TO {name}"), &[], 1)
                            .map_err(|e| e.to_string())?;
                    }
                    Ok(db)
                })();
                drop(credentials);
                let mut db = match start {
                    Ok(db) => db,
                    Err(e) => {
                        let _ = ready.send(Err(e));
                        return;
                    }
                };
                let _ = ready.send(Ok(()));
                let mut idle = Deadline::seconds(IDLE_SECONDS);
                while !cancel.is_cancelled() && !idle.expired() && !lifetime.expired() {
                    let (cmd, reply) = match rx.recv_timeout(Duration::from_millis(500)) {
                        Ok(m) => m,
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(_) => break,
                    };
                    // A queued COMMIT can arrive while recv_timeout is suspended.
                    if cancel.is_cancelled() || idle.expired() || lifetime.expired() {
                        alive.store(false, Ordering::Release);
                        let _ = reply.send(Err(
                            "事务已取消或超时，未执行本次请求，请核对数据库状态".into(),
                        ));
                        break;
                    }
                    match cmd {
                        Command::End(commit) => {
                            alive.store(false, Ordering::Release);
                            let _timer = session_timer(&cancel, finish_timeout);
                            let result = db
                                .query(if commit { "COMMIT" } else { "ROLLBACK" }, &[], 1)
                                .map(|_| vec![])
                                .map_err(|_| "未能确认事务结果，请刷新后核对".to_owned());
                            let _ = reply.send(result);
                            return;
                        }
                        Command::Run(req) => {
                            let result =
                                run_statement(&mut db, &profile, &scope, &schema, &req, &cancel);
                            if let Err(error) = result {
                                alive.store(false, Ordering::Release);
                                let _timer = session_timer(&cancel, finish_timeout);
                                let state = if db.query("ROLLBACK", &[], 1).is_ok() {
                                    "事务已回滚"
                                } else {
                                    "回滚结果待核对"
                                };
                                let _ = reply.send(Err(format!("{error} · {state}")));
                                return;
                            }
                            if reply.send(result).is_err() {
                                break;
                            }
                            idle = Deadline::seconds(IDLE_SECONDS);
                        }
                    }
                }
                alive.store(false, Ordering::Release);
                let _timer = session_timer(&cancel, finish_timeout);
                let _ = db.query("ROLLBACK", &[], 1);
            })
            .map_err(|_| "无法启动事务线程")?;
        opened.recv().map_err(|_| "事务连接已中断")??;
        Ok(handle)
    }
    pub fn live(&self) -> bool {
        self.live.load(Ordering::Acquire) && !self.cancel.is_cancelled()
    }
    fn send(&self, command: Command) -> Response {
        let (reply, rx) = mpsc::channel();
        self.sender
            .try_send((command, reply))
            .map_err(|_| "事务忙或已结束")?;
        rx.recv()
            .map_err(|_| "事务已结束，请核对数据库状态".to_owned())?
    }
    pub fn execute(&self, request: Execution) -> Response {
        self.send(Command::Run(Box::new(request)))
    }
    pub fn end(&self, commit: bool) -> Result<(), String> {
        self.send(Command::End(commit)).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enterprise_transactions_require_writable_profiles() {
        for kind in ["oracle", "sqlserver"] {
            let mut p = Profile::default();
            p.config.kind = kind.into();
            assert!(Manual::supports(&p));
            p.read_only = true;
            assert!(!Manual::supports(&p));
            p.read_only = false;
            p.config.read_only = true;
            assert!(!Manual::supports(&p));
        }
    }

    #[test]
    fn maintains_isolation_and_rolls_back_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile {
            revision: 1,
            config: superlink_domain::ConnectionConfig {
                kind: "sqlite".into(),
                database: dir.path().join("test.db").to_string_lossy().into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let q = Arc::new(QueryService::new(dir.path()));
        let outside = |sql| {
            q.execute(&profile, &Credentials::default(), sql, 20)
                .unwrap()
        };
        outside("CREATE TABLE t(id INTEGER PRIMARY KEY)");
        let open = || {
            Manual::open(
                q.clone(),
                profile.clone(),
                Credentials::default(),
                String::new(),
                String::new(),
                QueryCancel::new(),
            )
            .unwrap()
        };
        let req = |text: &str| Execution {
            text: text.into(),
            revision: 1,
            action: ACTION.into(),
            write: true,
            ..Default::default()
        };
        let t = open();
        t.execute(req("insert into t values(1)")).unwrap();
        assert_eq!(t.execute(req("select * from t")).unwrap()[0].rows.len(), 1);
        assert!(outside("select * from t").rows.is_empty());
        t.end(true).unwrap();
        let t = open();
        t.execute(req("insert into t values(2)")).unwrap();
        t.end(false).unwrap();
        let t = open();
        t.execute(req("insert into t values(3)")).unwrap();
        assert!(t.execute(req("COMMIT")).is_err());
        assert!(!t.live());
        outside("create table child(id integer references t(id))");
        let t = open();
        t.execute(req("insert into t values(4)")).unwrap();
        assert!(t.execute(req("insert into child values(9)")).is_err());
        assert!(!t.live());
        let t = open();
        t.execute(req("insert into t values(4)")).unwrap();
        let done = t.cancel.clone();
        drop(t);
        assert!(done.wait_finished(Duration::from_secs(3)));
        let t = open();
        t.execute(req("insert into t values(5)")).unwrap();
        t.cancel.cancel();
        assert!(t.cancel.wait_finished(Duration::from_secs(3)));
        assert_eq!(outside("select * from t").rows.len(), 1);
    }
}
