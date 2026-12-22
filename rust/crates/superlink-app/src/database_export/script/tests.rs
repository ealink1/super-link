use super::*;
use std::fs;
use superlink_domain::ConnectionConfig;
use superlink_drivers::NativeSqlite;

fn profile(dir: &Path, name: &str) -> Profile {
    Profile {
        config: ConnectionConfig {
            kind: "sqlite".into(),
            database: dir.join(name).display().to_string(),
            ..Default::default()
        },
        ..Default::default()
    }
}
fn prepare(service: &QueryService, profile: &Profile, path: &Path) -> Result<ScriptPlan, String> {
    service.prepare_script(
        ScriptRequest {
            profile,
            scope: "main",
            path,
            options: Default::default(),
        },
        &QueryCancel::new(),
        |_| {},
    )
}
fn run(service: &QueryService, plan: &ScriptPlan) -> Result<ScriptProgress, String> {
    service.run_script(
        &Credentials::default(),
        plan,
        true,
        &QueryCancel::new(),
        |_| {},
    )
}

#[test]
fn backup_restores_views_data_and_empty_table_on_an_isolated_connection() {
    let dir = tempfile::tempdir().unwrap();
    let source = profile(dir.path(), "from.db");
    let target = profile(dir.path(), "to.db");
    let db = NativeSqlite::open(&source.config).unwrap();
    for sql in [
        "CREATE TABLE users(id INTEGER PRIMARY KEY, name TEXT, value BLOB)",
        "CREATE VIEW active AS SELECT name FROM users",
        "CREATE TABLE empty(id INT)",
        "INSERT INTO users VALUES(1,'中文;O''Reilly',X'00FF'),(2,NULL,NULL)",
    ] {
        db.query(sql, &[], 1).unwrap();
    }
    let service = QueryService::new(dir.path());
    let path = dir.path().join("backup.sql");
    service
        .export_database_configured(
            &Credentials::default(),
            Request {
                profile: &source,
                path: &path,
                scope: "main",
                mode: Mode::StructureAndData,
            },
            Options {
                drop_existing: true,
                ..Default::default()
            },
            &QueryCancel::new(),
            None,
        )
        .unwrap();
    let content = fs::read_to_string(&path).unwrap();
    assert!(content.starts_with("-- SuperLink SQL Export"));
    assert!(content.contains("-- (0 rows)"));
    assert!(content.contains("-- View: main.active"));
    assert!(content.contains("-- View data export skipped"));
    assert!(content.find("DROP VIEW").unwrap() < content.find("DROP TABLE").unwrap());
    let plan = prepare(&service, &target, &path).unwrap();
    assert_eq!(plan.destructive, 3);
    for _ in 0..2 {
        let result = run(&service, &plan).unwrap();
        assert_eq!(result.succeeded, 7);
        assert_eq!(result.affected, 2);
    }
    let db = NativeSqlite::open(&target.config).unwrap();
    let rows = db
        .query("SELECT name FROM active WHERE name IS NOT NULL", &[], 1)
        .unwrap();
    assert_eq!(rows.rows[0][0], "中文;O'Reilly");
    assert_eq!(
        db.query("SELECT hex(value) FROM users WHERE id=1", &[], 1)
            .unwrap()
            .rows[0][0],
        "00FF"
    );
}

#[test]
fn data_only_filters_objects_and_columns_and_never_drops() {
    let dir = tempfile::tempdir().unwrap();
    let source = profile(dir.path(), "one.db");
    let db = NativeSqlite::open(&source.config).unwrap();
    for sql in [
        "CREATE TABLE users(id INT, name TEXT)",
        "CREATE TABLE ignored(id INT)",
        "INSERT INTO users VALUES(1,'not exported')",
    ] {
        db.query(sql, &[], 1).unwrap();
    }
    let service = QueryService::new(dir.path());
    let path = dir.path().join("data.sql");
    let selection = Selection {
        objects: Some(["users".into()].into()),
        columns: [("users".into(), ["id".into()].into())].into(),
    };
    service
        .export_selected(
            &Credentials::default(),
            Request {
                profile: &source,
                path: &path,
                scope: "main",
                mode: Mode::Data,
            },
            (
                Options {
                    drop_existing: true,
                    ..Default::default()
                },
                &selection,
            ),
            &QueryCancel::new(),
            None,
        )
        .unwrap();
    let sql = fs::read_to_string(&path).unwrap();
    assert!(sql.contains("INSERT INTO \"users\" (\"id\") VALUES (1);"));
    for absent in ["DROP", "CREATE", "not exported", "ignored"] {
        assert!(!sql.contains(absent));
    }
}

#[test]
fn preflight_cancellation_protection_and_change_detection_prevent_writes() {
    let dir = tempfile::tempdir().unwrap();
    let mut target = profile(dir.path(), "to.db");
    let service = QueryService::new(dir.path());
    let path = dir.path().join("input.sql");
    fs::write(&path, "CREATE TABLE t(id INT); SELECT 'unterminated").unwrap();
    assert!(prepare(&service, &target, &path).is_err());
    fs::write(&path, "CREATE TABLE t(id INT);").unwrap();
    target.read_only = true;
    assert!(prepare(&service, &target, &path).is_err());
    target.read_only = false;
    let plan = prepare(&service, &target, &path).unwrap();
    let cancel = QueryCancel::new();
    assert!(
        service
            .run_script(&Credentials::default(), &plan, false, &cancel, |_| {})
            .is_err()
    );
    cancel.cancel();
    assert!(
        service
            .run_script(&Credentials::default(), &plan, true, &cancel, |_| {})
            .is_err()
    );
    assert!(!Path::new(&target.config.database).exists());
    fs::write(&path, "CREATE TABLE u(id INT);").unwrap();
    assert!(run(&service, &plan).unwrap_err().contains("变更"));
    assert!(
        NativeSqlite::open(&target.config)
            .unwrap()
            .tables()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn script_session_supports_temporary_tables_transactions_and_continue_on_error() {
    let dir = tempfile::tempdir().unwrap();
    let target = profile(dir.path(), "to.db");
    let service = QueryService::new(dir.path());
    let path = dir.path().join("input.sql");
    fs::write(&path,"CREATE TEMP TABLE tmp(id INT); BEGIN; INSERT INTO tmp VALUES(1); CREATE TABLE dest AS SELECT * FROM tmp; COMMIT; INSERT INTO missing VALUES('private'); INSERT INTO dest VALUES(2);").unwrap();
    let mut plan = prepare(&service, &target, &path).unwrap();
    plan.options.continue_on_error = true;
    let p = run(&service, &plan).unwrap();
    assert_eq!((p.succeeded, p.failed), (6, 1));
    assert!(!p.errors[0].contains("private"));
    let db = NativeSqlite::open(&target.config).unwrap();
    assert_eq!(
        db.query("SELECT COUNT(*) FROM dest", &[], 1).unwrap().rows[0][0],
        2
    );
    fs::write(&path, "INSERT INTO missing VALUES(0); DELETE FROM dest;").unwrap();
    assert!(run(&service, &prepare(&service, &target, &path).unwrap()).is_err());
    assert_eq!(
        db.query("SELECT COUNT(*) FROM dest", &[], 1).unwrap().rows[0][0],
        2
    );
}

#[test]
fn mysql_restore_pins_backup_qualifiers_without_touching_values() {
    let dir = tempfile::tempdir().unwrap();
    let mut target = profile(dir.path(), "");
    target.config.kind = "mysql".into();
    let path = dir.path().join("backup.sql");
    fs::write(&path,"-- SuperLink SQL Export\nCREATE DATABASE IF NOT EXISTS `old`; USE `old`; SET @@GLOBAL.GTID_PURGED='';").unwrap();
    let service = QueryService::new(dir.path());
    let mut plan = prepare(&service, &target, &path).unwrap();
    assert_eq!(plan.gtid, 1);
    assert!(plan.bootstrap);
    plan.options.skip_gtid = true;
    assert!(
        policy::prepare(&plan, "SET @@GLOBAL.GTID_PURGED=''")
            .unwrap()
            .is_none()
    );
    assert!(
        policy::prepare(&plan, "CREATE DATABASE IF NOT EXISTS `old`")
            .unwrap()
            .is_none()
    );
    assert_eq!(
        policy::prepare(&plan, "USE `old`").unwrap().unwrap(),
        "USE `main`"
    );
    assert_eq!(
        policy::prepare(&plan, "INSERT INTO `old`.`t` VALUES ('`old`.`t`', '中文')")
            .unwrap()
            .unwrap(),
        "INSERT INTO `main`.`t` VALUES ('`old`.`t`', '中文')"
    );
}

#[test]
#[ignore = "provide a local SQL fixture to validate parsing without executing"]
fn preflight_local_mysql_backup() {
    let Some(input) = std::env::var_os("SUPERLINK_TEST_MYSQL_DUMP") else {
        return;
    };
    let path = PathBuf::from(input);
    let mut target = profile(Path::new(""), "");
    target.config.kind = "mysql".into();
    let service = QueryService::new(Path::new(""));
    let plan = prepare(&service, &target, &path).unwrap();
    assert!(plan.bootstrap && plan.file_database.is_some());
    println!(
        "Preflight passed: {} statements, {} destructive",
        plan.count, plan.destructive
    );
}

#[test]
#[ignore = "requires a fresh disposable loopback MySQL instance with sl_source and sl_target"]
fn isolated_mysql_dump_restore() {
    use superlink_drivers::NativeMysql;
    let Ok(value) = std::env::var("SUPERLINK_TEST_ISOLATED_MYSQL_PORT") else {
        return;
    };
    let port = value.parse().unwrap();
    let mut source = Profile {
        config: ConnectionConfig {
            kind: "mysql".into(),
            host: "127.0.0.1".into(),
            port,
            user: "root".into(),
            database: "sl_source".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let mut db = NativeMysql::open(&source.config).unwrap();
    for sql in [
        "CREATE TABLE users(id INT PRIMARY KEY, name VARCHAR(128), payload BLOB, created DATETIME(3), twice INT GENERATED ALWAYS AS (id * 2) STORED)",
        "CREATE VIEW active AS SELECT id,name FROM users",
        "CREATE TABLE empty_table(id INT)",
        "INSERT INTO users(id,name,payload) VALUES (1, '中文;O''Reilly',X'00FF'),(2, NULL,NULL),(3,CONVERT(X'615c62' USING utf8mb4),NULL)",
        "UPDATE users SET created='2026-09-01 12:00:01.145' WHERE id=1",
    ] {
        db.query(sql, &[], 1).unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let service = QueryService::new(dir.path());
    let path = dir.path().join("backup.sql");
    let summary = service
        .export_database_configured(
            &Credentials::default(),
            Request {
                profile: &source,
                path: &path,
                scope: "sl_source",
                mode: Mode::StructureAndData,
            },
            Options {
                include_database_context: true,
                drop_existing: true,
                ..Default::default()
            },
            &QueryCancel::new(),
            None,
        )
        .unwrap();
    assert_eq!((summary.tables, summary.rows), (3, 3));
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("2026-09-01 12:00:01.145")
    );
    source.config.database = "sl_target".into();
    let plan = service
        .prepare_script(
            ScriptRequest {
                profile: &source,
                scope: "sl_target",
                path: &path,
                options: Default::default(),
            },
            &QueryCancel::new(),
            |_| {},
        )
        .unwrap();
    for _ in 0..2 {
        let p = run(&service, &plan).unwrap();
        assert_eq!(p.failed, 0);
    }
    let mut restored = NativeMysql::open(&source.config).unwrap();
    for query in [
        "SELECT id,name,HEX(payload),created,twice FROM users ORDER BY id",
        "SELECT id,name FROM active ORDER BY id",
        "SELECT * FROM empty_table",
    ] {
        assert!(
            db.query(query, &[], 10).unwrap().rows == restored.query(query, &[], 10).unwrap().rows
        );
    }
    assert_eq!(
        restored
            .query("SELECT COUNT(*) FROM users", &[], 1)
            .unwrap()
            .rows[0][0],
        3
    );
}

#[test]
fn multiple_databases_require_file_scope_and_script_protection_is_checked() {
    let dir = tempfile::tempdir().unwrap();
    let mut target = profile(dir.path(), "");
    target.config.kind = "mysql".into();
    let path = dir.path().join("multi.sql");
    fs::write(&path, "USE `first`; SELECT 1; USE `second`;").unwrap();
    let service = QueryService::new(dir.path());
    let plan = prepare(&service, &target, &path).unwrap();
    assert!(plan.requires_file_scope);
    assert!(run(&service, &plan).unwrap_err().contains("库名"));
    target.config.protection = Some(serde_json::json!({"restrictStructureEdit":true}));
    assert!(prepare(&service, &target, &path).is_err());
}

#[test]
fn gtid_decision_is_scoped_to_global_assignments() {
    let mut check = policy::Inspection::default();
    check.inspect("mysql", "SET @x = 'GTID_PURGED'").unwrap();
    check
        .inspect("mysql", "/*!80000 SET @@GLOBAL.GTID_PURGED = 'abc' */")
        .unwrap();
    check
        .inspect("mysql", "SET GLOBAL GTID_PURGED := 'abc'")
        .unwrap();
    assert_eq!(check.gtid, 2);
    assert_eq!(
        policy::reset_sql("8.4.1").unwrap(),
        "RESET BINARY LOGS AND GTIDS"
    );
    assert_eq!(policy::reset_sql("8.0.39").unwrap(), "RESET MASTER");
    assert!(policy::reset_sql("10.6.0-MariaDB").is_err());
}
