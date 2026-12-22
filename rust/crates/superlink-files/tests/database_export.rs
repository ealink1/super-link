//! Database dump behaviour: structure, streamed data, progress and safety.

use std::cell::RefCell;
use std::fs;

use superlink_domain::{ColumnDefinition, ConnectionConfig, Execution, Object, Profile, TableInfo};
use superlink_files::database_export::{self, ExportSource, Progress, RowConsumer};
use superlink_files::{CancelFlag, Cell, FileError, NeverCancelled};

struct Fixture {
    fail: bool,
    extra_rows: Vec<Cell>,
    empty_table: bool,
    request: RefCell<Execution>,
}

impl Fixture {
    fn new(fail: bool) -> Self {
        Self {
            fail,
            extra_rows: vec![],
            empty_table: false,
            request: RefCell::new(Execution::default()),
        }
    }
}

impl ExportSource for Fixture {
    fn objects(
        &self,
        _cancel: &dyn superlink_files::Cancellation,
        _profile: &str,
        _scope: &str,
    ) -> superlink_files::Result<Vec<Object>> {
        Ok(vec![
            Object {
                name: "items".to_string(),
                kind: "table".to_string(),
                ..Object::default()
            },
            Object {
                name: "summary".to_string(),
                kind: if self.empty_table { "table" } else { "index" }.into(),
                ..Object::default()
            },
        ])
    }

    fn table_info(
        &self,
        _cancel: &dyn superlink_files::Cancellation,
        _profile: &str,
        _scope: &str,
        lookup: &str,
    ) -> superlink_files::Result<TableInfo> {
        let backtick = char::from(96);
        Ok(TableInfo {
            ddl: format!(
                "CREATE TABLE {backtick}{lookup}{backtick} ({backtick}name{backtick} TEXT)"
            ),
            columns: vec![ColumnDefinition {
                name: "name".to_string(),
                ..ColumnDefinition::default()
            }],
            ..TableInfo::default()
        })
    }

    fn stream_query(
        &self,
        _cancel: &dyn superlink_files::Cancellation,
        _profile: &str,
        execution: &Execution,
        consumer: &mut dyn RowConsumer,
    ) -> superlink_files::Result<()> {
        *self.request.borrow_mut() = execution.clone();
        consumer.set_columns(&["name".to_string()])?;
        if execution.text.ends_with("`summary`") {
            return Ok(());
        }
        consumer.consume_row_values(&[Cell::Text("O'Reilly".to_string())])?;
        for value in &self.extra_rows {
            consumer.consume_row_values(std::slice::from_ref(value))?;
        }
        if self.fail {
            return Err(FileError::invalid("transport failed"));
        }
        Ok(())
    }
}

fn profile() -> Profile {
    Profile {
        id: "p".to_string(),
        revision: 3,
        config: ConnectionConfig {
            kind: "mysql".to_string(),
            ..ConnectionConfig::default()
        },
        ..Profile::default()
    }
}

#[test]
fn database_export_writes_structure_and_streams_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dump.sql");
    let source = Fixture::new(false);
    let summary =
        database_export::save(&NeverCancelled, &source, &profile(), "demo", &path).unwrap();
    assert_eq!(summary.tables, 1);
    assert_eq!(summary.rows, 1);

    let text = fs::read_to_string(&path).unwrap();
    let backtick = char::from(96);
    for expected in [
        format!("USE {backtick}demo{backtick};"),
        "CREATE TABLE".to_string(),
        format!("INSERT INTO {backtick}demo{backtick}.{backtick}items{backtick}"),
        "FOREIGN_KEY_CHECKS=1".to_string(),
    ] {
        assert!(text.contains(&expected), "missing {expected} in dump");
    }

    let request = source.request.borrow();
    assert_eq!(request.revision, 3);
    assert_eq!(request.scope, "demo");
    assert!(!request.write);
    assert!(request.text.contains("SELECT"), "{}", request.text);
}

#[test]
fn structure_only_never_reads_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("structure.sql");
    let source = Fixture::new(true);
    let summary = database_export::save_with_options(
        &NeverCancelled,
        &source,
        &profile(),
        "demo",
        &path,
        false,
    )
    .unwrap();
    assert_eq!(summary.tables, 1);
    assert_eq!(summary.rows, 0);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("CREATE TABLE"));
    assert!(!text.contains("INSERT INTO"));
    assert!(source.request.borrow().text.is_empty());
}

#[test]
fn failed_export_preserves_an_existing_destination() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dump.sql");
    fs::write(&path, "original").unwrap();
    for fail in [true, false] {
        let result = database_export::save(
            &NeverCancelled,
            &Fixture::new(fail),
            &profile(),
            "demo",
            &path,
        );
        assert!(result.is_err(), "existing destination was replaced");
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), "original");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn progress_reports_stages_rows_and_published_completion() {
    for include_data in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dump.sql");
        let source = Fixture::new(false);
        let mut updates: Vec<Progress> = Vec::new();
        database_export::save_with_progress(
            &NeverCancelled,
            &source,
            &profile(),
            "demo",
            &path,
            include_data,
            Some(&mut |progress: &Progress| updates.push(progress.clone())),
        )
        .unwrap();
        let mut previous = 0.0f64;
        let mut saw_table = false;
        for progress in &updates {
            assert!(progress.fraction() >= previous, "progress regressed");
            previous = progress.fraction();
            saw_table |= progress.table == "items";
            assert!(progress.done || progress.fraction() < 1.0);
        }
        let last = updates.last().unwrap();
        assert!(saw_table, "progress never named the table");
        assert!(last.done);
        assert_eq!(last.completed_tables, 1);
        assert_eq!(last.total, 1);
        assert!(last.bytes > 0);
        assert_eq!(last.fraction(), 1.0);
        assert_eq!(last.rows, if include_data { 1 } else { 0 });
    }
}

#[test]
fn cancelled_export_stops_before_publishing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cancelled.sql");
    let flag = CancelFlag::new();
    flag.cancel();
    let error =
        database_export::save(&flag, &Fixture::new(false), &profile(), "demo", &path).unwrap_err();
    assert!(matches!(error, FileError::Cancelled));
    assert!(!path.exists());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn configurable_context_and_drop_change_sql_without_changing_source_scope() {
    use database_export::Options;
    for context in [false, true] {
        for drop_existing in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("options.sql");
            let source = Fixture::new(false);
            database_export::save_configured(
                &NeverCancelled,
                &source,
                &profile(),
                "de`mo",
                &path,
                Options {
                    include_data: true,
                    include_database_context: context,
                    drop_existing,
                    overwrite: false,
                },
                None,
            )
            .unwrap();
            let sql = fs::read_to_string(path).unwrap();
            assert_eq!(
                sql.contains("CREATE DATABASE IF NOT EXISTS `de``mo`;"),
                context
            );
            assert_eq!(sql.contains("USE `de``mo`;"), context);
            assert_eq!(sql.contains("DROP TABLE IF EXISTS"), drop_existing);
            let insert = if context {
                "INSERT INTO `de``mo`.`items`"
            } else {
                "INSERT INTO `items`"
            };
            assert!(sql.contains(insert), "{sql}");
            assert!(
                source
                    .request
                    .borrow()
                    .text
                    .contains("FROM `de``mo`.`items`")
            );
            if drop_existing {
                assert!(sql.find("DROP TABLE").unwrap() < sql.find("CREATE TABLE").unwrap());
            }
        }
    }
}

#[test]
fn unsupported_context_is_rejected_before_writing_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.sql");
    let mut profile = profile();
    profile.config.kind = "postgres".into();
    let error = database_export::save_configured(
        &NeverCancelled,
        &Fixture::new(false),
        &profile,
        "demo",
        &path,
        database_export::Options {
            include_database_context: true,
            ..Default::default()
        },
        None,
    )
    .unwrap_err();
    assert!(error.to_string().contains("上下文"));
    assert!(!path.exists());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn confirmed_replacement_publishes_only_a_complete_dump() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("replace.sql");
    let options = database_export::Options {
        include_data: true,
        overwrite: true,
        ..Default::default()
    };
    fs::write(&path, "original").unwrap();
    let mut published = false;
    database_export::save_configured(
        &NeverCancelled,
        &Fixture::new(false),
        &profile(),
        "demo",
        &path,
        options,
        Some(&mut |p| {
            let current = fs::read_to_string(&path).unwrap();
            if p.done {
                assert!(current.contains("INSERT INTO"));
                published = true;
            } else {
                assert_eq!(current, "original");
            }
        }),
    )
    .unwrap();
    assert!(published);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);

    fs::write(&path, "original").unwrap();
    assert!(
        database_export::save_configured(
            &NeverCancelled,
            &Fixture::new(true),
            &profile(),
            "demo",
            &path,
            options,
            None
        )
        .is_err()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "original");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);

    for phase in ["导出表数据", "写入文件并校验"] {
        let cancel = CancelFlag::new();
        assert!(
            database_export::save_configured(
                &cancel,
                &Fixture::new(false),
                &profile(),
                "demo",
                &path,
                options,
                Some(&mut |p| {
                    if p.phase == phase {
                        cancel.cancel();
                    }
                })
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "original");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}

#[test]
fn mysql_dump_groups_drops_and_keeps_data_with_each_table() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("demo.sql");
    let mut source = Fixture::new(false);
    source.empty_table = true;
    source.extra_rows = vec![
        Cell::Text("中文".into()),
        Cell::Null,
        Cell::Text("a\\b".into()),
    ];
    database_export::save_configured(
        &NeverCancelled,
        &source,
        &profile(),
        "demo",
        &path,
        database_export::Options {
            include_data: true,
            include_database_context: true,
            drop_existing: true,
            overwrite: false,
        },
        None,
    )
    .unwrap();
    let sql = fs::read_to_string(path).unwrap();
    let mut lines = sql.lines();
    assert_eq!(lines.next(), Some("-- SuperLink SQL Export"));
    chrono::NaiveDateTime::parse_from_str(lines.next().unwrap(), "-- Time: %Y-%m-%d %H:%M:%S")
        .unwrap();
    assert_eq!(lines.next(), Some("-- Database: demo"));
    assert!(sql.contains("CREATE DATABASE IF NOT EXISTS `demo`;\n\nUSE `demo`;"));
    assert!(sql.ends_with(
        r#"SET FOREIGN_KEY_CHECKS=0;


-- Drop existing objects before recreation
DROP TABLE IF EXISTS `demo`.`summary`;
DROP TABLE IF EXISTS `demo`.`items`;


-- ----------------------------
-- Table: demo.items
-- ----------------------------

CREATE TABLE `items` (`name` TEXT);

INSERT INTO `demo`.`items` (`name`) VALUES ('O''Reilly'),
('中文'),
(NULL),
('a\\b');

-- ----------------------------
-- Table: demo.summary
-- ----------------------------

CREATE TABLE `summary` (`name` TEXT);

-- (0 rows)

SET FOREIGN_KEY_CHECKS=1;
"#
    ));
}

#[test]
fn mysql_insert_batches_split_at_row_and_byte_limits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("demo.sql");
    let mut source = Fixture::new(false);
    source.extra_rows = vec![Cell::Null; 199];
    source
        .extra_rows
        .extend(vec![Cell::Text("x".repeat(150_000)); 2]);
    database_export::save(&NeverCancelled, &source, &profile(), "demo", &path).unwrap();
    let sql = fs::read_to_string(path).unwrap();
    assert_eq!(sql.matches("INSERT INTO").count(), 3);
    assert_eq!(sql.matches("),\n(").count(), 199);
    assert_eq!(sql.matches(");\nINSERT INTO").count(), 2);
}

#[test]
fn progress_distinguishes_pending_from_empty_and_keeps_the_previous_count() {
    let dir = tempfile::tempdir().unwrap();
    let mut source = Fixture::new(false);
    source.empty_table = true;
    source.extra_rows = vec![Cell::Null; 4];
    for include_data in [true, false] {
        let mut updates = Vec::new();
        database_export::save_with_progress(
            &NeverCancelled,
            &source,
            &profile(),
            "demo",
            dir.path().join(format!("{include_data}.sql")),
            include_data,
            Some(&mut |p| updates.push(p.clone())),
        )
        .unwrap();
        if !include_data {
            assert!(
                updates
                    .iter()
                    .all(|p| p.table_rows.is_none() && p.last_table.is_none())
            );
            continue;
        }
        let first = updates.iter().find(|p| p.table == "items").unwrap();
        assert_eq!(first.table_rows, None);
        let second = updates
            .iter()
            .filter(|p| p.table == "summary")
            .collect::<Vec<_>>();
        assert_eq!(second[0].table_rows, None);
        assert_eq!(second[0].last_table, Some(("items".into(), 5)));
        assert_eq!(second.last().unwrap().table_rows, Some(0));
        assert!(second.iter().all(|p| p.rows == 5));
        assert!(
            updates
                .iter()
                .all(|p| p.table_rows != Some(0) || p.completed_tables == 2)
        );
    }
}
