//! Loopback-only fixtures started by tools/beta_acceptance.py.
use super::*;
use std::io::Write;
fn network(mode: &str) {
    println!("link {mode}");
    std::io::stdout().flush().unwrap();
    let mut reply = String::new();
    std::io::stdin().read_line(&mut reply).unwrap();
    assert_eq!(reply.trim(), "ok");
}
fn pg(q: &Arc<QueryService>, p: &Profile, c: &Credentials) {
    let run = |s: &str| sql(q, p, c, s);
    run("CREATE TABLE ledger(id INTEGER PRIMARY KEY)");
    assert!(q.databases(p, c).unwrap().iter().any(|db| db == "postgres"));
    let tables = q.tables(p, c, "postgres").unwrap();
    let ledger = tables
        .iter()
        .find(|t| t.name == "ledger" || t.name == "public.ledger")
        .unwrap();
    let structure = q.structure(p, c, "postgres", &ledger.name).unwrap();
    assert!(structure.columns.len() == 1 && structure.columns[0].primary_key);
    let mut short = p.clone();
    short.config.query_timeout = 2;
    network("stall");
    let before = Instant::now();
    assert!(q.execute(&short, c, "SELECT 1", 1).is_err());
    assert!(before.elapsed() < Duration::from_secs(5));
    network("up");
    network("slow");
    let start = Instant::now();
    assert!(run("SELECT 1").rows[0][0] == 1);
    assert!(start.elapsed() >= Duration::from_millis(100));
    network("up");
    for _ in 0..3 {
        let t = tx(q, p, c.clone());
        t.execute(request("INSERT INTO ledger VALUES(1)")).unwrap();
        network("drop");
        assert!(t.execute(request("SELECT * FROM ledger")).is_err());
        assert!(!t.live());
        network("up");
        assert!(run("SELECT * FROM ledger").rows.is_empty());
    }
    let t = tx(q, p, c.clone());
    t.execute(request("INSERT INTO ledger VALUES(2)")).unwrap();
    t.end(true).unwrap();
    assert!(run("SELECT * FROM ledger").rows.len() == 1);
}
fn redis(q: &QueryService, p: &Profile, c: &Credentials) {
    let run = |s: &str| sql(q, p, c, s);
    run("SET beta:sku '零售 2026'");
    assert!(run("GET beta:sku").rows[0][0] == "零售 2026");
    network("slow");
    assert!(!run("PING").rows.is_empty());
    let mut short = p.clone();
    short.config.query_timeout = 1;
    for mode in ["drop", "stall", "drop", "stall"] {
        network(mode);
        let start = Instant::now();
        assert!(q.execute(&short, c, "INCR beta:attempt", 1).is_err());
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "timeout did not release agent"
        );
        network("up");
        assert!(run("GET beta:sku").rows[0][0] == "零售 2026");
    }
    assert!(run("EXISTS beta:attempt").rows[0][0] == 0);
    network("lose_ack");
    let err = q
        .execute(p, c, "INCR beta:once", 1)
        .expect_err("missing reply must fail");
    assert!(
        err.to_string().contains("执行结果未确认"),
        "uncertain write warning lost"
    );
    network("up");
    assert!(run("GET beta:once").rows[0][0] == "1");
}

pub fn run(q: &Arc<QueryService>) {
    let kind = env::var("SUPERLINK_QA_KIND").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (user, db) = match kind.as_str() {
        "postgres" => ("postgres", "postgres".to_string()),
        "clickhouse" => ("default", "default".to_string()),
        "duckdb" => ("", dir.path().join("beta.duckdb").to_string_lossy().into()),
        "mongodb" => ("", "beta".to_string()),
        "qdrant" | "redis" => ("", String::new()),
        _ => panic!("unknown QA driver"),
    };
    let p = Profile {
        id: kind.clone(),
        revision: 1,
        config: ConnectionConfig {
            kind: kind.clone(),
            user: user.into(),
            database: db,
            host: "127.0.0.1".into(),
            port: env::var("SUPERLINK_QA_PORT").unwrap().parse().unwrap(),
            timeout: 3,
            query_timeout: 10,
            ..Default::default()
        },
        ..Default::default()
    };
    let c = Credentials {
        password: env::var("SUPERLINK_QA_PASSWORD").unwrap_or_default(),
        ..Default::default()
    };
    q.sample(&p, &c, &QueryCancel::new())
        .expect("initial service probe");
    let run = |s: &str| sql(q, &p, &c, s);
    match kind.as_str() {
        "postgres" => pg(q, &p, &c),
        "redis" => redis(q, &p, &c),
        "duckdb" => {
            run("CREATE TABLE orders AS SELECT i AS id FROM range(1000000) t(i)");
            let r = run("SELECT * FROM orders");
            assert!(r.truncated && r.rows.len() == 100);
            assert!(run("SELECT count(*) FROM orders").rows[0][0] == 1000000);
        }
        "clickhouse" => {
            let r = run("SELECT number FROM numbers(10000000)");
            assert!(r.truncated && r.rows.len() == 100);
            let r = run("SELECT count(*) FROM numbers(10000000)");
            assert!(r.rows[0][0] == 10000000 || r.rows[0][0] == "10000000");
        }
        "mongodb" => {
            let docs = (0..600)
                .map(|i| serde_json::json!({"sku":"零售","n":i}))
                .collect::<Vec<_>>();
            run(&serde_json::json!({"insert":"orders","documents":docs}).to_string());
            let page = run(r#"{"find":"orders","filter":{"sku":"零售"},"sort":{"n":1}}"#);
            assert_eq!(page.rows.len(), 100);
            assert!(
                page.truncated,
                "capped find result missing truncation marker"
            );
            let exact = run(r#"{"find":"orders","limit":100}"#);
            assert!(!exact.truncated);
            let single = run(r#"{"find":"orders","batchSize":12,"singleBatch":true}"#);
            assert!(single.rows.len() == 12 && !single.truncated);
            let many = q
                .execute(
                    &p,
                    &c,
                    r#"{"find":"orders","limit":600,"batchSize":50}"#,
                    700,
                )
                .unwrap();
            assert!(many.rows.len() == 600 && !many.truncated);
            let r = q
                .execute(&p, &c, r#"{"aggregate":"orders","pipeline":[]}"#, 700)
                .unwrap();
            assert!(r.rows.len() == 600 && !r.truncated);
        }
        "qdrant" => {
            run(r#"{"create_collection":"orders","vectors":{"size":2,"distance":"Cosine"}}"#);
            run(
                r#"{"upsert":"orders","points":[{"id":1,"vector":[1,0],"payload":{"sku":"测试"}}]}"#,
            );
            assert_eq!(
                run(r#"{"search":"orders","vector":[1,0],"limit":1}"#)
                    .rows
                    .len(),
                1
            );
            assert_eq!(run(r#"{"scroll":"orders"}"#).rows.len(), 1);
            network("drop");
            assert!(
                q.sample(&p, &c, &QueryCancel::new()).is_err(),
                "offline service marked healthy"
            );
            network("up");
        }
        _ => unreachable!(),
    }
    q.sample(&p, &c, &QueryCancel::new())
        .expect("recovery probe");
    println!("passed {kind}");
}
