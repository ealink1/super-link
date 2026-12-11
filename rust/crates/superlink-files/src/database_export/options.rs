use super::*;

/// SQL dump contents. These flags only affect the generated file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub include_data: bool,
    pub include_database_context: bool,
    pub drop_existing: bool,
    /// Set only after the caller has confirmed replacement of this output path.
    pub overwrite: bool,
}

/// Dialects with a SQL-only create-and-select database preamble.
pub fn supports_database_context(dialect: &str) -> bool {
    matches!(
        normalize(dialect).as_str(),
        "mysql" | "mariadb" | "goldendb" | "oceanbase" | "diros" | "starrocks" | "clickhouse"
    )
}

/// Dialects that support a conditional DROP TABLE statement.
pub fn supports_drop_existing(dialect: &str) -> bool {
    supports_database_context(dialect)
        || matches!(
            normalize(dialect).as_str(),
            "postgres"
                | "sqlite"
                | "duckdb"
                | "sqlserver"
                | "kingbase"
                | "highgo"
                | "vastbase"
                | "opengauss"
                | "gaussdb"
        )
}

impl Options {
    pub fn validate(self, dialect: &str) -> Result<()> {
        if self.include_database_context && !supports_database_context(dialect) {
            return Err(FileError::invalid(
                "此数据库不支持在单个 SQL 文件中创建并切换数据库，请关闭数据库上下文",
            ));
        }
        if self.drop_existing && !supports_drop_existing(dialect) {
            return Err(FileError::invalid(
                "此数据库尚不支持导出 DROP TABLE IF EXISTS",
            ));
        }
        Ok(())
    }
}

pub(super) fn output_name(job: &DumpJob<'_>, object: &Object) -> Result<String> {
    let mut target = object.clone();
    if !job.options.include_database_context {
        target.scope.clear();
    }
    object_name(job.dialect(), &target)
}
