//! Reuse native MySQL/SQLite when available; transports keep using verified agents.
use super::*;
use crate::query::{NativeFlags, NativeKind, native_target};
use serde_json::json;
use superlink_drivers::{DriverError, DriverSession, NativeMysql, NativeSqlite};

pub(super) enum Connection {
    Sqlite(NativeSqlite),
    Mysql(NativeMysql),
    Agent(DriverSession),
}

impl Connection {
    pub(super) fn open(
        queries: &QueryService,
        profile: &Profile,
        credentials: &Credentials,
        scope: &str,
        cancel: &QueryCancel,
    ) -> superlink_files::Result<Self> {
        let mut profile = profile.clone();
        crate::scope::apply(&mut profile.config, scope).map_err(FileError::invalid)?;
        let config = credentials.apply(&profile.config);
        let target = if config.use_ssh
            || config.use_proxy
            || config.use_http_tunnel
            || !config.dsn.is_empty()
            || !config.uri.is_empty()
        {
            None
        } else {
            native_target(profile.sql_dialect(), NativeFlags::from_env())
        };
        Ok(match target {
            Some(NativeKind::Sqlite) => {
                let driver = NativeSqlite::open(&config).map_err(driver_error)?;
                driver.set_cancellation(cancel);
                Self::Sqlite(driver)
            }
            Some(NativeKind::Mysql) => {
                let driver = NativeMysql::open(&config).map_err(driver_error)?;
                driver.set_cancellation(cancel, &config);
                Self::Mysql(driver)
            }
            _ => Self::Agent(
                queries
                    .open_agent_operation(&profile, credentials, cancel)
                    .map_err(|e| FileError::invalid(e.to_string()))?,
            ),
        })
    }

    pub(super) fn catalog(
        &mut self,
        method: &str,
        scope: &str,
        table: &str,
    ) -> Result<Value, DriverError> {
        if let Self::Agent(driver) = self {
            return driver.catalog(method, scope, table);
        }
        match method {
            "getTables" | "getTableObjects" => {
                let tables = match self {
                    Self::Sqlite(driver) => driver.tables()?,
                    Self::Mysql(driver) => driver.tables(scope)?,
                    _ => unreachable!(),
                };
                if method == "getTableObjects" {
                    return Ok(json!(
                        tables
                            .into_iter()
                            .map(|t| json!({"name":t.name,"kind":t.kind}))
                            .collect::<Vec<_>>()
                    ));
                }
                Ok(json!(
                    tables
                        .into_iter()
                        .filter(|t| t.kind == "table")
                        .map(|t| t.name)
                        .collect::<Vec<_>>()
                ))
            }
            "getColumns" => {
                let columns = match self {
                    Self::Sqlite(driver) => driver.columns(table)?,
                    Self::Mysql(driver) => driver.columns(scope, table)?,
                    _ => unreachable!(),
                };
                Ok(json!(
                    columns
                        .into_iter()
                        .map(|c| json!({"name": c.name, "type": c.data_type, "extra": c.extra}))
                        .collect::<Vec<_>>()
                ))
            }
            "getCreateStatement" => {
                let (result, column) = match self {
                    Self::Sqlite(driver) => (
                        driver.query(
                            "SELECT sql FROM sqlite_master WHERE type IN ('table','view') AND name=?1",
                            &[json!(table)],
                            1,
                        )?,
                        0,
                    ),
                    Self::Mysql(driver) => {
                        let name = superlink_files::dialect::object_name(
                            "mysql",
                            &Object {
                                name: table.into(),
                                scope: scope.into(),
                                ..Default::default()
                            },
                        )
                        .map_err(|e| DriverError::Native(e.to_string()))?;
                        (
                            driver.query(&format!("SHOW CREATE TABLE {name}"), &[], 1)?,
                            1,
                        )
                    }
                    _ => unreachable!(),
                };
                result
                    .rows
                    .first()
                    .and_then(|row| row.get(column))
                    .filter(|v| v.is_string())
                    .cloned()
                    .ok_or_else(|| DriverError::Native("未找到表结构".into()))
            }
            _ => Err(DriverError::Native("不支持的导出元数据请求".into())),
        }
    }

    pub(super) fn stream_query(
        &mut self,
        sql: &str,
        consume: impl FnMut(&[String], &[Vec<Value>]) -> Result<(), String>,
    ) -> Result<u64, DriverError> {
        match self {
            Self::Sqlite(driver) => driver.stream_query(sql, &[], consume),
            Self::Mysql(driver) => driver.stream_query(sql, &[], consume),
            Self::Agent(driver) => driver.stream_query(sql, consume),
        }
    }
}
