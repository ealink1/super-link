//! Database dumps group consecutive rows without retaining the batch in memory.
use super::*;
use crate::dialect::normalize;

const ROWS: usize = 200;
const BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Values,
    All,
    Single,
}

pub(super) struct Batch {
    mode: Mode,
    rows: usize,
    bytes: usize,
    dialect: String,
}

fn literal(dialect: &str, cell: &Cell) -> Result<String> {
    match cell {
        Cell::Text(text) if !text.contains('\0') => {
            let text = text.replace('\'', "''");
            let escaped = if matches!(
                dialect,
                "mysql"
                    | "mariadb"
                    | "goldendb"
                    | "oceanbase"
                    | "diros"
                    | "starrocks"
                    | "sphinx"
                    | "clickhouse"
                    | "tdengine"
            ) {
                text.replace('\\', "\\\\")
            } else {
                text
            };
            Ok(format!("'{escaped}'"))
        }
        Cell::Timestamp(time) => Ok(format!("'{}'", time.format("%Y-%m-%d %H:%M:%S"))),
        _ => sql_literal(dialect, cell),
    }
}

impl Encoder<'_> {
    pub(crate) fn enable_sql_dump(&mut self) {
        let dialect = normalize(&self.options.dialect);
        let mode = match dialect.as_str() {
            "mysql" | "mariadb" | "goldendb" | "oceanbase" | "diros" | "starrocks" | "sphinx"
            | "postgres" | "kingbase" | "highgo" | "vastbase" | "opengauss" | "gaussdb"
            | "sqlserver" | "sqlite" | "duckdb" | "clickhouse" | "iris" => Mode::Values,
            "oracle" | "dameng" => Mode::All,
            _ => Mode::Single,
        };
        self.batch = Some(Batch {
            mode,
            rows: 0,
            bytes: 0,
            dialect,
        });
    }

    pub(super) fn finish_batch(&mut self) -> Result<()> {
        let batch = self.batch.as_mut().unwrap();
        if batch.rows == 0 {
            return Ok(());
        }
        batch.rows = 0;
        batch.bytes = 0;
        if batch.mode == Mode::All {
            self.write_all(b"SELECT 1 FROM DUAL;\n")
        } else {
            self.write_all(b";\n")
        }
    }

    pub(super) fn write_dump_row(&mut self, row: &[Cell]) -> Result<()> {
        let batch = self.batch.as_ref().unwrap();
        let mode = batch.mode;
        let values = row
            .iter()
            .map(|c| literal(&batch.dialect, c))
            .collect::<Result<Vec<_>>>()?;
        let tuple = format!("({})", values.join(", "));
        let sep = if mode == Mode::All { 3 } else { 2 };
        if batch.rows > 0
            && (mode == Mode::Single
                || batch.rows >= ROWS
                || batch.bytes + tuple.len() + sep >= BYTES)
        {
            self.finish_batch()?;
        }
        let batch = self.batch.as_mut().unwrap();
        let line = if mode == Mode::All {
            let prefix = if batch.rows == 0 { "INSERT ALL\n" } else { "" };
            format!(
                "{prefix}  INTO {} ({}) VALUES {tuple}\n",
                self.options.table,
                self.insert_columns.join(", ")
            )
        } else if batch.rows == 0 {
            format!(
                "INSERT INTO {} ({}) VALUES {tuple}",
                self.options.table,
                self.insert_columns.join(", ")
            )
        } else {
            format!(",\n{tuple}")
        };
        batch.rows += 1;
        batch.bytes += line.len();
        self.write_all(line.as_bytes())
    }
}
