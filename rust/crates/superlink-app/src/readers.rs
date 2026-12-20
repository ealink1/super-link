//! Bounded exclusive read leases. SQLite and remote connections have
//! independent idle limits. Neither pool holds its lock during I/O.
use crate::{Credentials, QueryCancel, QueryError, QueryService, query::NativeKind};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use superlink_domain::Profile;
use superlink_drivers::NativeSqlite;

const CAPACITY: usize = 4;
const TTL: Duration = Duration::from_secs(15);

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Key {
    id: String,
    revision: i64,
    scope: String,
    identity: Identity,
}

#[derive(Clone, PartialEq, Eq)]
enum Identity {
    Server([u8; 32]),
    Catalog([u8; 32]),
    File {
        path: PathBuf,
        #[cfg(unix)]
        file: (u64, u64),
        #[cfg(not(unix))]
        file: std::time::SystemTime,
    },
}

pub(crate) struct Reader<D = NativeSqlite, S = crate::inspection::Snapshot> {
    key: Key,
    pub db: D,
    pub snapshot: Option<S>,
    since: Instant,
    opened: Instant,
}

struct Idle<D, S> {
    entries: Vec<Reader<D, S>>,
    generation: u64,
    sweeper: Option<std::sync::mpsc::Sender<()>>,
}

pub(crate) struct Pool<D = NativeSqlite, S = crate::inspection::Snapshot>(Arc<Mutex<Idle<D, S>>>);

impl<D, S> Default for Pool<D, S> {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Idle {
            entries: Vec::new(),
            generation: 0,
            sweeper: None,
        })))
    }
}

impl<D: Send + 'static, S: Send + 'static> Pool<D, S> {
    fn take(&self, key: &Key) -> (u64, Option<Reader<D, S>>) {
        let (generation, cached) = {
            let mut idle = self.0.lock().unwrap();
            let cached = idle
                .entries
                .iter()
                .position(|r| &r.key == key)
                .map(|i| idle.entries.remove(i));
            (idle.generation, cached)
        };
        (generation, cached.filter(|r| r.since.elapsed() < TTL))
    }
    fn release(&self, id: &str) {
        let mut idle = self.0.lock().unwrap();
        idle.generation = idle.generation.wrapping_add(1);
        let removed: Vec<_> = idle.entries.extract_if(.., |r| r.key.id == id).collect();
        drop(idle);
        drop(removed);
    }
    fn recycle(&self, mut reader: Reader<D, S>, generation: u64) {
        let mut idle = self.0.lock().unwrap();
        if idle.generation != generation {
            return;
        }
        reader.since = Instant::now();
        let evicted = if let Some(index) = idle.entries.iter().position(|r| r.key == reader.key) {
            if idle.entries[index].snapshot.is_some() && reader.snapshot.is_none() {
                return;
            }
            Some(idle.entries.swap_remove(index))
        } else if idle.entries.len() >= CAPACITY {
            Some(idle.entries.remove(0))
        } else {
            None
        };
        if idle.sweeper.is_none() {
            let (lifetime, end) = std::sync::mpsc::channel();
            let weak = Arc::downgrade(&self.0);
            if std::thread::Builder::new()
                .name("reader-idle".into())
                .spawn(move || {
                    loop {
                        if !matches!(
                            end.recv_timeout(TTL),
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                        ) {
                            return;
                        }
                        let Some(pool) = weak.upgrade() else { return };
                        let mut idle = pool.lock().unwrap();
                        let expired: Vec<_> = idle
                            .entries
                            .extract_if(.., |r| r.since.elapsed() >= TTL)
                            .collect();
                        let done = idle.entries.is_empty();
                        if done {
                            idle.sweeper = None;
                        }
                        drop(idle);
                        drop(expired);
                        if done {
                            return;
                        }
                    }
                })
                .is_err()
            {
                return;
            }
            idle.sweeper = Some(lifetime);
        }
        idle.entries.push(reader);
        drop(idle);
        drop(evicted);
    }
}

impl QueryService {
    /// Call on a worker. In-flight reads that started before disconnect are
    /// allowed to finish, but cannot refill the pool.
    pub fn release_readers(&self, id: &str) {
        self.readers.release(id);
        self.server_readers.release(id);
    }

    pub(crate) fn reader_key(&self, p: &Profile, c: &Credentials, scope: &str) -> Option<Key> {
        let cfg = &p.config;
        if cfg.kind != "sqlite"
            || !c.is_empty()
            || !cfg.password.is_empty()
            || self.operation_target(cfg, p.sql_dialect()) != Some(NativeKind::Sqlite)
        {
            return None;
        }
        let path = PathBuf::from(cfg.database.trim());
        if !path.is_absolute() {
            return None;
        }
        let metadata = path.metadata().ok()?;
        if !metadata.is_file() {
            return None;
        }
        #[cfg(unix)]
        let file = {
            use std::os::unix::fs::MetadataExt;
            (metadata.dev(), metadata.ino())
        };
        #[cfg(not(unix))]
        let file = metadata.created().ok()?;
        Some(Key {
            id: p.id.clone(),
            revision: p.revision,
            scope: scope.into(),
            identity: Identity::File { path, file },
        })
    }

    pub(crate) fn with_reader<T>(
        &self,
        key: Key,
        cancel: &QueryCancel,
        run: impl FnOnce(&mut Reader) -> Result<T, QueryError>,
    ) -> Result<T, QueryError> {
        if cancel.is_cancelled() {
            return Err(QueryError::Cancelled);
        }
        let (generation, cached) = self.readers.take(&key);
        let Identity::File { path, .. } = &key.identity else {
            return Err(QueryError::InvalidProfile);
        };
        let mut reader = match cached {
            Some(r) => r,
            None => Reader {
                db: NativeSqlite::open_reader(path)?,
                key,
                since: Instant::now(),
                opened: Instant::now(),
                snapshot: None,
            },
        };
        let reset = reader.db.reader_cancel(cancel);
        if cancel.is_cancelled() {
            return Err(QueryError::Cancelled);
        }
        let result = run(&mut reader);
        reset(&reader.db);
        if cancel.is_cancelled() {
            return Err(QueryError::Cancelled);
        }
        if result.is_ok() && reader.db.is_autocommit() {
            self.readers.recycle(reader, generation)
        }
        result
    }
}

pub(crate) mod server;
#[cfg(test)]
mod tests;
