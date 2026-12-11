use super::*;
use serde_json::json;
use superlink_drivers::NativeSqlite;

fn fixture() -> (tempfile::TempDir, Profile, QueryService) {
    let dir = tempfile::tempdir().unwrap();
    let profile = Profile {
        config: superlink_domain::ConnectionConfig {
            kind: "sqlite".into(),
            database: dir.path().join("source.db").display().to_string(),
            ..Default::default()
        },
        ..Default::default()
    };
    let db = NativeSqlite::open(&profile.config).unwrap();
    for sql in [
        "CREATE TABLE records(id INTEGER PRIMARY KEY, text TEXT, payload BLOB, twice INTEGER GENERATED ALWAYS AS (id * 2) VIRTUAL)",
        "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<2049) INSERT INTO records(id,text,payload) SELECT x, 'O''Reilly 中文', X'00FF' FROM n",
        "CREATE TABLE other_table(id INTEGER)",
        "CREATE VIEW report AS SELECT * FROM records",
    ] {
        db.query(sql, &[], 1).unwrap();
    }
    let queries = QueryService::new(dir.path().join("no-agents"));
    (dir, profile, queries)
}

#[test]
fn single_table_six_formats_stream_all_rows_and_preserve_generated_display_columns() {
    use superlink_files::{
        NeverCancelled,
        import::{ReadOptions, read_file},
    };
    let (dir, profile, queries) = fixture();
    for format in Format::ALL {
        let path = dir.path().join(format!("table{}", format.extension()));
        let mut progress = Vec::new();
        let summary = queries
            .export_table_configured(
                &Credentials::default(),
                TableRequest {
                    profile: &profile,
                    scope: "main",
                    table: "records",
                    path: &path,
                    mode: Mode::StructureAndData,
                    format,
                    options: Options::default(),
                },
                &QueryCancel::new(),
                Some(&mut |p| progress.push(p.clone())),
            )
            .unwrap();
        assert_eq!(summary.tables, 1);
        assert_eq!(summary.rows, 2049);
        assert!(progress.last().unwrap().done);
        assert_eq!(progress.last().unwrap().rows, 2049);
        if format == Format::InsertSql {
            let sql = std::fs::read_to_string(&path).unwrap();
            assert!(sql.contains("CREATE TABLE records"));
            assert!(!sql.contains("other_table"));
            assert!(!sql.contains("CREATE VIEW"));
            assert!(sql.contains("X'00ff'"));
        } else if matches!(format, Format::Csv | Format::Json | Format::Xlsx) {
            let data = read_file(&NeverCancelled, &path, &ReadOptions::default()).unwrap();
            assert_eq!(data.rows.len(), 2049);
            assert!(data.columns.iter().any(|c| c == "twice"));
            assert!(data.rows.last().unwrap().iter().any(|c| c.text() == "4098"));
        } else {
            let value = std::fs::read_to_string(&path).unwrap();
            assert!(value.contains("4098"));
            assert!(value.contains("twice"));
        }
    }
}

#[test]
fn table_structure_and_drop_round_trip_and_do_not_change_source() {
    let (dir, profile, queries) = fixture();
    for mode in [Mode::Structure, Mode::StructureAndData] {
        let path = dir.path().join(format!("{}-drop.sql", mode.label()));
        let summary = queries
            .export_table_configured(
                &Credentials::default(),
                TableRequest {
                    profile: &profile,
                    scope: "main",
                    table: "records",
                    path: &path,
                    mode,
                    format: Format::InsertSql,
                    options: Options {
                        drop_existing: true,
                        ..Default::default()
                    },
                },
                &QueryCancel::new(),
                None,
            )
            .unwrap();
        assert_eq!(summary.rows, if mode == Mode::Structure { 0 } else { 2049 });
        let sql = std::fs::read_to_string(path).unwrap();
        assert!(sql.contains("DROP TABLE IF EXISTS \"records\""));
        let mut target_config = profile.config.clone();
        target_config.database = dir
            .path()
            .join(format!("target-{}.db", mode.label()))
            .display()
            .to_string();
        let target = NativeSqlite::open(&target_config).unwrap();
        target
            .query("CREATE TABLE records(old TEXT)", &[], 1)
            .unwrap();
        superlink_files::sql_stream::statements(
            &superlink_files::NeverCancelled,
            sql.as_bytes(),
            "sqlite",
            |statement, _| {
                target
                    .query(statement, &[], 1)
                    .map(|_| ())
                    .map_err(|e| FileError::invalid(e.to_string()))
            },
        )
        .unwrap();
        assert_eq!(
            target
                .query("SELECT count(*) FROM records", &[], 1)
                .unwrap()
                .rows[0][0],
            json!(summary.rows)
        );
    }
    let source = NativeSqlite::open(&profile.config).unwrap();
    assert_eq!(
        source
            .query("SELECT count(*) FROM records", &[], 1)
            .unwrap()
            .rows[0][0],
        json!(2049)
    );
}

#[test]
fn table_exports_reject_views_preserve_destinations_and_cancel_without_partial_files() {
    let (dir, profile, queries) = fixture();
    let path = dir.path().join("table.csv");
    std::fs::write(&path, "keep").unwrap();
    let request = || TableRequest {
        profile: &profile,
        scope: "main",
        table: "records",
        path: &path,
        mode: Mode::StructureAndData,
        format: Format::Csv,
        options: Options::default(),
    };
    assert!(
        queries
            .export_table_configured(
                &Credentials::default(),
                request(),
                &QueryCancel::new(),
                None
            )
            .unwrap_err()
            .contains("已存在")
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "keep");
    std::fs::remove_file(&path).unwrap();
    let cancel = QueryCancel::new();
    let trigger = cancel.clone();
    assert!(
        queries
            .export_table_configured(
                &Credentials::default(),
                request(),
                &cancel,
                Some(&mut |p| {
                    if p.phase == "导出表数据" {
                        trigger.cancel();
                    }
                })
            )
            .is_err()
    );
    assert!(!path.exists());
    let mut view = request();
    view.table = "report";
    assert!(
        queries
            .export_table_configured(&Credentials::default(), view, &QueryCancel::new(), None)
            .is_err()
    );
    assert!(!path.exists());
    assert!(!std::fs::read_dir(dir.path()).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".superlink-")
    }));
}

#[test]
fn confirmed_replacement_is_forwarded_for_database_sql_and_all_table_formats() {
    let (dir, profile, queries) = fixture();
    let options = Options {
        overwrite: true,
        ..Default::default()
    };
    for mode in [Mode::Structure, Mode::StructureAndData] {
        let path = dir.path().join(format!("database-{}.sql", mode.label()));
        std::fs::write(&path, "original").unwrap();
        let summary = queries
            .export_database_configured(
                &Credentials::default(),
                Request {
                    profile: &profile,
                    scope: "main",
                    path: &path,
                    mode,
                },
                options,
                &QueryCancel::new(),
                None,
            )
            .unwrap();
        let sql = std::fs::read_to_string(&path).unwrap();
        assert!(sql.contains("CREATE TABLE"));
        assert_eq!(summary.rows, if mode == Mode::Structure { 0 } else { 2049 });
    }
    for format in Format::ALL {
        let path = dir.path().join(format!("replace{}", format.extension()));
        std::fs::write(&path, "original").unwrap();
        let request = || TableRequest {
            profile: &profile,
            scope: "main",
            table: "records",
            path: &path,
            mode: Mode::StructureAndData,
            format,
            options,
        };
        let mut published = false;
        let summary = queries
            .export_table_configured(
                &Credentials::default(),
                request(),
                &QueryCancel::new(),
                Some(&mut |p| {
                    if p.done {
                        published = true;
                    } else {
                        assert_eq!(std::fs::read(&path).unwrap(), b"original");
                    }
                }),
            )
            .unwrap();
        assert!(published);
        assert_eq!(summary.rows, 2049);
        assert_ne!(std::fs::read(&path).unwrap(), b"original");

        std::fs::write(&path, "original").unwrap();
        let cancel = QueryCancel::new();
        let trigger = cancel.clone();
        assert!(
            queries
                .export_table_configured(
                    &Credentials::default(),
                    request(),
                    &cancel,
                    Some(&mut |p| {
                        if p.phase == "导出表数据" {
                            trigger.cancel();
                        }
                    })
                )
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
    }
    assert!(!std::fs::read_dir(dir.path()).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".superlink-")
    }));
}
