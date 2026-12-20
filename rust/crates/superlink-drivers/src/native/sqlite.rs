//! 进程内原生驱动。首个移植目标：SQLite。
//!
//! SQLite 原生实现复用于桌面进程与独立 Rust agent，提供查询、目录与事务
//! 四个方法；这个模块从 SQLite 开始把该子集搬到进程内，其余驱动暂时仍走 agent。

use std::time::Instant;
mod streaming;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use rusqlite::types::{Value as SqlValue, ValueRef};
use rusqlite::{Connection, OptionalExtension, params_from_iter};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use superlink_domain::{Column, ConnectionConfig, ResultSet};

use crate::session::DriverError;

use super::structure::{
    CheckEntry, ColumnEntry, ForeignKeyEntry, IndexEntry, TableEntry, TableStructure,
};

/// SQLite built into the process; no agent binary needed.
pub struct NativeSqlite {
    conn: Connection,
    timeout_ms: u64,
}

impl NativeSqlite {
    /// A pooled handle never creates a file or accepts a write.
    pub fn open_reader(path: &std::path::Path) -> Result<Self, DriverError> {
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|err| DriverError::Native(format!("打开 SQLite 失败：{err}")))?;
        Ok(Self {
            conn,
            timeout_ms: 0,
        })
    }

    pub fn is_autocommit(&self) -> bool {
        self.conn.is_autocommit()
    }

    /// Synchronize with an interrupt already taken by a previous caller. A
    /// delayed callback must never reach the next user of this connection.
    pub fn reader_cancel(
        &self,
        cancel: &superlink_infra::QueryCancel,
    ) -> impl FnOnce(&Self) + use<> {
        let flag = cancel.clone();
        self.conn
            .progress_handler(1000, Some(move || flag.is_cancelled()));
        let handle = std::sync::Arc::new(std::sync::Mutex::new(Some(
            self.conn.get_interrupt_handle(),
        )));
        let active = handle.clone();
        cancel.on_cancel(move || {
            if let Some(db) = active.lock().unwrap().as_ref() {
                db.interrupt();
            }
        });
        move |db| {
            handle.lock().unwrap().take();
            db.conn.progress_handler(0, None::<fn() -> bool>);
        }
    }

    pub fn set_cancellation(&self, cancel: &superlink_infra::QueryCancel) {
        let flag = cancel.clone();
        self.conn
            .progress_handler(1_000, Some(move || flag.is_cancelled()));
        let handle = self.conn.get_interrupt_handle();
        cancel.on_cancel(move || handle.interrupt());
    }
    pub fn open(config: &ConnectionConfig) -> Result<Self, DriverError> {
        let path = config.database.trim();
        if path.is_empty() {
            return Err(DriverError::Native("sqlite 需要数据库文件路径".into()));
        }
        let conn = Connection::open(path)
            .map_err(|err| DriverError::Native(format!("打开 SQLite 失败：{err}")))?;
        Ok(Self {
            conn,
            timeout_ms: u64::from(config.query_timeout).saturating_mul(1000),
        })
    }

    pub fn timeout_ms(&self) -> u64 {
        self.timeout_ms
    }

    pub fn revision(&self) -> &'static str {
        "native-sqlite"
    }

    /// 单条语句；多语句与事务会话仍由 agent 承担。
    pub fn query(
        &self,
        sql: &str,
        args: &[Value],
        max_rows: u32,
    ) -> Result<ResultSet, DriverError> {
        self.query_with_budget(sql, args, max_rows, &mut Default::default())
    }

    /// Charge rows while decoding, sharing the caller's remaining allowance
    /// across statements instead of serializing retained rows a second time.
    pub fn query_with_budget(
        &self,
        sql: &str,
        args: &[Value],
        max_rows: u32,
        memory: &mut crate::budget::ResultBudget,
    ) -> Result<ResultSet, DriverError> {
        self.query_display(
            sql,
            args,
            max_rows,
            crate::budget::DisplayRows::new(memory, None),
        )
    }

    pub fn query_display(
        &self,
        sql: &str,
        args: &[Value],
        max_rows: u32,
        mut rows_out: crate::budget::DisplayRows<'_>,
    ) -> Result<ResultSet, DriverError> {
        let started = Instant::now();
        let params = to_sql_params(args)?;
        let mut statement = self
            .conn
            .prepare(sql)
            .map_err(|err| DriverError::Native(format!("SQL 准备失败：{err}")))?;

        if statement.column_count() == 0 {
            let affected = statement
                .execute(params_from_iter(params))
                .map_err(|err| DriverError::Native(format!("执行失败：{err}")))?;
            return Ok(ResultSet {
                columns: Vec::new(),
                rows: Vec::new(),
                messages: Vec::new(),
                rows_affected: affected as i64,
                truncated: false,
                duration_ns: started.elapsed().as_nanos() as u64,
            });
        }

        // A reused SQLite connection can recompile SELECT * on its first
        // step after external DDL. Read names after that step, even at EOF.
        let names = |stmt: &rusqlite::Statement<'_>| -> Vec<Column> {
            stmt.column_names()
                .into_iter()
                .map(|name| Column {
                    id: name.to_owned(),
                    name: name.to_owned(),
                })
                .collect()
        };
        let mut columns = Vec::new();
        let limit = if max_rows == 0 { u32::MAX } else { max_rows };
        let mut truncated = false;
        let mut rows = statement
            .query(params_from_iter(params))
            .map_err(|err| DriverError::Native(format!("查询失败：{err}")))?;
        while let Some(row) = rows
            .next()
            .map_err(|err| DriverError::Native(format!("读取行失败：{err}")))?
        {
            if columns.is_empty() {
                columns = names(row.as_ref());
            }
            if rows_out.count() as u32 >= limit {
                truncated = true;
                break;
            }
            let mut values = Vec::with_capacity(columns.len());
            for index in 0..columns.len() {
                let raw = row
                    .get_ref(index)
                    .map_err(|err| DriverError::Native(format!("读取列失败：{err}")))?;
                values.push(to_json(raw));
            }
            if !rows_out.push(&columns, values)? {
                truncated = true;
                break;
            }
        }

        drop(rows);
        if columns.is_empty() {
            columns = names(&statement);
        }
        Ok(ResultSet {
            columns,
            rows: rows_out.tail(),
            truncated,
            duration_ns: started.elapsed().as_nanos() as u64,
            ..Default::default()
        })
    }
}

impl NativeSqlite {
    /// 只列用户对象，跳过 sqlite_ 内部表。
    pub fn tables(&self) -> Result<Vec<TableEntry>, DriverError> {
        let mut statement = self
            .conn
            .prepare(
                "SELECT name, type FROM sqlite_master
                 WHERE type IN ('table','view') AND lower(substr(name,1,7)) != 'sqlite_'
                 ORDER BY name",
            )
            .map_err(|err| DriverError::Native(format!("读取表列表失败：{err}")))?;
        let rows = statement
            .query_map([], |row| {
                Ok(TableEntry {
                    name: row.get(0)?,
                    kind: row.get(1)?,
                })
            })
            .map_err(|err| DriverError::Native(format!("读取表列表失败：{err}")))?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row.map_err(|err| DriverError::Native(format!("读取表名失败：{err}")))?);
        }
        Ok(entries)
    }

    /// 在单个事务里执行多条 DDL/DML；失败即整体回滚。
    pub fn execute_batch(&self, statements: &[String]) -> Result<(), DriverError> {
        let transaction = self
            .conn
            .unchecked_transaction()
            .map_err(|err| DriverError::Native(format!("开启事务失败：{err}")))?;
        for statement in statements {
            transaction
                .execute_batch(statement)
                .map_err(|err| DriverError::Native(format!("执行失败：{err}")))?;
        }
        transaction
            .commit()
            .map_err(|err| DriverError::Native(format!("提交失败：{err}")))
    }

    /// SQLite 没有多库层级，返回空列表表示直接展示表。
    pub fn databases(&self) -> Result<Vec<String>, DriverError> {
        Ok(Vec::new())
    }

    /// 一次取齐列、索引、外键与检查约束。
    pub fn structure(&self, table: &str) -> Result<TableStructure, DriverError> {
        Ok(TableStructure {
            columns: self.columns(table)?,
            indexes: self.indexes(table)?,
            foreign_keys: self.foreign_keys(table)?,
            checks: self.checks(table)?,
        })
    }

    /// SQLite 没有检查约束目录，只能从建表语句里提取 `CHECK (...)`。
    fn checks(&self, table: &str) -> Result<Vec<CheckEntry>, DriverError> {
        let mut statement = self
            .conn
            .prepare("SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?1")
            .map_err(|err| DriverError::Native(format!("读取检查约束失败：{err}")))?;
        let sql = statement
            .query_row([table], |row| row.get::<_, Option<String>>(0))
            .optional()
            .map_err(|err| DriverError::Native(format!("读取检查约束失败：{err}")))?
            .flatten()
            .unwrap_or_default();
        Ok(check_expressions(&sql))
    }

    /// PRAGMA index_list + index_info；跳过 sqlite_autoindex 与主键自动索引。
    fn indexes(&self, table: &str) -> Result<Vec<IndexEntry>, DriverError> {
        let quoted = table.replace('"', "\"\"");
        let mut statement = self
            .conn
            .prepare(&format!("PRAGMA index_list(\"{quoted}\")"))
            .map_err(|err| DriverError::Native(format!("读取索引失败：{err}")))?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)? == 1,
                    row.get::<_, String>(3).unwrap_or_default(),
                ))
            })
            .map_err(|err| DriverError::Native(format!("读取索引失败：{err}")))?;
        let mut list = Vec::new();
        for row in rows {
            let (name, unique, origin) =
                row.map_err(|err| DriverError::Native(format!("读取索引名失败：{err}")))?;
            if origin == "pk" || name.starts_with("sqlite_autoindex") {
                continue;
            }
            let mut info = self
                .conn
                .prepare(&format!(
                    "PRAGMA index_info(\"{}\" )",
                    name.replace('"', "\"\"")
                ))
                .map_err(|err| DriverError::Native(format!("读取索引列失败：{err}")))?;
            let columns = info
                .query_map([], |row| row.get::<_, Option<String>>(2))
                .map_err(|err| DriverError::Native(format!("读取索引列失败：{err}")))?
                .filter_map(|value| value.ok().flatten())
                .collect();
            list.push(IndexEntry::new(name, columns, unique));
        }
        Ok(list)
    }

    /// PRAGMA foreign_key_list：id, seq, table, from, to。
    fn foreign_keys(&self, table: &str) -> Result<Vec<ForeignKeyEntry>, DriverError> {
        let quoted = table.replace('"', "\"\"");
        let mut statement = self
            .conn
            .prepare(&format!("PRAGMA foreign_key_list(\"{quoted}\")"))
            .map_err(|err| DriverError::Native(format!("读取外键失败：{err}")))?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<String>>(4)?,
                ))
            })
            .map_err(|err| DriverError::Native(format!("读取外键失败：{err}")))?;
        let mut grouped: Vec<(i64, String, Vec<String>, Vec<String>)> = Vec::new();
        for row in rows {
            let (id, target, from, to) =
                row.map_err(|err| DriverError::Native(format!("读取外键行失败：{err}")))?;
            match grouped.iter_mut().find(|entry| entry.0 == id) {
                Some(entry) => {
                    if let Some(from) = from {
                        entry.2.push(from);
                    }
                    if let Some(to) = to {
                        entry.3.push(to);
                    }
                }
                None => grouped.push((
                    id,
                    target,
                    from.into_iter().collect(),
                    to.into_iter().collect(),
                )),
            }
        }
        Ok(grouped
            .into_iter()
            .map(
                |(id, referenced_table, columns, referenced_columns)| ForeignKeyEntry {
                    name: format!("fk_{table}_{id}"),
                    columns,
                    referenced_table,
                    referenced_columns,
                },
            )
            .collect())
    }

    /// PRAGMA table_info：cid, name, type, notnull, dflt_value, pk。
    pub fn columns(&self, table: &str) -> Result<Vec<ColumnEntry>, DriverError> {
        let quoted = table.replace('"', "\"\"");
        let mut statement = self
            .conn
            .prepare(&format!("PRAGMA table_xinfo(\"{quoted}\")"))
            .map_err(|err| DriverError::Native(format!("读取列失败：{err}")))?;
        let rows = statement
            .query_map([], |row| {
                Ok(ColumnEntry {
                    name: row.get(1)?,
                    data_type: row.get::<_, String>(2).unwrap_or_default(),
                    nullable: row.get::<_, i64>(3).unwrap_or(0) == 0,
                    primary_key: row.get::<_, i64>(5).unwrap_or(0) > 0,
                    default_value: row.get(4)?,
                    extra: if row.get::<_, i64>(6).unwrap_or(0) > 0 {
                        "generated".into()
                    } else {
                        String::new()
                    },
                    comment: None,
                })
            })
            .map_err(|err| DriverError::Native(format!("读取列失败：{err}")))?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row.map_err(|err| DriverError::Native(format!("读取列定义失败：{err}")))?);
        }
        Ok(entries)
    }
}

/// JSON 参数只支持标量；BLOB 用 base64 与 Go 侧保持一致。
/// 从建表语句里提取所有 `CHECK (表达式)`；括号内允许嵌套括号与字符串。
fn check_expressions(sql: &str) -> Vec<CheckEntry> {
    let bytes = sql.as_bytes();
    let lower = sql.to_ascii_lowercase();
    let mut checks = Vec::new();
    let mut cursor = 0;
    while let Some(offset) = lower[cursor..].find("check") {
        let start = cursor + offset;
        let after = start + "check".len();
        // `check` 必须是独立关键字，避免命中 constraint 名里的同名片段。
        let boundary = lower
            .as_bytes()
            .get(after)
            .is_some_and(|b| b.is_ascii_whitespace());
        cursor = after;
        if !boundary {
            continue;
        }
        let Some(open) = lower[after..].find('(') else {
            break;
        };
        let open = after + open;
        let mut depth = 0usize;
        let mut index = open;
        while index < bytes.len() {
            match bytes[index] {
                b'\'' => {
                    index += 1;
                    while index < bytes.len() && bytes[index] != b'\'' {
                        index += 1;
                    }
                }
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        let expression = sql[open + 1..index].trim().to_owned();
        if !expression.is_empty() && checks.len() < 4096 {
            checks.push(CheckEntry {
                name: format!("check_{}", checks.len() + 1),
                expression,
            });
        }
        cursor = index + 1;
    }
    checks
}

fn to_sql_params(args: &[Value]) -> Result<Vec<SqlValue>, DriverError> {
    args.iter()
        .map(|value| {
            if let Some(bytes) = crate::arguments::binary(value)? {
                return Ok(SqlValue::Blob(bytes));
            }
            match value {
                Value::Null => Ok(SqlValue::Null),
                Value::Bool(flag) => Ok(SqlValue::Integer(i64::from(*flag))),
                Value::Number(number) => number
                    .as_i64()
                    .map(SqlValue::Integer)
                    .or_else(|| number.as_f64().map(SqlValue::Real))
                    .ok_or_else(|| DriverError::Native("不支持的数值参数".into())),
                Value::String(text) => Ok(SqlValue::Text(text.clone())),
                _ => Err(DriverError::Native("参数只支持标量".into())),
            }
        })
        .collect()
}

fn to_json(value: ValueRef<'_>) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(number) => Value::from(number),
        ValueRef::Real(number) => Value::from(number),
        ValueRef::Text(text) => Value::String(String::from_utf8_lossy(text).into_owned()),
        ValueRef::Blob(bytes) => Value::String(BASE64.encode(bytes)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_config() -> (ConnectionConfig, std::path::PathBuf) {
        let path =
            std::env::temp_dir().join(format!("superlink-native-{}.db", uuid::Uuid::new_v4()));
        (
            ConnectionConfig {
                kind: "sqlite".into(),
                database: path.to_string_lossy().into_owned(),
                ..Default::default()
            },
            path,
        )
    }

    #[test]
    fn extracts_check_constraints_from_create_statement() {
        let checks = check_expressions(
            "CREATE TABLE t(id INTEGER, qty INTEGER CHECK (qty > 0), tag TEXT, \
             CONSTRAINT ck_tag CHECK (tag IN ('a','b)')))",
        );
        assert_eq!(checks.len(), 2);
        assert_eq!(checks[0].expression, "qty > 0");
        assert_eq!(checks[1].expression, "tag IN ('a','b)')");
        assert!(check_expressions("CREATE TABLE t(id INTEGER)").is_empty());
    }

    #[test]
    fn runs_statements_and_reads_rows() {
        let (config, path) = temp_config();
        let driver = NativeSqlite::open(&config).unwrap();
        driver
            .query("CREATE TABLE t(id INTEGER, name TEXT)", &[], 0)
            .unwrap();
        let changed = driver
            .query("INSERT INTO t VALUES (1, 'a'), (2, 'b')", &[], 0)
            .unwrap();
        assert_eq!(changed.rows_affected, 2);

        let result = driver
            .query("SELECT id, name FROM t ORDER BY id", &[], 10)
            .unwrap();
        assert_eq!(result.columns.len(), 2);
        assert_eq!(
            result.rows,
            vec![vec![json!(1), json!("a")], vec![json!(2), json!("b")],]
        );
        assert!(!result.truncated);
        drop(driver);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn enforces_the_row_budget() {
        let (config, path) = temp_config();
        let driver = NativeSqlite::open(&config).unwrap();
        driver.query("CREATE TABLE t(x INTEGER)", &[], 0).unwrap();
        for value in 0..5 {
            driver
                .query("INSERT INTO t VALUES (?)", &[json!(value)], 0)
                .unwrap();
        }
        let result = driver.query("SELECT x FROM t", &[], 2).unwrap();
        assert_eq!(result.rows.len(), 2);
        assert!(result.truncated);
        drop(driver);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn encodes_blobs_as_base64() {
        let (config, path) = temp_config();
        let driver = NativeSqlite::open(&config).unwrap();
        let result = driver
            .query("SELECT CAST(x'0102' AS BLOB)", &[], 1)
            .unwrap();
        assert_eq!(result.rows[0][0], json!("AQI="));
        drop(driver);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn reports_sql_errors_instead_of_panicking() {
        let (config, path) = temp_config();
        let driver = NativeSqlite::open(&config).unwrap();
        let error = driver.query("SELECT * FROM missing", &[], 0).unwrap_err();
        assert!(error.to_string().contains("missing"));
        drop(driver);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn lists_tables_and_columns() {
        let (config, path) = temp_config();
        let driver = NativeSqlite::open(&config).unwrap();
        driver
            .query("CREATE TABLE alpha(id INTEGER PRIMARY KEY, name TEXT NOT NULL, score REAL DEFAULT 0)", &[], 0)
            .unwrap();
        driver
            .query("CREATE VIEW beta AS SELECT id FROM alpha", &[], 0)
            .unwrap();

        let tables = driver.tables().unwrap();
        assert_eq!(
            tables,
            vec![
                TableEntry {
                    name: "alpha".into(),
                    kind: "table".into()
                },
                TableEntry {
                    name: "beta".into(),
                    kind: "view".into()
                },
            ]
        );

        let columns = driver.columns("alpha").unwrap();
        assert_eq!(columns.len(), 3);
        assert_eq!(columns[0].name, "id");
        assert!(columns[0].primary_key);
        assert_eq!(columns[1].name, "name");
        assert!(!columns[1].nullable, "NOT NULL 列不可空");
        assert_eq!(columns[2].default_value.as_deref(), Some("0"));
        drop(driver);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn reports_indexes_and_foreign_keys() {
        let (config, path) = temp_config();
        let driver = NativeSqlite::open(&config).unwrap();
        driver.query("PRAGMA foreign_keys = ON", &[], 0).unwrap();
        driver
            .query(
                "CREATE TABLE users(id INTEGER PRIMARY KEY, name TEXT)",
                &[],
                0,
            )
            .unwrap();
        driver
            .query(
                "CREATE TABLE orders(
                    id INTEGER PRIMARY KEY,
                    user_id INTEGER NOT NULL REFERENCES users(id),
                    amount REAL
                 )",
                &[],
                0,
            )
            .unwrap();
        driver
            .query(
                "CREATE UNIQUE INDEX idx_orders_user ON orders(user_id)",
                &[],
                0,
            )
            .unwrap();

        let structure = driver.structure("orders").unwrap();
        assert_eq!(structure.columns.len(), 3);
        assert_eq!(structure.indexes.len(), 1, "应只保留显式索引");
        assert_eq!(structure.indexes[0].name, "idx_orders_user");
        assert!(structure.indexes[0].unique);
        assert_eq!(structure.indexes[0].columns, vec!["user_id".to_string()]);

        assert_eq!(structure.foreign_keys.len(), 1);
        assert_eq!(
            structure.foreign_keys[0].columns,
            vec!["user_id".to_string()]
        );
        assert_eq!(structure.foreign_keys[0].referenced_table, "users");
        assert_eq!(
            structure.foreign_keys[0].referenced_columns,
            vec!["id".to_string()]
        );
        drop(driver);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn requires_a_database_path() {
        let config = ConnectionConfig {
            kind: "sqlite".into(),
            ..Default::default()
        };
        assert!(NativeSqlite::open(&config).is_err());
    }
}
