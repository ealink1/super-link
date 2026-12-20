//! A loopback OpenSSH service forwards to a private PostgreSQL network.
use super::*;
use std::io::Write;

fn read() -> String {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    line.trim_end().into()
}

fn fault(action: &str) {
    println!("{action}");
    std::io::stdout().flush().unwrap();
    assert_eq!(read(), "ok");
}

pub fn run(q: &Arc<QueryService>) {
    let mut c = Credentials {
        password: read(),
        ..Default::default()
    };
    c.extra
        .insert("ssh".into(), serde_json::json!({"password":read()}));
    let mut p = Profile {
        id: "tunnel-acceptance".into(),
        revision: 1,
        config: ConnectionConfig {
            kind: "postgres".into(),
            host: "ledger".into(),
            port: 5432,
            user: "postgres".into(),
            database: "postgres".into(),
            use_ssh: true,
            timeout: 5,
            query_timeout: 10,
            ssh: Some(serde_json::json!({
                "user":"qa", "host":"127.0.0.1",
                "port":env::var("SUPERLINK_QA_PORT").unwrap().parse::<u16>().unwrap(),
                "hostKeyFingerprint":env::var("SUPERLINK_QA_PIN").unwrap(),
            })),
            ..Default::default()
        },
        ..Default::default()
    };
    let mut wrong = p.clone();
    wrong.config.ssh.as_mut().unwrap()["hostKeyFingerprint"] = serde_json::json!("SHA256:wrong");
    assert!(q.test_connection(&wrong, &c).is_err());
    sql(q, &p, &c, "CREATE TABLE ledger (id INT PRIMARY KEY)");
    let mut uri = p.clone();
    uri.config.uri = format!("postgresql://postgres:{}@ledger:5432/postgres", c.password);
    assert!(sql(q, &uri, &c, "SELECT 1").rows[0][0] == 1);
    fault("slow");
    let start = Instant::now();
    assert!(sql(q, &p, &c, "SELECT 1").rows[0][0] == 1);
    assert!(start.elapsed() > Duration::from_millis(200));
    fault("up");
    p.config.query_timeout = 3;
    for (index, action) in ["switch", "switch", "blackhole", "pause"]
        .into_iter()
        .enumerate()
    {
        let t = tx(q, &p, c.clone());
        let idle = t.execute(request("SELECT setting FROM pg_catalog.pg_settings WHERE name='idle_in_transaction_session_timeout'")).unwrap();
        assert!(idle[0].rows[0][0] == if index == 0 { "180000" } else { "8000" });
        t.execute(request("INSERT INTO ledger VALUES (1)")).unwrap();
        fault(action);
        let start = Instant::now();
        assert!(t.execute(request("SELECT 1")).is_err());
        assert!(!t.live() && t.cancel.wait_finished(Duration::from_secs(5)));
        assert!(start.elapsed() < Duration::from_secs(8));
        if action == "blackhole" {
            fault("up");
        } else if action == "pause" {
            fault("resume");
        }
        assert!(sql(q, &p, &c, "SELECT * FROM ledger").rows.is_empty());
        fault("check");
        if index == 0 {
            fault("stricter");
        }
    }
    let t = tx(q, &p, c.clone());
    t.execute(request("INSERT INTO ledger VALUES(2)")).unwrap();
    fault("blackhole");
    let start = Instant::now();
    assert!(t.end(true).unwrap_err().contains("未能确认事务结果"));
    assert!(start.elapsed() < Duration::from_secs(7));
    fault("up");
    assert!(t.cancel.wait_finished(Duration::from_secs(5)));
    // The server may have accepted COMMIT before the reply was lost.
    let rows = sql(q, &p, &c, "SELECT id FROM ledger");
    assert!(rows.rows.is_empty() || (rows.rows.len() == 1 && rows.rows[0][0] == 2));
    let t = tx(q, &p, c.clone());
    t.execute(request("INSERT INTO ledger VALUES(3)")).unwrap();
    t.end(true).unwrap();
    assert!(t.cancel.wait_finished(Duration::from_secs(5)));
    for _ in 0..10 {
        assert!(sql(q, &p, &c, "SELECT count(*) FROM ledger WHERE id=3").rows[0][0] == 1);
    }
    fault("check");
}
