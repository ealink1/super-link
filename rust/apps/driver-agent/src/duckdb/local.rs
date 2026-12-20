//! Local-only dispatch. The custom multi-driver binary keeps its own routing.
pub use crate::query_kind::is_query;
use serde_json::Value;
use superlink_domain::{ConnectionConfig, ResultSet};
use superlink_drivers::{QueryCancel, TableEntry, TableStructure};

pub enum Sql {
    DuckDb(crate::duckdb::DuckDb),
}

impl Sql {
    pub fn open(config: &ConnectionConfig, cancel: &QueryCancel) -> Result<Self, String> {
        if config.kind != "duckdb" || config.use_ssh || config.use_proxy || config.use_http_tunnel {
            return Err("DuckDB 专用驱动仅支持本地连接".into());
        }
        let db = crate::duckdb::DuckDb::open(config)?;
        db.set_cancellation(cancel);
        Ok(Self::DuckDb(db))
    }

    pub fn transactional(&self) -> bool {
        true
    }

    pub fn query(&mut self, sql: &str, args: &[Value], limit: u32) -> Result<ResultSet, String> {
        let Self::DuckDb(db) = self;
        db.query(sql, args, limit)
    }

    pub fn databases(&mut self) -> Result<Vec<String>, String> {
        Ok(crate::rows::list(self.query(
            "SELECT database_name FROM duckdb_databases()",
            &[],
            10000,
        )?))
    }

    pub fn tables(&mut self, database: &str) -> Result<Vec<TableEntry>, String> {
        Ok(self
            .generic_tables(database)?
            .into_iter()
            .map(|name| TableEntry {
                name,
                kind: "object".into(),
            })
            .collect())
    }

    pub fn structure(&mut self, database: &str, table: &str) -> Result<TableStructure, String> {
        self.generic_structure(database, table)
    }

    pub fn triggers(&mut self, _database: &str, _table: &str) -> Result<Value, String> {
        Ok(serde_json::json!([]))
    }
}
