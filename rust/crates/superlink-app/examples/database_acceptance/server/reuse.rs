//! Small, fixed-size server controls. Use only with a disposable slqa fixture.
use super::*;

const TABLES: usize = 48;

pub fn run(q: &Arc<QueryService>, mode: &str) {
    let (p, c) = fixture();
    let pg = p.config.kind == "postgres";
    let external = QueryService::new(superlink_app::drivers_dir());
    let ddl = |s: &str| {
        sql(&external, &p, &c, s);
    };
    if mode == "setup" {
        ddl("CREATE TABLE sl_parent(id INTEGER PRIMARY KEY)");
        ddl("INSERT INTO sl_parent VALUES (1)");
        let fields = (0..20)
            .map(|n| format!("f{n} VARCHAR(40)"))
            .collect::<Vec<_>>()
            .join(",");
        for i in 0..TABLES {
            ddl(&format!(
                "CREATE TABLE sl_t{i}(id INTEGER PRIMARY KEY, parent_id INTEGER, {fields}, FOREIGN KEY(parent_id) REFERENCES sl_parent(id))"
            ));
        }
        return;
    }
    let graph = || q.diagram(&p, &c, "slqa", &QueryCancel::new()).unwrap();
    let parent = if pg { "public.sl_parent" } else { "sl_parent" };
    let child = if pg { "public.sl_t0" } else { "sl_t0" };
    if mode == "safety" {
        safety(q, &p, &c);
        let full = || {
            let mut fresh = p.clone();
            fresh.id.clear();
            external
                .diagram(&fresh, &c, "slqa", &QueryCancel::new())
                .unwrap()
        };
        let old = graph();
        assert!(Arc::ptr_eq(&old, &graph()));
        ddl("UPDATE sl_parent SET id=1");
        assert!(Arc::ptr_eq(&old, &graph()));
        for change in [
            "CREATE TABLE sl_extra(id INTEGER PRIMARY KEY, fk INTEGER, FOREIGN KEY(fk) REFERENCES sl_parent(id))",
            "ALTER TABLE sl_extra ADD COLUMN label VARCHAR(42)",
            "ALTER TABLE sl_parent RENAME COLUMN id TO new_id",
            "ALTER TABLE sl_parent RENAME COLUMN new_id TO id",
            "ALTER TABLE sl_extra RENAME TO sl_renamed",
            "DROP TABLE sl_renamed",
        ] {
            ddl(change);
            assert!(
                graph() == full(),
                "incremental/full mismatch after external DDL"
            );
        }
        assert_eq!(old[parent].inbound.len(), TABLES);
        println!("{} isolation and metadata passed", p.config.kind);
        return;
    }
    let read = || assert!(sql(q, &p, &c, "SELECT id FROM sl_parent").rows[0][0] == 1);
    read();
    let start = Instant::now();
    for _ in 0..12 {
        read()
    }
    let reads = start.elapsed().as_micros();
    let start = Instant::now();
    let mut previous = graph();
    let cold = start.elapsed().as_micros();
    assert_eq!(previous[parent].inbound.len(), TABLES);
    let start = Instant::now();
    for _ in 0..6 {
        previous = graph();
        assert_eq!(previous[child].fields.len(), 22);
    }
    let warm = start.elapsed().as_micros();
    let mut change = 0;
    for i in 0..4 {
        ddl(if i % 2 == 0 {
            "ALTER TABLE sl_t0 ADD COLUMN extra INTEGER"
        } else {
            "ALTER TABLE sl_t0 DROP COLUMN extra"
        });
        let start = Instant::now();
        let current = graph();
        change += start.elapsed().as_micros();
        assert_eq!(current[child].fields.len(), 23 - i % 2);
        assert_ne!(current[child].fields.len(), previous[child].fields.len());
        assert_eq!(current[parent].inbound.len(), TABLES);
        previous = current;
    }
    println!(
        "{}",
        serde_json::json!({"read":reads,"cold":cold,"warm":warm,"change":change})
    );
}

fn safety(q: &Arc<QueryService>, p: &Profile, c: &Credentials) {
    let pg = p.config.kind == "postgres";
    let id_sql = if pg {
        "SELECT pg_backend_pid()"
    } else {
        "SELECT CONNECTION_ID()"
    };
    let id = || sql(q, p, c, id_sql).rows[0][0].as_i64().unwrap();
    let first = id();
    assert!(id() == first, "session not reused");
    let check = |s: &str| assert!(sql(q, p, c, s).rows[0][0] == 1, "state not isolated");
    if pg {
        check("SELECT CASE WHEN current_setting('transaction_read_only')='on' THEN 1 ELSE 0 END");
        let original = sql(q, p, c, "SELECT current_setting('application_name')");
        sql(
            q,
            p,
            c,
            "SELECT set_config('application_name','changed',false)",
        );
        assert!(sql(q, p, c, "SELECT current_setting('application_name')").rows == original.rows);
        let r = Execution {
            text: "SELECT current_schema()".into(),
            schema: "pg_catalog".into(),
            max_rows: 1,
            ..Default::default()
        };
        assert!(
            q.execute_request(p, c, &r, &QueryCancel::new()).unwrap()[0].rows[0][0] == "pg_catalog"
        );
        assert!(sql(q, p, c, "SELECT current_schema()").rows[0][0] == "public");
        check("SELECT CASE WHEN pg_try_advisory_lock(230013) THEN 1 ELSE 0 END");
        check("SELECT CASE WHEN pg_advisory_unlock(230013) THEN 0 ELSE 1 END");
    } else {
        let bound = Execution {
            text: "SELECT IF(? = 123, 1, 0)".into(),
            args: vec![serde_json::json!(123)],
            max_rows: 1,
            ..Default::default()
        };
        assert!(
            q.execute_request(p, c, &bound, &QueryCancel::new())
                .unwrap()[0]
                .rows[0][0]
                == 1
        );
        let mut streamed = bound.clone();
        streamed.text = "SELECT IF(? IS NULL AND ? = 7,1,0)".into();
        streamed.args = vec![serde_json::Value::Null, serde_json::json!(7)];
        assert!(
            q.execute_progress(p, c, &streamed, &QueryCancel::new(), |_| true)
                .unwrap()[0]
                .rows[0][0]
                == 1
        );
        let mut variable = bound.clone();
        variable.text = "SELECT @sl_bound := ?".into();
        variable.args = vec![serde_json::json!("a'b; ?")];
        q.execute_request(p, c, &variable, &QueryCancel::new())
            .unwrap();
        check("SELECT IF(@sl_bound IS NULL,1,0)");
        // Exercise the combined command directly on a disposable session.
        // The server must reject writes even if a client classified one incorrectly.
        let mut db = superlink_drivers::NativeMysql::open(&c.apply(&p.config)).unwrap();
        let mut budget = superlink_drivers::budget::ResultBudget::default();
        let sink = superlink_drivers::budget::DisplayRows::new(&mut budget, None);
        let error = db
            .query_reader_display("INSERT INTO sl_parent VALUES (99)", 1, sink)
            .unwrap_err();
        assert!(
            error.to_string().contains("1792"),
            "expected a read-only transaction error"
        );
        db.reset_reader().unwrap();
        db.plan_reader().unwrap();
        let denied = db
            .query(
                "INSERT INTO sl_parent VALUES (?)",
                &[serde_json::json!(99)],
                1,
            )
            .unwrap_err();
        assert!(
            denied.to_string().contains("1792"),
            "prepared write escaped read-only transaction"
        );
        drop(db);
        check("SELECT count(*) FROM sl_parent");
        sql(q, p, c, "SELECT @sl_probe := 42");
        check("SELECT IF(@sl_probe IS NULL,1,0)");
        check("SELECT GET_LOCK('sl_read_test',0)");
        check("SELECT IS_FREE_LOCK('sl_read_test')");
        sql(q, p, c, "SELECT LAST_INSERT_ID(42)");
        check("SELECT IF(LAST_INSERT_ID()=0,1,0)");
    }
    assert!(first == id(), "state checks destroyed the session");
    let mut changed = p.clone();
    changed.revision += 1;
    assert!(
        sql(q, &changed, c, id_sql).rows[0][0] != first,
        "revision reused"
    );
    let mut other = p.clone();
    other.id.push_str("-other");
    assert!(
        sql(q, &other, c, id_sql).rows[0][0] != first,
        "profile reused"
    );
    let scoped = Execution {
        text: id_sql.into(),
        scope: "slqa".into(),
        max_rows: 1,
        ..Default::default()
    };
    assert!(
        q.execute_request(p, c, &scoped, &QueryCancel::new())
            .unwrap()[0]
            .rows[0][0]
            != first,
        "catalog scope reused"
    );
    let mut bad = c.clone();
    bad.password.push('x');
    assert!(q.execute(p, &bad, id_sql, 1).is_err(), "credentials reused");
    if pg {
        let tx = tx(q, p, c.clone());
        tx.execute(request("INSERT INTO sl_parent VALUES (2)"))
            .unwrap();
        check("SELECT count(*) FROM sl_parent");
        tx.end(false).unwrap();
    } else {
        let mut db = superlink_drivers::NativeMysql::open(&c.apply(&p.config)).unwrap();
        db.query("START TRANSACTION", &[], 1).unwrap();
        db.query("INSERT INTO sl_parent VALUES (2)", &[], 1)
            .unwrap();
        check("SELECT count(*) FROM sl_parent");
        db.query("ROLLBACK", &[], 1).unwrap();
        sql(q, p, c, "BEGIN; INSERT INTO sl_parent VALUES (2); ROLLBACK");
    }
    check("SELECT count(*) FROM sl_parent");
    let empty = request("SELECT id AS empty_id FROM sl_parent WHERE 1=0");
    let before = id();
    let ordinary = q
        .execute_request(p, c, &empty, &QueryCancel::new())
        .unwrap();
    let streamed = q
        .execute_progress(p, c, &empty, &QueryCancel::new(), |_| true)
        .unwrap();
    for result in [&ordinary, &streamed] {
        assert!(result[0].rows.is_empty() && result[0].columns.len() == 1);
        assert_eq!(result[0].columns[0].name, "empty_id");
    }
    assert!(id() == before, "empty result discarded the lease");
    let before = id();
    assert!(
        q.execute(p, c, "SELECT * FROM sl_missing_table", 1)
            .is_err()
    );
    assert!(id() != before, "failed reader retained");
    let token = QueryCancel::new();
    let req = Execution {
        text: id_sql.into(),
        max_rows: 1,
        ..Default::default()
    };
    q.execute_request(p, c, &req, &token).unwrap();
    let before = id();
    token.cancel();
    assert!(id() == before, "late cancellation damaged another lease");
    let kill = if pg {
        format!("SELECT pg_terminate_backend({before})")
    } else {
        format!("KILL CONNECTION {before}")
    };
    // Independent operation; never issue the termination on the target itself.
    sql(q, &changed, c, &kill);
    std::thread::sleep(Duration::from_millis(100));
    let after = id();
    assert!(after != before, "terminated connection reused");
    q.release_readers(&p.id);
    assert!(id() != after, "disconnected reader retained");
    let before = id();
    let req=Execution{
        text:"WITH RECURSIVE x(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM x WHERE n<900) SELECT n FROM x".into(),
        max_rows:900,
        ..Default::default()
    };
    assert!(
        q.execute_progress(p, c, &req, &QueryCancel::new(), |_| false)
            .is_err()
    );
    assert!(id() != before, "cancelled connection retained");
    let first = id();
    let mut concurrent = None;
    q.execute_progress(p, c, &req, &QueryCancel::new(), |_| {
        if concurrent.is_none() {
            concurrent = Some(id());
            assert!(concurrent != Some(first), "same connection leased twice");
            q.release_readers(&p.id);
        }
        true
    })
    .unwrap();
    let next = id();
    assert!(
        concurrent.is_some() && Some(next) != concurrent && next != first,
        "disconnect did not invalidate in-flight lease"
    );
    let mut truncated = req;
    truncated.max_rows = 151;
    let mut delivered = 0;
    let result = q
        .execute_progress(p, c, &truncated, &QueryCancel::new(), |chunk| {
            delivered += chunk.rows.len();
            true
        })
        .unwrap();
    assert!(result[0].truncated && result[0].rows.len() + delivered == 151);
    check("SELECT 1");
    let mut timed = p.clone();
    timed.config.query_timeout = 1;
    sql(q, &timed, c, id_sql);
    let start = Instant::now();
    let slow = if pg {
        "SELECT 1 FROM pg_sleep(5)"
    } else {
        "SELECT SLEEP(5)"
    };
    assert!(q.execute(&timed, c, slow, 1).is_err());
    assert!(start.elapsed() < Duration::from_secs(4));
    assert!(sql(q, &timed, c, "SELECT 1").rows[0][0] == 1);
}
