//! One scoped, cancellable driver session for a streaming SQL database dump.
use std::{cell::RefCell, collections::HashSet, path::Path};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use superlink_domain::{ColumnDefinition, Execution, Family, Object, Profile, TableInfo};
use superlink_files::{
    Cancellation, Cell, FileError,
    database_export::{self, ExportSource, RowConsumer},
};

use crate::{Credentials, QueryCancel, QueryService};
pub use superlink_files::database_export::{
    ExportSummary, Options, Progress, supports_database_context, supports_drop_existing,
};

mod connection;
mod table;
#[cfg(test)]
mod table_tests;
pub use table::{Format, TableRequest};
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Structure,
    StructureAndData,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Structure => "仅结构",
            Self::StructureAndData => "数据和结构",
        }
    }
}

pub struct Request<'a> {
    pub profile: &'a Profile,
    pub scope: &'a str,
    pub path: &'a Path,
    pub mode: Mode,
}

struct Cancel<'a>(&'a QueryCancel);
impl Cancellation for Cancel<'_> {
    fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }
}

impl QueryService {
    pub fn export_database(
        &self,
        credentials: &Credentials,
        request: Request<'_>,
        cancel: &QueryCancel,
        notify: Option<&mut dyn FnMut(&Progress)>,
    ) -> Result<ExportSummary, String> {
        let options = Options {
            include_database_context: supports_database_context(request.profile.sql_dialect()),
            ..Default::default()
        };
        self.export_database_configured(credentials, request, options, cancel, notify)
    }

    pub fn export_database_configured(
        &self,
        credentials: &Credentials,
        request: Request<'_>,
        mut options: Options,
        cancel: &QueryCancel,
        notify: Option<&mut dyn FnMut(&Progress)>,
    ) -> Result<ExportSummary, String> {
        options.include_data = request.mode == Mode::StructureAndData;
        let profile = request.profile;
        if !supported(profile) {
            return Err("此数据源不支持 SQL 数据库导出".into());
        }
        if request.scope.trim().is_empty() {
            return Err("请选择要导出的数据库".into());
        }
        if request
            .path
            .extension()
            .and_then(|v| v.to_str())
            .is_none_or(|v| !v.eq_ignore_ascii_case("sql"))
        {
            return Err("请选择 .sql 输出文件".into());
        }
        options
            .validate(profile.sql_dialect())
            .map_err(|e| e.to_string())?;
        let result = (|| {
            superlink_files::cancel::check(&Cancel(cancel))?;
            let _operation = crate::execution::Operation::new(cancel, 0);
            let session =
                connection::Connection::open(self, profile, credentials, request.scope, cancel)?;
            let source = Source {
                session: RefCell::new(session),
                profile,
                scope: request.scope,
                binary: RefCell::new(HashSet::new()),
                only_table: None,
            };
            database_export::save_configured(
                &Cancel(cancel),
                &source,
                profile,
                request.scope,
                request.path,
                options,
                notify,
            )
        })();
        result.map_err(|error| {
            if cancel.is_cancelled() {
                "数据库导出已取消".into()
            } else if matches!(error, FileError::AlreadyExists) {
                "目标文件已存在，请使用新的文件名".into()
            } else {
                error.to_string()
            }
        })
    }
}

pub fn supported(profile: &Profile) -> bool {
    superlink_domain::resolve(&profile.config.kind).is_ok_and(|d| d.family == Family::Sql)
}

struct Source<'a> {
    session: RefCell<connection::Connection>,
    profile: &'a Profile,
    scope: &'a str,
    binary: RefCell<HashSet<String>>,
    only_table: Option<&'a str>,
}

fn driver_error(error: superlink_drivers::DriverError) -> FileError {
    FileError::invalid(error.to_string())
}

impl Source<'_> {
    fn objects_metadata(&self, cancel: &dyn Cancellation) -> superlink_files::Result<Value> {
        match self.catalog(cancel, "getTableObjects", "") {
            // Older agents expose only names. Exact table/view DDL lets these
            // dialects fall back without treating views as writable tables.
            Err(FileError::Invalid(message)) if message.contains("未知目录方法") => {
                if !matches!(
                    self.profile.sql_dialect(),
                    "mysql" | "mariadb" | "goldendb" | "sqlite" | "clickhouse"
                ) {
                    return Err(FileError::invalid(
                        "当前驱动未提供导出所需的对象类型，请升级驱动",
                    ));
                }
                self.catalog(cancel, "getTables", "")
            }
            result => result,
        }
    }

    fn catalog(
        &self,
        cancel: &dyn Cancellation,
        method: &str,
        table: &str,
    ) -> superlink_files::Result<Value> {
        superlink_files::cancel::check(cancel)?;
        self.session
            .borrow_mut()
            .catalog(method, self.scope, table)
            .map_err(driver_error)
    }
}

impl ExportSource for Source<'_> {
    fn objects(
        &self,
        cancel: &dyn Cancellation,
        _: &str,
        scope: &str,
    ) -> superlink_files::Result<Vec<Object>> {
        if let Some(table) = self.only_table {
            let ddl = self.catalog(cancel, "getCreateStatement", table)?;
            let ddl = ddl
                .as_str()
                .ok_or_else(|| FileError::invalid("建表结构响应无效"))?;
            if ddl.trim().is_empty() || is_view(ddl) {
                return Err(FileError::invalid("请选择数据表进行导出"));
            }
            return Ok(vec![object(self.profile.sql_dialect(), scope, table)?]);
        }
        let names = self.objects_metadata(cancel)?;
        let names = names
            .as_array()
            .ok_or_else(|| FileError::invalid("表目录响应无效"))?;
        if names.len() >= superlink_files::limits::MAX_DATABASE_OBJECTS {
            return Err(FileError::invalid(
                "数据库目录已达到 10000 项上限，无法确认完整性，请缩小范围",
            ));
        }
        let mut objects = Vec::with_capacity(names.len());
        for entry in names {
            let name = entry
                .get("name")
                .or(Some(entry))
                .and_then(Value::as_str)
                .ok_or_else(|| FileError::invalid("表名响应无效"))?;
            if let Some(kind) = entry.get("kind").and_then(Value::as_str) {
                if matches!(kind, "" | "object") {
                    return Err(FileError::invalid("当前驱动未提供导出所需的表类型"));
                }
                if !kind.eq_ignore_ascii_case("table") {
                    continue;
                }
            } else {
                let ddl = self.catalog(cancel, "getCreateStatement", name)?;
                let ddl = ddl
                    .as_str()
                    .ok_or_else(|| FileError::invalid("建表结构响应无效"))?;
                if is_view(ddl) {
                    continue;
                }
            }
            objects.push(object(self.profile.sql_dialect(), scope, name)?);
        }
        Ok(objects)
    }

    fn table_info(
        &self,
        cancel: &dyn Cancellation,
        _: &str,
        _: &str,
        lookup: &str,
    ) -> superlink_files::Result<TableInfo> {
        let ddl = self.catalog(cancel, "getCreateStatement", lookup)?;
        let ddl = ddl
            .as_str()
            .ok_or_else(|| FileError::invalid("建表结构响应无效"))?
            .to_owned();
        let columns = self.catalog(cancel, "getColumns", lookup)?;
        let columns = columns
            .as_array()
            .ok_or_else(|| FileError::invalid("列目录响应无效"))?;
        if columns.len() > 4096 {
            return Err(FileError::invalid("导出表列数超过 4096"));
        }
        *self.binary.borrow_mut() = columns
            .iter()
            .filter(|c| binary_type(&text(c, "type")))
            .map(|c| text(c, "name"))
            .collect();
        Ok(TableInfo {
            ddl,
            columns: columns
                .iter()
                .map(|column| ColumnDefinition {
                    name: text(column, "name"),
                    data_type: text(column, "type"),
                    extra: text(column, "extra"),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        })
    }

    fn stream_query(
        &self,
        cancel: &dyn Cancellation,
        _: &str,
        execution: &Execution,
        consumer: &mut dyn RowConsumer,
    ) -> superlink_files::Result<()> {
        superlink_files::cancel::check(cancel)?;
        let mut columns_set = false;
        let binary = self.binary.borrow();
        self.session
            .borrow_mut()
            .stream_query(&execution.text, |columns, rows| {
                if !columns_set {
                    consumer.set_columns(columns).map_err(|e| e.to_string())?;
                    columns_set = true;
                }
                for row in rows {
                    superlink_files::cancel::check(cancel).map_err(|e| e.to_string())?;
                    if row.len() != columns.len() {
                        return Err("导出行与列数不匹配".into());
                    }
                    let cells = row
                        .iter()
                        .zip(columns)
                        .map(|(value, name)| {
                            if binary.contains(name)
                                && let Some(encoded) = value.as_str()
                            {
                                STANDARD
                                    .decode(encoded)
                                    .map(Cell::Bytes)
                                    .map_err(|_| "二进制列编码无效".to_owned())
                            } else {
                                Ok(Cell::from(value.clone()))
                            }
                        })
                        .collect::<Result<Vec<_>, String>>()?;
                    consumer
                        .consume_row_values(&cells)
                        .map_err(|e| e.to_string())?;
                }
                Ok(())
            })
            .map_err(driver_error)?;
        Ok(())
    }
}

fn is_view(ddl: &str) -> bool {
    superlink_sql::tokenize(ddl)
        .iter()
        .filter(|t| t.kind == superlink_sql::TokenKind::Keyword)
        .find(|t| t.text.eq_ignore_ascii_case("TABLE") || t.text.eq_ignore_ascii_case("VIEW"))
        .is_some_and(|t| t.text.eq_ignore_ascii_case("VIEW"))
}

fn binary_type(data_type: &str) -> bool {
    let base = data_type
        .split(['(', ' '])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        base.as_str(),
        "blob"
            | "tinyblob"
            | "mediumblob"
            | "longblob"
            | "binary"
            | "varbinary"
            | "bytea"
            | "raw"
            | "image"
    )
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn object(dialect: &str, scope: &str, lookup: &str) -> superlink_files::Result<Object> {
    let mut object = Object {
        name: lookup.into(),
        scope: scope.into(),
        kind: "table".into(),
        ..Default::default()
    };
    if !matches!(
        dialect,
        "mysql"
            | "mariadb"
            | "goldendb"
            | "sqlite"
            | "duckdb"
            | "clickhouse"
            | "oceanbase"
            | "diros"
            | "starrocks"
            | "sphinx"
    ) {
        let parts = superlink_sql::identifier::parse_catalog_path(lookup)
            .map_err(|e| FileError::invalid(e.to_string()))?;
        if parts.len() == 2 {
            object.schema = parts[0].clone();
            object.name = parts[1].clone();
        }
    }
    Ok(object)
}
