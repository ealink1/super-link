use super::*;
use crate::export::save_atomic;

/// Selected format and explicit replacement policy for one output file.
pub struct TableOutput {
    pub format: Format,
    pub overwrite: bool,
}

/// Streams one table to a result format, without loading a result set into memory.
pub fn save_table(
    cancel: &dyn Cancellation,
    source: &dyn ExportSource,
    profile: &Profile,
    object: &Object,
    path: &Path,
    output: TableOutput,
    notify: Option<&mut dyn FnMut(&Progress)>,
) -> Result<ExportSummary> {
    let format = output.format;
    let mut silent = |_: &Progress| {};
    let notify = notify.unwrap_or(&mut silent);
    let name = object_name(profile.sql_dialect(), object)?;
    let lookup = if object.schema.is_empty() {
        object.name.as_str()
    } else {
        &name
    };
    let info = source.table_info(cancel, &profile.id, &object.scope, lookup)?;
    let columns = info
        .columns
        .iter()
        .filter(|c| format != Format::InsertSql || c.writable())
        .map(|c| quote_identifier(profile.sql_dialect(), &c.name))
        .collect::<Result<Vec<_>>>()?;
    if columns.is_empty() {
        return Err(FileError::invalid("表中没有可导出的列"));
    }
    let request = Execution {
        revision: profile.revision,
        scope: object.scope.clone(),
        text: format!("SELECT {} FROM {name}", columns.join(", ")),
        ..Default::default()
    };
    let mut options = ExportOptions::new(format);
    options.dialect = profile.sql_dialect().into();
    options.table = name;
    let mut state = Progress {
        phase: "导出表数据".into(),
        table: object.name.clone(),
        total: 1,
        total_steps: 1,
        ..Default::default()
    };
    notify(&state);
    let rows = save_atomic(cancel, path, output.overwrite, options, |encoder| {
        let mut consumer = ProgressConsumer {
            row_consumer: encoder,
            state: &mut state,
            notify,
            last: Instant::now(),
        };
        source.stream_query(cancel, &profile.id, &request, &mut consumer)
    })?;
    state.bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    state.rows = rows as i64;
    state.table_rows = Some(state.rows);
    state.done = true;
    state.completed_steps = 1;
    state.completed_tables = 1;
    state.phase = "完成".into();
    notify(&state);
    Ok(ExportSummary {
        tables: 1,
        rows: rows as i64,
    })
}
