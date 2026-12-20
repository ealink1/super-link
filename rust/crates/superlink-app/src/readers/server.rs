//! A server lease is exclusive until driver reset and interrupt detachment.
//! No SQL or result is replayed after entry into the caller's closure.
use super::*;
use crate::{
    execution::{Connection, Operation},
    inspection::ServerSnapshot,
};
use sha2::{Digest, Sha256};
use std::sync::LazyLock;

pub(crate) type ServerPool = Pool<Connection, ServerSnapshot>;
pub(crate) type ServerReader = Reader<Connection, ServerSnapshot>;

impl ServerReader {
    fn begin(&mut self, combined: bool) -> Result<bool, QueryError> {
        match &mut self.db {
            Connection::Postgres(d) if combined => d.plan_reader()?,
            Connection::Mysql(d) if combined => d.plan_reader()?,
            Connection::Agent(d)
                if combined
                    && d.connect_info().combined_reader
                    && d.connect_info().reader_reset =>
            {
                d.plan_reader()?
            }
            Connection::Mysql(d) => d.begin_reader()?,
            Connection::Postgres(d) => d.begin_reader()?,
            Connection::Agent(d) if d.connect_info().reader_reset => d.reader_transition(true)?,
            // Earlier agents keep their original single-use lifetime.
            Connection::Agent(_) => return Ok(false),
            _ => return Err(QueryError::InvalidProfile),
        }
        Ok(true)
    }

    fn reset(&mut self) -> bool {
        match &mut self.db {
            Connection::Mysql(d) => d.reset_reader().is_ok(),
            Connection::Postgres(d) => d.reset_reader().is_ok(),
            Connection::Agent(d) => d.reader_transition(false).is_ok(),
            _ => false,
        }
    }
}

impl QueryService {
    pub(crate) fn server_key(
        &self,
        p: &Profile,
        c: &Credentials,
        scope: &str,
    ) -> Result<Option<Key>, QueryError> {
        if p.id.is_empty() || !matches!(p.config.kind.as_str(), "postgres" | "mysql" | "mariadb") {
            return Ok(None);
        }
        let cfg = c.apply(&p.config);
        // External transport lifetimes and client certificate replacements
        // cannot be established from a profile revision alone.
        if cfg.use_ssh
            || cfg.use_proxy
            || cfg.use_http_tunnel
            || !cfg.dsn.is_empty()
            || !cfg.uri.is_empty()
            || !cfg.ssl_ca_path.is_empty()
            || !cfg.ssl_cert_path.is_empty()
            || !cfg.ssl_key_path.is_empty()
            || cfg.extra.contains_key("rustConnectAddress")
        {
            return Ok(None);
        }
        let agent = if self.operation_target(&cfg, p.sql_dialect()).is_none() {
            Some(self.agent_identity(&cfg.kind)?)
        } else {
            None
        };
        // Salt the complete effective configuration, including transient
        // credentials. Do not retain a second copy of it in the pool key.
        static SALT: LazyLock<uuid::Uuid> = LazyLock::new(uuid::Uuid::new_v4);
        let mut hash = Sha256::new();
        hash.update(SALT.as_bytes());
        serde_json::to_writer(&mut hash, &(cfg, p.read_only, agent))
            .map_err(|_| QueryError::InvalidProfile)?;
        Ok(Some(Key {
            id: p.id.clone(),
            revision: p.revision,
            scope: scope.into(),
            identity: Identity::Server(hash.finalize().into()),
        }))
    }

    fn attach(
        &self,
        key: &Key,
        p: &Profile,
        c: &Credentials,
        cancel: &QueryCancel,
        cached: Option<ServerReader>,
    ) -> Result<ServerReader, QueryError> {
        let reader = if let Some(r) = cached {
            match &r.db {
                Connection::Mysql(db) => db.set_cancellation(cancel, &c.apply(&p.config)),
                Connection::Postgres(db) => db.set_cancellation(cancel),
                Connection::Agent(db) => db.set_cancellation(cancel),
                _ => return Err(QueryError::InvalidProfile),
            }
            r
        } else {
            Reader {
                key: key.clone(),
                db: self.open_operation(p, c, cancel)?,
                snapshot: None,
                since: Instant::now(),
                opened: Instant::now(),
            }
        };
        Ok(reader)
    }

    // An isolated, autocommit, read-only connection for the application's
    // fixed catalog projection. This API cannot accept arbitrary SQL.
    pub(crate) fn server_diagram(
        &self,
        mut key: Key,
        p: &Profile,
        c: &Credentials,
        operation: &Operation,
    ) -> Result<Option<Arc<crate::inspection::Diagram>>, QueryError> {
        let Identity::Server(digest) = key.identity else {
            return Err(QueryError::InvalidProfile);
        };
        key.identity = Identity::Catalog(digest);
        let (generation, cached) = self.server_readers.take(&key);
        let mut cached = cached.filter(|r| r.opened.elapsed() < Duration::from_secs(120));
        loop {
            let cancel = operation.check()?;
            let reused = cached.is_some();
            let mut reader = self.attach(&key, p, c, cancel, cached.take())?;
            let reusable =
                !matches!(&reader.db, Connection::Agent(db) if !db.connect_info().catalog_reader);
            if !reused && reusable {
                let start = match &mut reader.db {
                    Connection::Mysql(db) => db.start_catalog(),
                    Connection::Postgres(db) => db.start_catalog(),
                    Connection::Agent(db) => db.start_catalog(),
                    _ => return Ok(None),
                };
                if cancel.is_cancelled() {
                    return Err(QueryError::Cancelled);
                }
                if start.is_err() {
                    return Ok(None);
                }
            }
            let result =
                crate::inspection::refresh_server(&mut reader, p.config.kind == "postgres", cancel);
            cancel.clear();
            if cancel.is_cancelled() {
                return Err(QueryError::Cancelled);
            }
            match result {
                Ok(Some(diagram)) => {
                    if reusable {
                        self.server_readers.recycle(reader, generation);
                    }
                    return Ok(Some(diagram));
                }
                // A dead idle socket can be replaced once for this fixed
                // metadata read only. User statements are never replayed.
                Err(_) if reused => continue,
                _ => return Ok(None),
            }
        }
    }

    pub(crate) fn with_server_reader<T>(
        &self,
        key: Key,
        p: &Profile,
        c: &Credentials,
        operation: &Operation,
        combined: bool,
        run: impl FnOnce(&mut ServerReader) -> Result<T, QueryError>,
    ) -> Result<T, QueryError> {
        let (generation, cached) = self.server_readers.take(&key);
        // Reauthenticate periodically even under continuous traffic.
        let mut cached = cached.filter(|r| r.opened.elapsed() < Duration::from_secs(120));
        let cancel = operation.check()?;
        let (mut reader, reusable) = loop {
            operation.check()?;
            let borrowed = cached.is_some();
            let mut reader = self.attach(&key, p, c, cancel, cached.take())?;
            operation.check()?;
            match reader.begin(combined) {
                Ok(reset) => break (reader, reset),
                Err(_) if cancel.is_cancelled() => return Err(QueryError::Cancelled),
                Err(_) if borrowed => {
                    cancel.clear();
                    continue;
                }
                Err(e) => return Err(e),
            }
        };
        operation.check()?;
        let result = run(&mut reader);
        // Reset failure destroys the connection. A delivered result is still
        // valid, and must not cause a retry. Cancellation sets the flag before
        // acquiring the interrupt slot, so clearing before checking it closes
        // the race even if the old interrupt is already in flight.
        let clean = result.is_ok() && reusable && !cancel.is_cancelled() && reader.reset();
        cancel.clear();
        if cancel.is_cancelled() {
            return Err(QueryError::Cancelled);
        }
        if clean {
            self.server_readers.recycle(reader, generation);
        }
        result
    }
}

// Locking reads and explicit sequence mutations require their original
// one-shot transaction semantics. Never retry a SELECT rejected as a write.
pub(crate) fn eligible(p: &Profile, sql: &str) -> bool {
    if !matches!(p.config.kind.as_str(), "postgres" | "mysql" | "mariadb") {
        return false;
    }
    !superlink_sql::lexer::code_spans(sql)
        .flat_map(|s| s.split(|c: char| !c.is_ascii_alphanumeric() && c != '_'))
        .any(|word| {
            ["share", "nextval", "setval", "next"]
                .iter()
                .any(|name| word.eq_ignore_ascii_case(name))
        })
}
