pub mod network;
pub mod reuse;
use super::retail::{SCHEMA, source, transfer};
use super::*;

fn mysql_load(q: &QueryService, src: &Profile, p: &Profile, c: &Credentials) {
    let mut cursor = 0;
    loop {
        let rows = sql(
            q,
            src,
            &Credentials::default(),
            &format!("SELECT * FROM sample WHERE id>{cursor} ORDER BY id LIMIT 64"),
        )
        .rows;
        let Some(last) = rows.last() else { break };
        cursor = last[0].as_i64().unwrap();
        let values = vec!["(?,?,?,?,?,?,?,?,?)"; rows.len()].join(",");
        let req = Execution {
            text: format!("INSERT INTO retail VALUES {values}"),
            args: rows.into_iter().flatten().collect(),
            write: true,
            ..Default::default()
        };
        q.execute_request(p, c, &req, &QueryCancel::new())
            .expect("insert retail batch");
    }
}

fn verify_rows(q: &QueryService, src: &Profile, p: &Profile, c: &Credentials) {
    let mut cursor = 0;
    loop {
        let page = format!(" WHERE id>{cursor} ORDER BY id LIMIT 100");
        let expected = sql(
            q,
            src,
            &Credentials::default(),
            &format!("SELECT * FROM sample{page}"),
        )
        .rows;
        let actual = sql(q, p, c, &format!("SELECT * FROM retail{page}")).rows;
        assert!(actual == expected, "retail readback mismatch");
        let Some(last) = actual.last() else { break };
        cursor = last[0].as_i64().unwrap();
    }
}

fn interrupt(q: &Arc<QueryService>, p: &Profile, c: &Credentials, pg: bool) {
    let mut p = p.clone();
    p.config.query_timeout = 1;
    let started = Instant::now();
    let sleep = if pg {
        "SELECT pg_sleep(8)"
    } else {
        "SELECT sleep(8)"
    };
    assert!(q.execute(&p, c, sleep, 1).is_err());
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "database deadline was not enforced"
    );
    assert!(sql(q, &p, c, "SELECT 1").rows[0][0] == 1);
}

fn blocked_writer(q: &Arc<QueryService>, p: &Profile, c: &Credentials) {
    let waiter = tx(q, p, c.clone());
    let cancel = waiter.cancel.clone();
    let blocked = std::thread::spawn(move || {
        waiter.execute(request("UPDATE retail SET quantity=0 WHERE id=1"))
    });
    let observed = (0..40).any(|_| {
        std::thread::sleep(Duration::from_millis(50));
        let sample = q.sample(p, c, &QueryCancel::new()).unwrap();
        sample.metrics[2].1.parse::<u32>().unwrap() > 0
    });
    cancel.cancel();
    assert!(cancel.wait_finished(Duration::from_secs(5)));
    assert!(blocked.join().unwrap().is_err());
    assert!(observed, "lock wait not visible in monitor");
    println!("lock wait detected and cancelled");
}

fn fixture() -> (Profile, Credentials) {
    let kind = env::var("SUPERLINK_QA_KIND").unwrap();
    assert!(matches!(kind.as_str(), "postgres" | "mysql" | "mariadb"));
    let pg = kind == "postgres";
    let prefix = if pg {
        "SUPERLINK_TEST_PG"
    } else {
        "SUPERLINK_TEST_MYSQL"
    };
    let p = Profile {
        id: kind.clone(),
        revision: 1,
        config: ConnectionConfig {
            kind: kind.clone(),
            host: "127.0.0.1".into(),
            port: env::var(format!("{prefix}_PORT")).unwrap().parse().unwrap(),
            user: env::var(format!("{prefix}_USER")).unwrap(),
            database: "slqa".into(),
            timeout: 8,
            query_timeout: 15,
            ..Default::default()
        },
        ..Default::default()
    };
    let c = Credentials {
        password: env::var(format!("{prefix}_PASSWORD")).unwrap(),
        ..Default::default()
    };
    (p, c)
}

/// Read-only cross-driver smoke test on disposable loopback instances.
/// Invoke separately with SUPERLINK_AGENTS_ONLY to check the framed route.
pub fn display(q: &QueryService) {
    let (mut p, c) = fixture();
    // With a deadline PostgreSQL is deliberately routed to the agent.
    if env::var_os("SUPERLINK_AGENTS_ONLY").is_none() && p.config.kind == "postgres" {
        p.config.query_timeout = 0;
    }
    for limit in [777, 900] {
        let req = Execution {
            text: "WITH RECURSIVE x(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM x WHERE n<900) SELECT n, '样例', NULL FROM x ORDER BY n".into(),
            max_rows: limit,
            ..Default::default()
        };
        let mut prefix = Vec::new();
        let mut sets = q
            .execute_progress(&p, &c, &req, &QueryCancel::new(), |mut chunk| {
                if prefix.is_empty() {
                    assert_eq!(chunk.rows.len(), 128);
                    assert_eq!(chunk.columns.len(), 3);
                }
                prefix.append(&mut chunk.rows);
                true
            })
            .expect("display stream");
        assert_eq!(sets.len(), 1);
        assert_eq!(prefix.len(), 640);
        let set = &mut sets[0];
        assert_eq!(set.truncated, limit < 900);
        prefix.append(&mut set.rows);
        assert_eq!(prefix.len(), limit as usize);
        for (i, row) in prefix.iter().enumerate() {
            assert!(row[0] == i + 1 && row[1] == "样例" && row[2].is_null());
        }
    }
    println!("{} display passed", p.config.kind);
}

pub fn check(q: &Arc<QueryService>) {
    let (p, c) = fixture();
    let kind = &p.config.kind;
    let pg = kind == "postgres";
    let run = |s: &str| sql(q, &p, &c, s);
    q.test_connection(&p, &c).expect("connection test");
    let row = run(
        "SELECT CAST(123456789012345.6789 AS DECIMAL(22,4)), '账单 🧾', NULL, -9007199254740993",
    );
    assert!(
        row.rows[0][0] == "123456789012345.6789",
        "decimal precision"
    );
    assert!(row.rows[0][1] == "账单 🧾", "Unicode roundtrip");
    assert!(row.rows[0][2].is_null());
    assert!(row.rows[0][3].as_i64() == Some(-9007199254740993));
    run(&format!("CREATE TABLE retail {SCHEMA}"));
    run(
        "CREATE TABLE refunds(id INTEGER PRIMARY KEY, line_id INTEGER, FOREIGN KEY (line_id) REFERENCES retail(id))",
    );
    if pg {
        run("CREATE SCHEMA pgsales");
        run("CREATE TABLE pgsales.archived(id INTEGER PRIMARY KEY)");
    }
    let sample = q
        .sample(&p, &c, &QueryCancel::new())
        .expect("server sample");
    assert_eq!(sample.metrics.len(), 3);
    assert!(
        sample.metrics.iter().all(|(_, x)| x.parse::<u64>().is_ok()),
        "invalid metric encoding"
    );
    let diagram = q
        .diagram(&p, &c, "slqa", &QueryCancel::new())
        .expect("catalog");
    if pg {
        assert!(
            diagram.contains_key("pgsales.archived"),
            "user schema missing from ER"
        );
    }
    let parent = if pg { "public.retail" } else { "retail" };
    let child = if pg { "public.refunds" } else { "refunds" };
    assert!(diagram[parent].inbound.contains(child));
    assert!(
        diagram[child]
            .outbound
            .iter()
            .any(|(name, _)| name == parent)
    );
    assert!(
        diagram[parent]
            .fields
            .iter()
            .any(|f| f.starts_with("PK · id"))
    );
    assert!(q.structure(&p, &c, "slqa", "retail").unwrap().columns[0].primary_key);
    assert!(q.tables(&p, &c, "slqa").unwrap().len() >= 2);
    let src = source();
    let empty = Credentials::default();
    let count = sql(q, &src, &empty, "SELECT COUNT(*) FROM sample").rows[0][0]
        .as_u64()
        .unwrap() as usize;
    if pg {
        transfer(q, (&src, &empty, "sample"), (&p, &c, "retail"), count);
        let session = tx(q, &p, c.clone());
        session
            .execute(request("UPDATE retail SET quantity=quantity+1 WHERE id=1"))
            .unwrap();
        let own = session
            .execute(request("SELECT quantity FROM retail WHERE id=1"))
            .unwrap();
        assert!(own[0].rows != run("SELECT quantity FROM retail WHERE id=1").rows);
        blocked_writer(q, &p, &c);
        session.end(false).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let dst = sqlite(&dir.path().join("back.db"));
        sql(
            q,
            &dst,
            &empty,
            &format!("CREATE TABLE copy_lines {SCHEMA}"),
        );
        transfer(q, (&p, &c, "retail"), (&dst, &empty, "copy_lines"), count);
        let ddl = "CREATE TABLE measurements (id INTEGER PRIMARY KEY, reading DOUBLE PRECISION)";
        run(ddl);
        sql(q, &dst, &empty, ddl);
        run("INSERT INTO measurements VALUES(1,NULL),(2,'NaN'),(3,'Infinity'),(4,'-Infinity')");
        let special = run("SELECT reading FROM measurements ORDER BY id");
        assert!(special.rows[0][0].is_null());
        assert!(
            special.rows[1..].iter().all(|row| !row[0].is_null()),
            "non-finite values decoded as NULL"
        );
        let preview = q.full_sync(
            retail::endpoint(q, &p, &c, "measurements"),
            retail::endpoint(q, &dst, &empty, "measurements"),
            None,
            &QueryCancel::new(),
            |_, _| {},
        );
        assert!(preview.unwrap_err().contains("NaN"));
        run("DELETE FROM measurements WHERE id>1");
        run("INSERT INTO measurements VALUES(2, 1.25)");
        transfer(
            q,
            (&p, &c, "measurements"),
            (&dst, &empty, "measurements"),
            2,
        );
    } else {
        mysql_load(q, &src, &p, &c);
    }
    verify_rows(q, &src, &p, &c);
    assert!(run("SELECT * FROM retail ORDER BY id").truncated);
    interrupt(q, &p, &c, pg);
    let duration = Duration::from_secs(
        env::var("SUPERLINK_QA_PROBE_SECONDS")
            .unwrap_or_default()
            .parse()
            .unwrap_or_default(),
    );
    let start = Instant::now();
    let mut probes = 0;
    let mut last_sessions = 0;
    while probes < 30 || start.elapsed() < duration {
        let snapshot = q
            .sample(&p, &c, &QueryCancel::new())
            .expect("repeated probe");
        last_sessions = snapshot.metrics[0].1.parse::<usize>().unwrap();
        if probes % 20 == 0 {
            assert!(
                q.diagram(&p, &c, "slqa", &QueryCancel::new())
                    .unwrap()
                    .contains_key(child)
            );
            assert!(run("SELECT COUNT(*) FROM retail").rows[0][0].as_u64() == Some(count as u64));
        }
        probes += 1;
        if !duration.is_zero() {
            std::thread::sleep(Duration::from_millis(180));
        }
    }
    assert!(last_sessions < 5, "unexpected open server sessions");
    println!(
        "{kind} probes={probes} elapsed={}s",
        start.elapsed().as_secs()
    );
    println!("{kind} passed: rows={count}, metadata, metrics, timeout and reconnect");
}
