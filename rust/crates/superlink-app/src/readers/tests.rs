use super::*;
use serde_json::json;
use superlink_domain::{ConnectionConfig, Execution};
fn fixture() -> (tempfile::TempDir, Profile, QueryService) {
    let dir = tempfile::tempdir().unwrap();
    let p = Profile {
        id: "reads".into(),
        revision: 1,
        config: ConnectionConfig {
            kind: "sqlite".into(),
            database: dir.path().join("live.db").to_string_lossy().into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let q = QueryService::new(dir.path());
    q.execute(
        &p,
        &Credentials::default(),
        "CREATE TABLE sample(id PRIMARY KEY);INSERT INTO sample VALUES(1)",
        1,
    )
    .unwrap();
    (dir, p, q)
}
fn count(q: &QueryService) -> usize {
    q.readers.0.lock().unwrap().entries.len()
}
#[test]
fn reads_reuse_only_the_same_identity_and_do_not_retain_transactions() {
    let (_dir, mut p, q) = fixture();
    let c = Credentials::default();
    let token = QueryCancel::new();
    let read =
        |p: &Profile| q.execute(p, &c, "SELECT id FROM sample", 1).unwrap().rows[0][0].clone();
    assert_eq!(count(&q), 0);
    assert_eq!(read(&p), 1);
    assert_eq!(count(&q), 1);
    q.execute(&p, &c, "BEGIN;UPDATE sample SET id=7", 1)
        .unwrap();
    assert_eq!(read(&p), 1);
    q.execute(&p, &c, "UPDATE sample SET id=3", 1).unwrap();
    assert_eq!(read(&p), 3);
    let key = q.reader_key(&p, &c, "").unwrap();
    q.with_reader(key, &token, |r| {
        assert!(r.db.query("UPDATE sample SET id=5", &[], 1).is_err());
        Ok(())
    })
    .unwrap();
    token.cancel();
    assert_eq!(read(&p), 3);
    p.revision += 1;
    read(&p);
    assert_eq!(count(&q), 2);
    for i in 0..8 {
        p.revision = i;
        read(&p);
    }
    assert_eq!(count(&q), CAPACITY);
    q.release_readers(&p.id);
    assert_eq!(count(&q), 0);
    q.with_reader(
        q.reader_key(&p, &c, "").unwrap(),
        &QueryCancel::new(),
        |_| {
            q.release_readers(&p.id);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(count(&q), 0);
    assert!(
        q.reader_key(
            &p,
            &Credentials {
                password: "unused".into(),
                ..Default::default()
            },
            ""
        )
        .is_none()
    );
    p.config.database = ":memory:".into();
    assert!(q.reader_key(&p, &c, "").is_none());
}

#[test]
fn incremental_graph_matches_full_reload_after_external_ddl() {
    let (dir, p, q) = fixture();
    let c = Credentials::default();
    let fresh = QueryService::new(dir.path());
    let graph = || q.diagram(&p, &c, "", &QueryCancel::new()).unwrap();
    let old = graph();
    assert!(Arc::ptr_eq(&old, &graph()));
    fresh.execute(&p, &c, "UPDATE sample SET id=9", 1).unwrap();
    assert!(Arc::ptr_eq(&old, &graph()));
    for ddl in [
        "CREATE TABLE child(k REFERENCES SAMPLE(id),p REFERENCES Missing(id))",
        "CREATE TABLE missing(id PRIMARY KEY)",
        "ALTER TABLE child ADD COLUMN title TEXT",
        "ALTER TABLE sample ADD COLUMN parent_text TEXT",
        "ALTER TABLE sample RENAME TO renamed",
        "DROP TABLE missing",
        "DROP TABLE child",
        "ALTER TABLE renamed ADD COLUMN price INTEGER",
    ] {
        fresh.execute(&p, &c, ddl, 1).unwrap();
        let actual = graph();
        fresh.release_readers(&p.id);
        let expected = fresh.diagram(&p, &c, "", &QueryCancel::new()).unwrap();
        assert_eq!(actual, expected, "{ddl}");
    }
    assert_eq!(old.len(), 1);
    assert!(old.contains_key("sample"));
    let latest = graph();
    q.readers.0.lock().unwrap().entries[0].since -= TTL;
    assert!(!Arc::ptr_eq(&latest, &graph()));
}

#[cfg(unix)]
#[test]
fn replacement_file_even_with_same_schema_version_gets_a_new_handle() {
    let (dir, p, q) = fixture();
    let graph = || {
        q.diagram(&p, &Credentials::default(), "", &QueryCancel::new())
            .unwrap()
    };
    assert!(graph().contains_key("sample"));
    std::fs::rename(&p.config.database, dir.path().join("previous.db")).unwrap();
    q.execute(
        &p,
        &Credentials::default(),
        "CREATE TABLE replacement(k)",
        1,
    )
    .unwrap();
    assert!(graph().contains_key("replacement"));
    assert!(!graph().contains_key("sample"));
}

#[test]
fn streamed_prefixes_preserve_parameters_order_limits_and_cancellation() {
    let (_dir, p, q) = fixture();
    let c = Credentials::default();
    let mut req=Execution{
        text:"WITH RECURSIVE x(n) AS (VALUES(:start) UNION ALL SELECT n+1 FROM x WHERE n<3000) SELECT n FROM x".into(),
        parameters:json!({"start":7}).as_object().unwrap().clone(),
        max_rows:777,..Default::default()
    };
    let mut rows = Vec::new();
    let mut result = q
        .execute_progress(&p, &c, &req, &QueryCancel::new(), |mut chunk| {
            assert_eq!(chunk.columns.is_empty(), !rows.is_empty());
            assert!(chunk.rows.len() <= 512);
            rows.append(&mut chunk.rows);
            true
        })
        .unwrap()
        .pop()
        .unwrap();
    assert!(result.truncated);
    assert_eq!(rows.len(), 640);
    rows.append(&mut result.rows);
    assert_eq!(rows.len(), 777);
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row[0], i + 7)
    }
    let token = QueryCancel::new();
    assert!(matches!(
        q.execute_progress(&p, &c, &req, &token, |_| false),
        Err(QueryError::Cancelled)
    ));
    assert_eq!(count(&q), 0);
    assert_eq!(q.execute(&p, &c, "SELECT 42", 1).unwrap().rows[0][0], 42);
    req.text = "SELECT 1; SELECT 2".into();
    let sets = q
        .execute_progress(&p, &c, &req, &QueryCancel::new(), |_| panic!())
        .unwrap();
    assert_eq!(sets.len(), 2);
    req.text = "DELETE FROM sample".into();
    assert!(
        q.execute_progress(&p, &c, &req, &QueryCancel::new(), |_| panic!())
            .is_err()
    );
}

#[test]
fn concurrent_reader_and_disconnect_never_republish_a_cancelled_lease() {
    let (_dir, p, q) = fixture();
    let (entered, wait) = std::sync::mpsc::channel();
    let (resume, paused) = std::sync::mpsc::channel();
    let cancel = QueryCancel::new();
    std::thread::scope(|s| {
        let req=Execution{text:"WITH RECURSIVE x(n) AS(VALUES(1) UNION ALL SELECT n+1 FROM x WHERE n<9999) SELECT n FROM x".into(),max_rows:9999,..Default::default()};
        let (service, profile, token) = (&q, &p, &cancel);
        let task = s.spawn(move || {
            service.execute_progress(profile, &Credentials::default(), &req, token, |_| {
                entered.send(()).unwrap();
                paused.recv_timeout(Duration::from_secs(3)).unwrap();
                true
            })
        });
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(
            q.execute(&p, &Credentials::default(), "SELECT id FROM sample", 1)
                .unwrap()
                .rows
                .len(),
            1
        );
        q.release_readers(&p.id);
        cancel.cancel();
        resume.send(()).unwrap();
        assert!(matches!(task.join().unwrap(), Err(QueryError::Cancelled)));
    });
    assert_eq!(count(&q), 0);
}

#[test]
fn reused_select_star_reflects_external_schema_changes_even_when_empty() {
    let (dir, p, q) = fixture();
    let c = Credentials::default();
    let other = QueryService::new(dir.path());
    let read = || q.execute(&p, &c, "SELECT * FROM sample", 10).unwrap();
    assert_eq!(read().columns.len(), 1);
    other
        .execute(&p, &c, "ALTER TABLE sample ADD COLUMN title TEXT", 1)
        .unwrap();
    let result = read();
    assert_eq!(result.columns.len(), 2);
    assert_eq!(result.rows[0].len(), 2);
    other
        .execute(
            &p,
            &c,
            "DELETE FROM sample;ALTER TABLE sample RENAME COLUMN title TO tag",
            1,
        )
        .unwrap();
    let empty = read();
    assert!(empty.rows.is_empty());
    assert_eq!(empty.columns[1].name, "tag");
}

#[test]
fn remote_leases_partition_credentials_profiles_and_catalogs() {
    let q = QueryService::with_directories(vec![]);
    let p = Profile {
        id: "remote".into(),
        config: ConnectionConfig {
            kind: "postgres".into(),
            user: "one".into(),
            database: "db".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let c = Credentials::default();
    let key = |p: &Profile, c: &Credentials, scope: &str| q.server_key(p, c, scope).unwrap();
    let first = key(&p, &c, "db");
    assert!(first.is_some() && first == key(&p, &c, "db"));
    assert!(first != key(&p, &c, "other"));
    assert!(
        first
            != key(
                &p,
                &Credentials {
                    password: "different".into(),
                    ..Default::default()
                },
                "db"
            )
    );
    let mut changed = p.clone();
    changed.config.user = "two".into();
    assert!(first != key(&changed, &c, "db"));
    changed = p.clone();
    changed.id = "other".into();
    assert!(first != key(&changed, &c, "db"));
    changed.config.use_ssh = true;
    assert!(key(&changed, &c, "db").is_none());
    changed.config.use_ssh = false;
    changed.config.ssl_cert_path = "client.pem".into();
    assert!(key(&changed, &c, "db").is_none());
    assert!(!server::eligible(&p, "SELECT nextval('s')"));
    assert!(!server::eligible(&p, "SELECT * FROM t FOR SHARE"));
    assert!(server::eligible(&p, "SELECT 'nextval'"));
}
