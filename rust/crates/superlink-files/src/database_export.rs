//! Streaming database structure and data dump.
//!
//! The exporter streams table definitions and rows for a single database.
//! Rows never accumulate in memory and the destination file is only
//! published once the whole dump has been synced.

use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use superlink_domain::{Execution, Object, Profile, TableInfo};

use crate::atomic::AtomicTemp;
use crate::cancel::{Cancellation, check};
use crate::dialect::{normalize, object_name, quote_identifier};
use crate::error::{FileError, Result};
use crate::export::budget::QuotaWriter;
use crate::export::{Encoder, ExportOptions, Format};
use crate::limits::{MAX_DATABASE_OBJECTS, MAX_DUMP_BYTES};
use crate::value::Cell;

mod ddl;
mod options;
mod table;
pub use options::{Options, supports_database_context, supports_drop_existing};
pub use table::{TableOutput, save_table};

/// Receives result columns and rows pushed by a database driver.
pub trait RowConsumer {
    /// Declares the columns of the result set.
    fn set_columns(&mut self, columns: &[String]) -> Result<()>;
    /// Consumes one row; values follow the declared column order.
    fn consume_row_values(&mut self, row: &[Cell]) -> Result<()>;
}

/// Database access required by the exporter.
pub trait ExportSource {
    /// Data-only exports omit object creation and deletion.
    fn include_schema(&self) -> bool {
        true
    }

    /// Lists the objects of one scope.
    fn objects(
        &self,
        cancel: &dyn Cancellation,
        profile_id: &str,
        scope: &str,
    ) -> Result<Vec<Object>>;
    /// Fetch the original view definition, never a synthesized table.
    fn view_ddl(
        &self,
        cancel: &dyn Cancellation,
        profile: &str,
        scope: &str,
        lookup: &str,
    ) -> Result<String> {
        Ok(self.table_info(cancel, profile, scope, lookup)?.ddl)
    }
    /// Returns the metadata of one table, addressed by its lookup name.
    fn table_info(
        &self,
        cancel: &dyn Cancellation,
        profile_id: &str,
        scope: &str,
        lookup: &str,
    ) -> Result<TableInfo>;
    /// Streams one query into the consumer.
    fn stream_query(
        &self,
        cancel: &dyn Cancellation,
        profile_id: &str,
        execution: &Execution,
        consumer: &mut dyn RowConsumer,
    ) -> Result<()>;
}

/// Snapshot reported while a dump is running.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Progress {
    /// Human readable stage, for example the table being exported.
    pub phase: String,
    /// Table currently in progress.
    pub table: String,
    /// Number of exportable tables.
    pub total: usize,
    /// Tables whose data or structure has been completed.
    pub completed_tables: usize,
    /// Total work units; twice the table count when data is included.
    pub total_steps: usize,
    /// Completed work units.
    pub completed_steps: usize,
    /// Rows written across every table.
    pub rows: i64,
    /// Unknown until the first row is written or an empty stream finishes.
    pub table_rows: Option<i64>,
    /// Last completed data stream, retained across fast table transitions.
    pub last_table: Option<(String, i64)>,
    /// Bytes written to the destination so far.
    pub bytes: u64,
    /// Set once the destination file has been published.
    pub done: bool,
}

impl Progress {
    /// Completed fraction; 100% is reserved for a published file.
    pub fn fraction(&self) -> f64 {
        if self.done {
            return 1.0;
        }
        if self.total_steps == 0 {
            return 0.0;
        }
        (self.completed_steps as f64 / self.total_steps as f64).min(0.99)
    }
}

/// What one dump produced.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExportSummary {
    /// Number of tables and views processed.
    pub tables: usize,
    /// Rows written across every table.
    pub rows: i64,
}

/// Writes structure and data of one scope.
pub fn save(
    cancel: &dyn Cancellation,
    source: &dyn ExportSource,
    profile: &Profile,
    scope: &str,
    path: impl AsRef<Path>,
) -> Result<ExportSummary> {
    save_with_options(cancel, source, profile, scope, path, true)
}

/// Writes structure, and optionally the data, of one scope.
pub fn save_with_options(
    cancel: &dyn Cancellation,
    source: &dyn ExportSource,
    profile: &Profile,
    scope: &str,
    path: impl AsRef<Path>,
    include_data: bool,
) -> Result<ExportSummary> {
    save_with_progress(cancel, source, profile, scope, path, include_data, None)
}

/// Everything one dump needs from its caller.
struct DumpJob<'a> {
    cancel: &'a dyn Cancellation,
    source: &'a dyn ExportSource,
    profile: &'a Profile,
    scope: &'a str,
    options: Options,
}

impl DumpJob<'_> {
    fn dialect(&self) -> &str {
        self.profile.sql_dialect()
    }

    fn lookup(&self, object: &Object, name: &str) -> String {
        if object.schema.is_empty() {
            object.name.clone()
        } else {
            name.to_string()
        }
    }
}

/// Writes a dump and reports progress to the given callback.
pub fn save_with_progress(
    cancel: &dyn Cancellation,
    source: &dyn ExportSource,
    profile: &Profile,
    scope: &str,
    path: impl AsRef<Path>,
    include_data: bool,
    notify: Option<&mut dyn FnMut(&Progress)>,
) -> Result<ExportSummary> {
    save_configured(
        cancel,
        source,
        profile,
        scope,
        path,
        Options {
            include_data,
            include_database_context: supports_database_context(profile.sql_dialect()),
            drop_existing: false,
            overwrite: false,
        },
        notify,
    )
}

/// Writes a configurable SQL dump with atomic publication and bounded progress.
pub fn save_configured(
    cancel: &dyn Cancellation,
    source: &dyn ExportSource,
    profile: &Profile,
    scope: &str,
    path: impl AsRef<Path>,
    options: Options,
    notify: Option<&mut dyn FnMut(&Progress)>,
) -> Result<ExportSummary> {
    options.validate(profile.sql_dialect())?;
    let include_data = options.include_data;
    let mut silent = |_: &Progress| {};
    let notify: &mut dyn FnMut(&Progress) = match notify {
        Some(callback) => callback,
        None => &mut silent,
    };
    let path = path.as_ref();
    let mut state = Progress {
        phase: "读取表列表".to_string(),
        ..Progress::default()
    };
    state_report(&state, notify);

    if scope.trim().is_empty() || path.as_os_str().is_empty() {
        return Err(FileError::invalid("请选择数据库与输出文件"));
    }
    let job = DumpJob {
        cancel,
        source,
        profile,
        scope,
        options,
    };
    let objects = source.objects(cancel, &profile.id, scope)?;
    if objects.len() > MAX_DATABASE_OBJECTS {
        return Err(FileError::invalid("数据库对象超过 10000 个"));
    }
    let mut objects = objects;
    objects.retain(|o| matches!(o.kind.as_str(), "table" | "view"));
    // Create views after base tables, drop them first.
    objects.sort_by(|a, b| (&a.kind, &a.schema, &a.name).cmp(&(&b.kind, &b.schema, &b.name)));
    objects.dedup_by(|a, b| {
        a.name == b.name && a.schema == b.schema && a.kind == b.kind && a.scope == b.scope
    });
    state.total = objects.len();
    state.total_steps = state.total
        + if include_data {
            objects.iter().filter(|o| o.kind == "table").count()
        } else {
            0
        };

    let directory = crate::atomic::parent_directory(path)?;
    let mut temp = AtomicTemp::create(&directory, ".superlink-database-")?;
    let summary = {
        let mut output = QuotaWriter::new(temp.file_mut()?, MAX_DUMP_BYTES, "数据库导出超过 8 GiB");
        write_dump_body(
            &job,
            &mut output,
            &mut objects,
            include_data,
            &mut state,
            notify,
        )?
    };
    check(cancel)?;
    state.phase = "写入文件并校验".to_string();
    state.table.clear();
    state.table_rows = None;
    state_report(&state, notify);
    temp.commit_checked(path, options.overwrite, cancel)?;
    state.phase = "完成".to_string();
    state.done = true;
    state_report(&state, notify);
    Ok(summary)
}

fn write_dump_body(
    job: &DumpJob<'_>,
    output: &mut QuotaWriter<&mut std::fs::File>,
    objects: &mut [Object],
    include_data: bool,
    state: &mut Progress,
    notify: &mut dyn FnMut(&Progress),
) -> Result<ExportSummary> {
    let dialect = job.dialect();
    let mysql = matches!(
        normalize(dialect).as_str(),
        "mysql" | "mariadb" | "goldendb" | "oceanbase" | "diros" | "starrocks"
    );
    let mut summary = ExportSummary::default();
    for object in objects.iter_mut() {
        check(job.cancel)?;
        if object.scope.is_empty() {
            object.scope = job.scope.to_string();
        }
        if object.scope != job.scope {
            return Err(FileError::invalid("数据库对象范围不匹配"));
        }
    }
    write_preamble(job, output, objects, mysql)?;
    for object in objects {
        check(job.cancel)?;
        let view = object.kind == "view";
        let lookup = job.lookup(object, &object_name(dialect, object)?);
        state.phase = if view {
            "导出视图"
        } else {
            "读取表结构"
        }
        .into();
        state.table = object.name.clone();
        state.table_rows = None;
        state_report(state, notify);
        let schema = if object.schema.is_empty() {
            job.scope
        } else {
            &object.schema
        };
        let label = format!("{schema}.{}", object.name).replace(char::is_control, " ");
        let kind = if view { "View" } else { "Table" };
        write_dump(
            output,
            format!(
                "\n-- ----------------------------\n-- {kind}: {label}\n-- ----------------------------\n\n"
            ),
        )?;
        let info = if view {
            let ddl = if job.source.include_schema() {
                job.source
                    .view_ddl(job.cancel, &job.profile.id, job.scope, &lookup)?
            } else {
                String::new()
            };
            TableInfo {
                ddl,
                ..Default::default()
            }
        } else {
            job.source
                .table_info(job.cancel, &job.profile.id, job.scope, &lookup)?
        };
        if job.source.include_schema() {
            let ddl = info.ddl.trim();
            if ddl.is_empty() {
                return Err(FileError::invalid(format!("对象 {} 缺少定义", object.name)));
            }
            let target;
            let ddl = if !view
                && !job.options.include_database_context
                && supports_database_context(dialect)
            {
                target = ddl::retarget(ddl, &options::output_name(job, object)?)?;
                &target
            } else {
                ddl
            };
            write_dump(output, format!("{};\n\n", ddl.trim_end_matches(';')))?;
        }
        summary.tables += 1;
        state.completed_steps += 1;
        state.bytes = output.written();
        if include_data && !view {
            state_report(state, notify);
            let rows = export_table_data(job, object, &info, output, state, notify)?;
            summary.rows += rows;
            if rows == 0 {
                write_dump(output, "-- (0 rows)\n".into())?;
            }
        } else {
            if include_data {
                write_dump(
                    output,
                    "-- View data export skipped (INSERT for views is not emitted).\n".into(),
                )?;
            }
            state.completed_tables += 1;
        }
        state.bytes = output.written();
        state_report(state, notify);
    }
    if mysql {
        write_dump(output, "\nSET FOREIGN_KEY_CHECKS=1;\n".into())?;
    }
    state.bytes = output.written();
    Ok(summary)
}

fn write_preamble(
    job: &DumpJob<'_>,
    output: &mut dyn Write,
    objects: &[Object],
    mysql: bool,
) -> Result<()> {
    let time = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    let database = job.scope.replace(char::is_control, " ");
    write_dump(
        output,
        format!("-- SuperLink SQL Export\n-- Time: {time}\n-- Database: {database}\n\n"),
    )?;
    if job.options.include_database_context {
        let database = quote_identifier(job.dialect(), job.scope)?;
        write_dump(
            output,
            format!("CREATE DATABASE IF NOT EXISTS {database};\n\nUSE {database};\n\n"),
        )?;
    }
    if mysql {
        write_dump(output, "SET FOREIGN_KEY_CHECKS=0;\n\n".into())?;
    }
    if job.source.include_schema() && job.options.drop_existing && !objects.is_empty() {
        write_dump(
            output,
            "\n-- Drop existing objects before recreation\n".into(),
        )?;
        for object in objects.iter().rev() {
            check(job.cancel)?;
            let kind = if object.kind == "view" {
                "VIEW"
            } else {
                "TABLE"
            };
            let name = options::output_name(job, object)?;
            write_dump(output, format!("DROP {kind} IF EXISTS {name};\n"))?;
        }
        write_dump(output, "\n".into())?;
    }
    Ok(())
}

fn export_table_data(
    job: &DumpJob<'_>,
    object: &Object,
    info: &TableInfo,
    output: &mut dyn Write,
    state: &mut Progress,
    notify: &mut dyn FnMut(&Progress),
) -> Result<i64> {
    state.phase = "导出表数据".to_string();
    state.table = object.name.clone();
    state_report(state, notify);
    let dialect = job.dialect();
    let name = object_name(dialect, object)?;
    let mut columns = Vec::new();
    for column in &info.columns {
        if !column.writable() {
            continue;
        }
        columns.push(quote_identifier(dialect, &column.name)?);
    }
    if columns.is_empty() {
        return Err(FileError::invalid(format!(
            "表 {} 无可导出的写入列",
            object.name
        )));
    }
    let mut options = ExportOptions::new(Format::InsertSql);
    options.dialect = dialect.to_string();
    options.table = options::output_name(job, object)?;
    let mut encoder = Encoder::new(output, job.cancel, options)?;
    encoder.enable_sql_dump();
    let execution = Execution {
        revision: job.profile.revision,
        scope: job.scope.to_string(),
        text: format!("SELECT {} FROM {name}", columns.join(", ")),
        ..Execution::default()
    };
    {
        let mut consumer = ProgressConsumer {
            row_consumer: &mut encoder,
            state: &mut *state,
            notify: &mut *notify,
            last: Instant::now(),
        };
        job.source
            .stream_query(job.cancel, &job.profile.id, &execution, &mut consumer)?;
    }
    encoder.finish()?;
    encoder.close();
    state.completed_steps += 1;
    state.completed_tables += 1;
    let rows = encoder.count() as i64;
    state.table_rows = Some(rows);
    state.last_table = Some((state.table.clone(), rows));
    Ok(rows)
}

struct ProgressConsumer<'a> {
    row_consumer: &'a mut dyn RowConsumer,
    state: &'a mut Progress,
    notify: &'a mut dyn FnMut(&Progress),
    last: Instant,
}

impl RowConsumer for ProgressConsumer<'_> {
    fn set_columns(&mut self, columns: &[String]) -> Result<()> {
        self.row_consumer.set_columns(columns)
    }

    fn consume_row_values(&mut self, row: &[Cell]) -> Result<()> {
        self.row_consumer.consume_row_values(row)?;
        *self.state.table_rows.get_or_insert(0) += 1;
        self.state.rows += 1;
        if self.last.elapsed() >= Duration::from_millis(100) {
            self.last = Instant::now();
            let state = &*self.state;
            let notify = &mut *self.notify;
            notify(state);
        }
        Ok(())
    }
}

impl RowConsumer for Encoder<'_> {
    fn set_columns(&mut self, columns: &[String]) -> Result<()> {
        Encoder::set_columns(self, columns)
    }

    fn consume_row_values(&mut self, row: &[Cell]) -> Result<()> {
        Encoder::consume_row_values(self, row)
    }
}

fn state_report(state: &Progress, notify: &mut dyn FnMut(&Progress)) {
    notify(state);
}

fn write_dump(output: &mut dyn Write, text: String) -> Result<()> {
    output
        .write_all(text.as_bytes())
        .map_err(|error| FileError::io("write database export", error))
}
