use super::*;
use serde_json::json;
use superlink_drivers::{DriverSession, NativeSqlite};

#[test]
fn native_sqlite_export_does_not_require_an_installed_agent() {
    let dir = tempfile::tempdir().unwrap();
    let profile = Profile {
        config: superlink_domain::ConnectionConfig {
            kind: "sqlite".into(),
            database: dir.path().join("source.db").display().to_string(),
            ..Default::default()
        },
        ..Default::default()
    };
    let source = NativeSqlite::open(&profile.config).unwrap();
    source
        .query("CREATE TABLE items(id INTEGER, text TEXT)", &[], 1)
        .unwrap();
    source
        .query("INSERT INTO items VALUES (1, 'hello')", &[], 1)
        .unwrap();
    let path = dir.path().join("dump.sql");
    let summary = QueryService::new(dir.path().join("no-agents"))
        .export_database(
            &Credentials::default(),
            Request {
                profile: &profile,
                scope: "main",
                path: &path,
                mode: Mode::StructureAndData,
            },
            &QueryCancel::new(),
            None,
        )
        .unwrap();
    assert_eq!(summary.rows, 1);
    assert!(
        std::fs::read_to_string(path)
            .unwrap()
            .contains("INSERT INTO")
    );
}

#[test]
fn qualified_metadata_names_preserve_quoted_dots_and_plain_table_names() {
    let table = object("postgres", "db", "\"a.b\".\"c.d\"").unwrap();
    assert_eq!(table.schema, "a.b");
    assert_eq!(table.name, "c.d");
    for kind in ["mysql", "sqlite"] {
        assert_eq!(object(kind, "db", "a.b").unwrap().name, "a.b");
    }
    assert_eq!(
        object("sqlserver", "db", "[dbo].[orders]").unwrap().schema,
        "dbo"
    );
}

#[test]
fn views_are_not_exported_as_writable_tables() {
    assert!(is_view("CREATE VIEW summary AS SELECT * FROM items"));
    assert!(is_view("CREATE OR REPLACE VIEW summary AS SELECT 'TABLE'"));
    assert!(!is_view("CREATE TABLE \"VIEW\" (\"VIEW\" TEXT)"));
    assert!(binary_type("VARBINARY(32)"));
    assert!(binary_type("bytea"));
    assert!(!binary_type("VARCHAR(32)"));
}

fn agent_dir() -> std::path::PathBuf {
    std::env::var_os("SUPERLINK_TEST_DRIVERS_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bin/drivers"))
}

fn fixture() -> (tempfile::TempDir, Profile, DriverSession, QueryService) {
    let dir = tempfile::tempdir().unwrap();
    let profile = Profile {
        id: "export-source".into(),
        revision: 7,
        read_only: true,
        config: superlink_domain::ConnectionConfig {
            kind: "sqlite".into(),
            database: dir.path().join("source.db").display().to_string(),
            ..Default::default()
        },
        ..Default::default()
    };
    let drivers = agent_dir();
    let binary = drivers.join(if cfg!(windows) {
        "sqlite-driver-agent.exe"
    } else {
        "sqlite-driver-agent"
    });
    let mut session =
        DriverSession::open(binary, "sqlite").expect("build the local SQLite driver agent first");
    session.connect(&profile.config).unwrap();
    for sql in [
        "CREATE TABLE records(id INTEGER PRIMARY KEY, name TEXT, payload BLOB, large INTEGER DEFAULT 9223372036854775807, twice INTEGER GENERATED ALWAYS AS (id * 2) VIRTUAL)",
        "CREATE TABLE empty_table(name TEXT)",
        "CREATE VIEW summary AS SELECT id FROM records",
        "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<2049) INSERT INTO records(id, name, payload) SELECT x, 'O''Reilly 中文', X'00FF42' FROM n",
    ] {
        session.exec(sql, &[]).unwrap();
    }
    (dir, profile, session, QueryService::new(drivers))
}

#[test]
#[ignore = "requires locally built SQLite driver agent; run with --ignored"]
fn real_driver_dump_round_trips_beyond_display_limit_including_blob_and_generated_column() {
    let (dir, profile, _, queries) = fixture();
    for mode in [Mode::Structure, Mode::StructureAndData] {
        let path = dir.path().join(format!("{}.sql", mode.label()));
        let mut progress = Vec::new();
        let summary = queries
            .export_database(
                &Credentials::default(),
                Request {
                    profile: &profile,
                    scope: "main",
                    path: &path,
                    mode,
                },
                &QueryCancel::new(),
                Some(&mut |p| progress.push(p.clone())),
            )
            .unwrap();
        let sql = std::fs::read_to_string(&path).unwrap();
        assert_eq!(summary.tables, 3);
        assert_eq!(summary.rows, if mode == Mode::Structure { 0 } else { 2049 });
        assert!(sql.contains("CREATE VIEW summary"));
        assert!(!sql.contains("INSERT INTO \"summary\""));
        assert!(progress.last().unwrap().done);
        assert_eq!(progress.last().unwrap().fraction(), 1.0);
        let mut target = DriverSession::open(
            agent_dir().join(if cfg!(windows) {
                "sqlite-driver-agent.exe"
            } else {
                "sqlite-driver-agent"
            }),
            "sqlite",
        )
        .unwrap();
        let mut config = profile.config.clone();
        config.database = dir
            .path()
            .join(format!("restored-{}.db", mode.label()))
            .display()
            .to_string();
        target.connect(&config).unwrap();
        superlink_files::sql_stream::statements(
            &superlink_files::NeverCancelled,
            sql.as_bytes(),
            "sqlite",
            |statement, _| {
                target
                    .exec(statement, &[])
                    .map(|_| ())
                    .map_err(|e| FileError::invalid(e.to_string()))
            },
        )
        .unwrap();
        let count = target
            .query("SELECT COUNT(*) FROM records", &[], 10)
            .unwrap();
        assert_eq!(count.rows[0][0], json!(summary.rows));
        if mode == Mode::StructureAndData {
            let row = target
                .query(
                    "SELECT name, hex(payload), twice, large FROM records WHERE id=2049",
                    &[],
                    10,
                )
                .unwrap();
            assert_eq!(
                row.rows[0],
                vec![
                    json!("O'Reilly 中文"),
                    json!("00FF42"),
                    json!(4098),
                    json!(i64::MAX)
                ]
            );
        } else {
            assert!(!sql.contains("INSERT INTO"));
        }
    }
}

#[test]
#[ignore = "requires locally built SQLite driver agent; run with --ignored"]
fn real_driver_cancellation_and_existing_file_preserve_destination_and_clear_temps() {
    let (dir, profile, _, queries) = fixture();
    let path = dir.path().join("cancelled.sql");
    let cancel = QueryCancel::new();
    let trigger = cancel.clone();
    let error = queries
        .export_database(
            &Credentials::default(),
            Request {
                profile: &profile,
                scope: "main",
                path: &path,
                mode: Mode::StructureAndData,
            },
            &cancel,
            Some(&mut |p| {
                if p.phase == "导出表数据" {
                    trigger.cancel();
                }
            }),
        )
        .unwrap_err();
    assert!(error.contains("取消"));
    assert!(!path.exists());
    assert!(!std::fs::read_dir(dir.path()).unwrap().any(|p| {
        p.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".superlink-database-")
    }));
    std::fs::write(&path, "original").unwrap();
    assert!(
        queries
            .export_database(
                &Credentials::default(),
                Request {
                    profile: &profile,
                    scope: "main",
                    path: &path,
                    mode: Mode::Structure,
                },
                &QueryCancel::new(),
                None
            )
            .is_err()
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");
    let cancelled = QueryCancel::new();
    cancelled.cancel();
    assert!(
        queries
            .export_database(
                &Credentials::default(),
                Request {
                    profile: &profile,
                    scope: "main",
                    path: &dir.path().join("never.sql"),
                    mode: Mode::Structure,
                },
                &cancelled,
                None
            )
            .unwrap_err()
            .contains("取消")
    );
}
