use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;
use superlink_domain::{DomainError, Draft, History, Profile, SavedQuery};

const SCHEMA_VERSION: i64 = 2;
const MAX_DRAFT_BYTES: usize = 1 << 20;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("state path must be absolute")]
    RelativePath,
    #[error("state schema {0} is newer than this application")]
    NewerSchema(i64),
    #[error("draft exceeds 1 MiB")]
    DraftTooLarge,
    #[error("credential reference is missing")]
    MissingSecretRef,
    #[error(transparent)]
    Domain(#[from] DomainError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

pub type StoreResult<T> = Result<T, StoreError>;

/// Continue using the original application's database and credential references.
/// A previous Rust snapshot must not hide later edits made in the original app.
pub fn workspace_path(root: &Path) -> PathBuf {
    let shared = root.join("state.sqlite");
    let current = root.join("state.db");
    // An interrupted legacy startup can leave an empty placeholder.
    if shared.is_file()
        && !(shared.metadata().is_ok_and(|m| m.len() == 0)
            && current.metadata().is_ok_and(|m| m.is_file() && m.len() > 0))
    {
        shared
    } else {
        current
    }
}

/// Application metadata. Credentials live in the vault, never here.
#[derive(Debug)]
pub struct Store {
    path: PathBuf,
    db: Arc<Mutex<Connection>>,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> StoreResult<Self> {
        let path = path.as_ref();
        if !path.is_absolute() {
            return Err(StoreError::RelativePath);
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
            harden_dir(parent)?;
        }
        OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(path)?;
        harden_file(path)?;

        let connection = Connection::open(path)?;
        connection.execute_batch("PRAGMA busy_timeout=5000; PRAGMA foreign_keys=ON;")?;
        let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(StoreError::NewerSchema(version));
        }
        connection.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;")?;
        let transaction = connection.unchecked_transaction()?;
        migrate(&transaction)?;
        ensure_optional_tables(&transaction)?;
        // Reject partial schemas before the UI can mistake failed reads for
        // an empty workspace and overwrite existing settings or drafts.
        for query in [
            "SELECT id,name,metadata,secret_ref,revision FROM profiles",
            "SELECT id,profile_id,metadata FROM drafts",
            "SELECT id,profile_id,text,success,rows_count,duration_ns,created_at FROM history",
            "SELECT key,value FROM settings",
            "SELECT id,profile_id,title,scope,schema_name,text,revision,updated_at FROM saved_queries",
            "SELECT id,secret_ref,revision FROM notebook",
            "SELECT id,payload FROM note_bodies",
            "SELECT id,metadata,secret_ref,revision FROM shell_hosts",
        ] {
            transaction.prepare(query)?;
        }
        transaction.commit()?;
        Ok(Self {
            path: path.to_path_buf(),
            db: Arc::new(Mutex::new(connection)),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 旧版（Fyne）把工作区写在同目录的 state.sqlite。目标库没有任何用户数据时
    /// 整表复制一次并写入标记，之后再清空数据也不会被旧库复活。
    pub fn import_legacy(&self, legacy: impl AsRef<Path>) -> StoreResult<bool> {
        let legacy = legacy.as_ref();
        if !legacy.is_file() {
            return Ok(false);
        }
        if same_file(legacy, &self.path) {
            return Ok(false);
        }
        let db = self.lock();
        if db
            .query_row(
                "SELECT value FROM settings WHERE key=?1",
                [LEGACY_IMPORT_KEY],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .is_some()
        {
            return Ok(false);
        }
        for table in LEGACY_TABLES {
            let count: i64 = db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })?;
            if count > 0 {
                return Ok(false);
            }
        }
        db.execute(
            "ATTACH DATABASE ?1 AS legacy",
            params![legacy.to_string_lossy()],
        )?;
        let imported = copy_legacy(&db);
        let _ = db.execute_batch("DETACH DATABASE legacy");
        imported
    }

    pub fn profiles(&self) -> StoreResult<Vec<Profile>> {
        let db = self.lock();
        let mut statement = db.prepare(
            "SELECT metadata,secret_ref,revision FROM profiles ORDER BY name COLLATE NOCASE,id",
        )?;
        let rows = statement.query_map([], read_profile_row)?;
        let mut profiles = Vec::new();
        for row in rows {
            profiles.push(row?);
        }
        Ok(profiles)
    }

    pub fn profile(&self, id: &str) -> StoreResult<Profile> {
        let db = self.lock();
        let found = db
            .query_row(
                "SELECT metadata,secret_ref,revision FROM profiles WHERE id=?",
                [id],
                read_profile_row,
            )
            .optional()?;
        found.ok_or(StoreError::Domain(DomainError::NotFound))
    }

    /// Compares revisions so two editors cannot overwrite each other.
    pub fn save_profile(&self, profile: &Profile) -> StoreResult<Profile> {
        let mut saved = profile.clone();
        saved.config = saved.config.clone().without_secrets();
        if saved.revision == 0 && saved.secret_ref.is_empty() {
            saved.secret_ref = new_secret_ref();
        }
        if saved.secret_ref.is_empty() {
            return Err(StoreError::MissingSecretRef);
        }
        let metadata = serde_json::to_string(&saved)?;
        let db = self.lock();
        let changed = if saved.revision == 0 {
            db.execute(
                "INSERT INTO profiles(id,name,metadata,secret_ref,revision) VALUES(?,?,?,?,1)
                 ON CONFLICT(id) DO NOTHING",
                params![saved.id, saved.name, metadata, saved.secret_ref],
            )?
        } else {
            db.execute(
                "UPDATE profiles SET name=?,metadata=?,secret_ref=?,revision=revision+1
                 WHERE id=? AND revision=?",
                params![
                    saved.name,
                    metadata,
                    saved.secret_ref,
                    saved.id,
                    saved.revision
                ],
            )?
        };
        if changed != 1 {
            return Err(StoreError::Domain(DomainError::Conflict));
        }
        saved.revision += 1;
        Ok(saved)
    }

    pub fn delete_profile(&self, id: &str, revision: i64) -> StoreResult<()> {
        let db = self.lock();
        let changed = db.execute(
            "DELETE FROM profiles WHERE id=? AND revision=?",
            params![id, revision],
        )?;
        if changed != 1 {
            return Err(StoreError::Domain(DomainError::Conflict));
        }
        Ok(())
    }

    pub fn drafts(&self) -> StoreResult<Vec<Draft>> {
        self.read_drafts("SELECT metadata FROM drafts ORDER BY rowid")
    }

    /// Closed legacy tabs stay on disk. Older drafts lack the closed flag.
    pub fn open_drafts(&self) -> StoreResult<Vec<Draft>> {
        self.read_drafts("SELECT metadata FROM drafts WHERE json_extract(metadata,'$.closed') IS NOT 1 ORDER BY rowid")
    }

    fn read_drafts(&self, sql: &str) -> StoreResult<Vec<Draft>> {
        let db = self.lock();
        let mut statement = db.prepare(sql)?;
        let rows = statement.query_map([], |row| {
            let raw: String = row.get(0)?;
            Ok(raw)
        })?;
        let mut drafts = Vec::new();
        for raw in rows {
            drafts.push(serde_json::from_str(&raw?)?);
        }
        Ok(drafts)
    }

    pub fn save_draft(&self, draft: &Draft) -> StoreResult<Draft> {
        if draft.text.len() > MAX_DRAFT_BYTES {
            return Err(StoreError::DraftTooLarge);
        }
        let mut saved = draft.clone();
        saved.updated_at = Some(chrono::Utc::now());
        let metadata = serde_json::to_string(&saved)?;
        let db = self.lock();
        db.execute(
            "INSERT INTO drafts(id,profile_id,metadata) VALUES(?,?,?)
             ON CONFLICT(id) DO UPDATE SET metadata=excluded.metadata,profile_id=excluded.profile_id",
            params![saved.id, saved.profile_id, metadata],
        )?;
        Ok(saved)
    }

    pub fn delete_draft(&self, id: &str) -> StoreResult<()> {
        let db = self.lock();
        db.execute("DELETE FROM drafts WHERE id=?", [id])?;
        Ok(())
    }

    /// History stores redacted query text supplied by the caller; never results.
    /// Returns the new row id so the caller can keep the unredacted text for
    /// this session only.
    pub fn add_history(&self, history: &History) -> StoreResult<i64> {
        let db = self.lock();
        db.execute(
            "INSERT INTO history(profile_id,text,success,rows_count,duration_ns,created_at)
             VALUES(?,?,?,?,?,?)",
            params![
                history.profile_id,
                history.text,
                history.success,
                history.rows,
                history.duration_ns as i64,
                chrono::Utc::now().timestamp_millis()
            ],
        )?;
        Ok(db.last_insert_rowid())
    }

    /// Newest first, bounded by the caller. Only redacted text is stored.
    pub fn history(&self, profile_id: &str, limit: usize) -> StoreResult<Vec<History>> {
        let db = self.lock();
        let mut statement = db.prepare(
            "SELECT id,profile_id,text,success,rows_count,duration_ns,created_at
             FROM history WHERE profile_id=? ORDER BY id DESC LIMIT ?",
        )?;
        let rows = statement.query_map(params![profile_id, limit.min(10000) as i64], |row| {
            Ok(History {
                id: row.get(0)?,
                profile_id: row.get(1)?,
                text: row.get(2)?,
                success: row.get(3)?,
                rows: row.get(4)?,
                duration_ns: row.get::<_, i64>(5)?.max(0) as u64,
                created_at: chrono::DateTime::from_timestamp_millis(row.get(6)?),
            })
        })?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    pub fn clear_history(&self, profile_id: &str) -> StoreResult<()> {
        let db = self.lock();
        db.execute("DELETE FROM history WHERE profile_id=?", [profile_id])?;
        Ok(())
    }

    pub fn saved_queries(&self, profile_id: &str) -> StoreResult<Vec<SavedQuery>> {
        let db = self.lock();
        let mut statement = db.prepare(
            "SELECT id,profile_id,title,scope,schema_name,text,revision,updated_at
             FROM saved_queries WHERE profile_id=? ORDER BY title COLLATE NOCASE,id",
        )?;
        let rows = statement.query_map([profile_id], |row| {
            Ok(SavedQuery {
                id: row.get(0)?,
                profile_id: row.get(1)?,
                title: row.get(2)?,
                scope: row.get(3)?,
                schema: row.get(4)?,
                text: row.get(5)?,
                revision: row.get(6)?,
                updated_at: chrono::DateTime::from_timestamp_millis(row.get(7)?),
            })
        })?;
        let mut queries = Vec::new();
        for row in rows {
            queries.push(row?);
        }
        Ok(queries)
    }

    /// Every saved statement regardless of connection, newest first.
    pub fn all_saved_queries(&self) -> StoreResult<Vec<SavedQuery>> {
        let db = self.lock();
        let mut statement = db.prepare(
            "SELECT id,profile_id,title,scope,schema_name,text,revision,updated_at
             FROM saved_queries ORDER BY updated_at DESC, title COLLATE NOCASE",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(SavedQuery {
                id: row.get(0)?,
                profile_id: row.get(1)?,
                title: row.get(2)?,
                scope: row.get(3)?,
                schema: row.get(4)?,
                text: row.get(5)?,
                revision: row.get(6)?,
                updated_at: chrono::DateTime::from_timestamp_millis(row.get(7)?),
            })
        })?;
        let mut queries = Vec::new();
        for row in rows {
            queries.push(row?);
        }
        Ok(queries)
    }

    /// Optimistic concurrency keeps two editors from clobbering each other.
    pub fn save_saved_query(&self, query: &SavedQuery) -> StoreResult<SavedQuery> {
        let mut saved = query.clone();
        let now = chrono::Utc::now();
        let db = self.lock();
        let changed = if saved.revision == 0 {
            db.execute(
                "INSERT INTO saved_queries
                 (id,profile_id,title,scope,schema_name,text,revision,updated_at)
                 VALUES(?,?,?,?,?,?,1,?)",
                params![
                    saved.id,
                    saved.profile_id,
                    saved.title,
                    saved.scope,
                    saved.schema,
                    saved.text,
                    now.timestamp_millis()
                ],
            )?
        } else {
            db.execute(
                "UPDATE saved_queries SET title=?,scope=?,schema_name=?,text=?,revision=revision+1,
                 updated_at=? WHERE id=? AND revision=?",
                params![
                    saved.title,
                    saved.scope,
                    saved.schema,
                    saved.text,
                    now.timestamp_millis(),
                    saved.id,
                    saved.revision
                ],
            )?
        };
        if changed != 1 {
            return Err(StoreError::Domain(DomainError::QueryConflict));
        }
        saved.revision += 1;
        saved.updated_at = Some(now);
        Ok(saved)
    }

    pub fn delete_saved_query(&self, id: &str) -> StoreResult<()> {
        let db = self.lock();
        db.execute("DELETE FROM saved_queries WHERE id=?", [id])?;
        Ok(())
    }

    pub fn shell_hosts(&self) -> StoreResult<Vec<superlink_domain::ShellHost>> {
        let db = self.lock();
        let mut statement =
            db.prepare("SELECT metadata,secret_ref,revision FROM shell_hosts ORDER BY rowid")?;
        let rows = statement.query_map([], read_shell_host_row)?;
        let mut hosts = Vec::new();
        for row in rows {
            hosts.push(row?);
        }
        Ok(hosts)
    }

    /// Creates or updates a host under the same revision discipline as profiles.
    pub fn save_shell_host(
        &self,
        host: &superlink_domain::ShellHost,
    ) -> StoreResult<superlink_domain::ShellHost> {
        let mut saved = host.clone();
        if saved.revision == 0 && saved.secret_ref.is_empty() {
            saved.secret_ref = new_secret_ref();
        }
        if saved.secret_ref.is_empty() {
            return Err(StoreError::MissingSecretRef);
        }
        let metadata = serde_json::to_string(&saved)?;
        let db = self.lock();
        let changed = if saved.revision == 0 {
            db.execute(
                "INSERT INTO shell_hosts(id,metadata,secret_ref,revision) VALUES(?,?,?,1)
                 ON CONFLICT(id) DO NOTHING",
                params![saved.id, metadata, saved.secret_ref],
            )?
        } else {
            db.execute(
                "UPDATE shell_hosts SET metadata=?,secret_ref=?,revision=revision+1
                 WHERE id=? AND revision=?",
                params![metadata, saved.secret_ref, saved.id, saved.revision],
            )?
        };
        if changed != 1 {
            return Err(StoreError::Domain(DomainError::Conflict));
        }
        saved.revision += 1;
        Ok(saved)
    }

    pub fn delete_shell_host(&self, id: &str, revision: i64) -> StoreResult<()> {
        let db = self.lock();
        let changed = db.execute(
            "DELETE FROM shell_hosts WHERE id=? AND revision=?",
            params![id, revision],
        )?;
        if changed != 1 {
            return Err(StoreError::Domain(DomainError::Conflict));
        }
        Ok(())
    }

    /// Publish the encrypted index and any batch of independently sealed bodies atomically.
    pub fn notebook_ref(&self) -> StoreResult<Option<(String, i64)>> {
        let db = self.lock();
        db.query_row(
            "SELECT secret_ref,revision FROM notebook WHERE id=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(StoreError::from)
    }

    /// Publishes a new snapshot reference only when the caller saw the latest
    /// revision, so two windows cannot silently drop notes.
    pub fn save_notebook_ref(&self, secret_ref: &str, expected_revision: i64) -> StoreResult<i64> {
        self.publish_notes(secret_ref, expected_revision, None, &[])
    }

    pub fn note_ciphertext(&self, id: &str) -> StoreResult<Option<Vec<u8>>> {
        let db = self.lock();
        let mut read =
            db.prepare_cached("SELECT payload FROM note_bodies WHERE id=? AND length(payload)<=?")?;
        Ok(read
            .query_row(
                params![id, (superlink_domain::note::MAX_NOTE_BODY + 64) as i64],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn publish_notes(
        &self,
        secret_ref: &str,
        expected_revision: i64,
        batch: Option<&crate::secrets::NoteBatch>,
        discard: &[&str],
    ) -> StoreResult<i64> {
        let mut conn = self.lock();
        let db = conn.transaction()?;
        let changed = if expected_revision == 0 {
            db.execute(
                "INSERT INTO notebook(id,secret_ref,revision) VALUES(1,?,1)
                 ON CONFLICT(id) DO NOTHING",
                [secret_ref],
            )?
        } else {
            db.execute(
                "UPDATE notebook SET secret_ref=?,revision=revision+1 WHERE id=1 AND revision=?",
                params![secret_ref, expected_revision],
            )?
        };
        if changed != 1 {
            return Err(StoreError::Domain(DomainError::Conflict));
        }
        if let Some(batch) = batch {
            let mut insert = db.prepare("INSERT INTO note_bodies(id,payload) VALUES(?,?)")?;
            for (id, data) in &batch.entries {
                insert.execute(params![id, data])?;
            }
        }
        if !discard.is_empty() {
            let mut delete = db.prepare("DELETE FROM note_bodies WHERE id=?")?;
            for id in discard {
                delete.execute([id])?;
            }
        }
        db.commit()?;
        Ok(expected_revision + 1)
    }

    pub fn setting(&self, key: &str) -> StoreResult<Option<Value>> {
        let db = self.lock();
        let raw: Option<String> = db
            .query_row("SELECT value FROM settings WHERE key=?", [key], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(raw.map(|text| serde_json::from_str(&text).unwrap_or(Value::String(text))))
    }

    pub fn settings_snapshot(&self) -> StoreResult<std::collections::HashMap<String, Value>> {
        let db = self.lock();
        let mut statement =
            db.prepare("SELECT key,value FROM settings ORDER BY rowid DESC LIMIT 65536")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut result = std::collections::HashMap::new();
        for row in rows {
            let (key, raw) = row?;
            let value = serde_json::from_str(&raw).unwrap_or(Value::String(raw));
            result.insert(key, value);
        }
        Ok(result)
    }

    pub fn set_setting(&self, key: &str, value: &Value) -> StoreResult<()> {
        let db = self.lock();
        db.execute(
            "INSERT INTO settings(key,value) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, serde_json::to_string(value)?],
        )?;
        Ok(())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn read_shell_host_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<superlink_domain::ShellHost> {
    let raw: String = row.get(0)?;
    let secret_ref: String = row.get(1)?;
    let revision: i64 = row.get(2)?;
    let mut host: superlink_domain::ShellHost = serde_json::from_str(&raw).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
    })?;
    host.secret_ref = secret_ref;
    host.revision = revision;
    Ok(host)
}

fn read_profile_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Profile> {
    let raw: String = row.get(0)?;
    let secret_ref: String = row.get(1)?;
    let revision: i64 = row.get(2)?;
    let mut profile: Profile = serde_json::from_str(&raw).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
    })?;
    profile.secret_ref = secret_ref;
    profile.revision = revision;
    Ok(profile)
}

fn migrate(connection: &Connection) -> StoreResult<()> {
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(StoreError::NewerSchema(version));
    }
    if version == SCHEMA_VERSION {
        return Ok(());
    }
    if version == 0 {
        connection.execute_batch(
                "CREATE TABLE profiles(id TEXT PRIMARY KEY, name TEXT NOT NULL, metadata TEXT NOT NULL, secret_ref TEXT NOT NULL, revision INTEGER NOT NULL);
                 CREATE TABLE drafts(id TEXT PRIMARY KEY, profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE, metadata TEXT NOT NULL);
                 CREATE TABLE history(id INTEGER PRIMARY KEY AUTOINCREMENT, profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE, text TEXT NOT NULL, success INTEGER NOT NULL, rows_count INTEGER NOT NULL, duration_ns INTEGER NOT NULL, created_at INTEGER NOT NULL);
                 CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 PRAGMA user_version=1;",
            )?;
    }
    connection.execute_batch(
            "CREATE TABLE saved_queries(id TEXT PRIMARY KEY, profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE, title TEXT NOT NULL, scope TEXT NOT NULL, schema_name TEXT NOT NULL, text TEXT NOT NULL, revision INTEGER NOT NULL, updated_at INTEGER NOT NULL);
             PRAGMA user_version=2;",
        )?;
    Ok(())
}

/// Tables the Go build creates on first use. Keeping them idempotent lets both
/// implementations share one workspace without a migration bump.
fn ensure_optional_tables(connection: &Connection) -> StoreResult<()> {
    connection.execute_batch(
        "CREATE INDEX IF NOT EXISTS history_profile_recent ON history(profile_id,id DESC);
         CREATE TABLE IF NOT EXISTS note_bodies(id TEXT PRIMARY KEY, payload BLOB NOT NULL);
         CREATE TABLE IF NOT EXISTS notebook(id INTEGER PRIMARY KEY CHECK(id=1), secret_ref TEXT NOT NULL, revision INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS shell_hosts(id TEXT PRIMARY KEY, metadata TEXT NOT NULL, secret_ref TEXT NOT NULL, revision INTEGER NOT NULL);",
    )?;
    Ok(())
}

/// 复制顺序保证子表先有父行，外键开启时也能一次导入。
const LEGACY_TABLES: [&str; 7] = [
    "profiles",
    "shell_hosts",
    "notebook",
    "note_bodies",
    "saved_queries",
    "drafts",
    "history",
];
const LEGACY_IMPORT_KEY: &str = "legacy.imported";

fn same_file(left: &Path, right: &Path) -> bool {
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

fn table_columns(db: &Connection, schema: &str, table: &str) -> StoreResult<Vec<String>> {
    let mut statement = db.prepare(&format!("PRAGMA {schema}.table_info({table})"))?;
    let names = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(names)
}

/// 逐表检查列是否一致后再复制，旧版本缺列时放弃而不是留下半份数据。
fn copy_legacy(db: &Connection) -> StoreResult<bool> {
    let transaction = db.unchecked_transaction()?;
    let version: i64 = transaction.query_row("PRAGMA legacy.user_version", [], |r| r.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(StoreError::NewerSchema(version));
    }
    let mut tables = Vec::new();
    for table in LEGACY_TABLES.into_iter().chain(["settings"]) {
        let source = table_columns(&transaction, "legacy", table)?;
        if source.is_empty()
            && (matches!(table, "shell_hosts" | "notebook" | "note_bodies")
                || (table == "saved_queries" && version == 1))
        {
            continue;
        }
        if source.is_empty() || source != table_columns(&transaction, "main", table)? {
            return Ok(false);
        }
        if table != "settings" {
            tables.push(table);
        }
    }
    for table in tables {
        transaction.execute(
            &format!("INSERT INTO main.{table} SELECT * FROM legacy.{table}"),
            [],
        )?;
    }
    transaction.execute(
        "INSERT OR IGNORE INTO settings SELECT * FROM legacy.settings",
        [],
    )?;
    if let Some(appearance) = transaction
        .query_row(
            "SELECT value FROM legacy.settings WHERE key='ui.appearance'",
            [],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    {
        let appearance = serde_json::from_str::<String>(&appearance).unwrap_or(appearance);
        let mode = match appearance.as_str() {
            "light" => "light",
            "dark" => "dark",
            _ => "system",
        };
        transaction.execute(
            "INSERT OR IGNORE INTO settings(key,value) VALUES('theme',?)",
            [serde_json::to_string(&Value::String(mode.to_string()))?],
        )?;
    }
    transaction.execute(
        "INSERT OR REPLACE INTO settings(key,value) VALUES(?1,'state.sqlite')",
        [LEGACY_IMPORT_KEY],
    )?;
    transaction.commit()?;
    Ok(true)
}

fn new_secret_ref() -> String {
    format!("local:v1:{}", uuid::Uuid::new_v4())
}

#[cfg(unix)]
fn harden_dir(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn harden_dir(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn harden_file(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn harden_file(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests;
