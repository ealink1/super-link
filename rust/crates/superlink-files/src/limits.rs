//! Hard budgets shared by every reader and writer.
//!
//! Separate import and streaming export limits keep both paths bounded.

/// Largest file accepted by the import path.
pub const MAX_IMPORT_BYTES: u64 = 64 << 20;
/// Largest number of data rows accepted by the import path.
pub const MAX_IMPORT_ROWS: usize = 100_000;
/// Largest number of cells accepted by the import path.
pub const MAX_IMPORT_CELLS: usize = 2_000_000;
/// Largest number of columns accepted by the import path.
pub const MAX_IMPORT_COLUMNS: usize = 1024;
/// Longest accepted column name.
pub const MAX_IMPORT_COLUMN_NAME: usize = 512;
/// Largest single imported field.
pub const MAX_FIELD_BYTES: usize = 1 << 20;

/// Largest export produced by the encoder.
pub const MAX_EXPORT_BYTES: u64 = 8 << 30;
/// CSV is streamed without retaining previous rows. The byte limit still applies.
pub const MAX_CSV_ROWS: u64 = 10_000_000;
/// Default row ceiling for the other formats.
pub const MAX_EXPORT_ROWS: u64 = 5_000_000;
/// Largest number of export columns.
pub const MAX_EXPORT_COLUMNS: usize = 16_384;

/// Largest SQL document loaded into the editor.
pub const MAX_SQL_BYTES: usize = 1 << 20;
/// Largest database dump produced by the exporter.
pub const MAX_DUMP_BYTES: u64 = 8 << 30;
/// Largest number of database objects inspected by the exporter.
pub const MAX_DATABASE_OBJECTS: usize = 10_000;

/// Excel's own worksheet row limit.
pub const MAX_XLSX_ROWS: u64 = 1_048_576;
/// Excel's own cell text limit, counted in characters.
pub const MAX_XLSX_CELL_CHARS: usize = 32_767;
