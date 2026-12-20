use super::*;
use std::io::Read;
use superlink_drivers::arguments::bytes;

pub fn run(q: &Arc<QueryService>) {
    let kind = env::args().nth(2).unwrap();
    let ms = match kind.as_str() {
        "sqlserver" => true,
        "oracle" => false,
        _ => panic!("unexpected fixture"),
    };
    let scope = if ms { "tempdb" } else { "SLTEST" };
    let p = Profile {
        id: kind.clone(),
        revision: 1,
        config: ConnectionConfig {
            kind: kind.clone(),
            host: "127.0.0.1".into(),
            port: env::var("SUPERLINK_QA_PORT").unwrap().parse().unwrap(),
            user: if ms { "sa" } else { "SLTEST" }.into(),
            database: if ms { scope } else { "FREEPDB1" }.into(),
            timeout: 10,
            query_timeout: 15,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut c = Credentials::default();
    std::io::stdin().read_to_string(&mut c.password).unwrap();
    if ms {
        // Only the disposable loopback container uses a self-signed certificate.
        let dsn = format!(
            "server=tcp:127.0.0.1,{};database=tempdb;user=sa;password={};TrustServerCertificate=true;Encrypt=true",
            p.config.port, c.password
        );
        c.extra.insert("dsn".into(), dsn.into());
    }
    q.test_connection(&p, &c).expect("connection test");
    let run = |s: &str| sql(q, &p, &c, s);
    println!("{kind} connected");
    let types = if ms {
        "label NVARCHAR(64), payload VARBINARY(16)"
    } else {
        "label VARCHAR2(64), payload RAW(16)"
    };
    run(&format!(
        "CREATE TABLE retail(id INT PRIMARY KEY, {types}, amount DECIMAL(24,4), memo CHAR(1))"
    ));
    run("CREATE TABLE refunds(id INT PRIMARY KEY, line_id INT REFERENCES retail(id))");
    let binary = bytes(&[0, 255, 127, 1]);
    let req = Execution {
        text: "INSERT INTO retail VALUES (1,:label,:payload,123456789012345.6789,NULL)".into(),
        parameters: [
            ("label".into(), "账单 🧾".into()),
            ("payload".into(), binary.clone()),
        ]
        .into_iter()
        .collect(),
        write: true,
        ..Default::default()
    };
    q.execute_request(&p, &c, &req, &QueryCancel::new())
        .expect("parameter insert");
    run("INSERT INTO retail (id,amount) VALUES (2,-0.0123)");
    let rows = run("SELECT label,payload,amount,memo FROM retail ORDER BY id").rows;
    assert!(rows.len() == 2);
    assert!(rows[0][0] == "账单 🧾", "unicode");
    assert!(rows[0][1] == binary, "binary");
    assert!(rows[0][2] == "123456789012345.6789", "precision");
    assert!(rows[0][3].is_null() && rows[1][1].is_null());
    assert!(rows[1][2] == "-0.0123", "negative decimal");
    let date = run(if ms {
        "SELECT CAST('2024-02-29T12:34:56.123456' AS datetime2(6))"
    } else {
        "SELECT TIMESTAMP '2024-02-29 12:34:56.123456' FROM dual"
    });
    let text = date.rows[0][0].as_str().unwrap();
    assert!(text.starts_with("2024-02-29") && text.contains("12:34:56.123456"));
    let limited = q
        .execute(&p, &c, "SELECT id FROM retail ORDER BY id", 1)
        .unwrap();
    assert!(limited.truncated && limited.rows.len() == 1);
    println!("{kind} values and limits passed");
    assert!(q.databases(&p, &c).unwrap().iter().any(|s| s == scope));
    let tables = q.tables(&p, &c, scope).unwrap();
    for table in ["retail", "refunds"] {
        let entry = tables
            .iter()
            .find(|t| t.name.to_lowercase().ends_with(table))
            .expect("table");
        let meta = q.structure(&p, &c, scope, &entry.name).expect("metadata");
        assert!(meta.columns[0].primary_key && !meta.columns[0].nullable);
        if table == "refunds" {
            assert!(meta.foreign_keys.len() == 1);
        }
    }
    println!("{kind} catalog passed");
    let session = tx(q, &p, c.clone());
    session
        .execute(request("DELETE FROM retail WHERE id=2"))
        .unwrap();
    assert!(
        session.execute(request("SELECT id FROM retail")).unwrap()[0]
            .rows
            .len()
            == 1
    );
    session.end(false).unwrap();
    assert!(run("SELECT id FROM retail").rows.len() == 2);
    println!("{kind} rollback passed");
    let session = tx(q, &p, c.clone());
    session
        .execute(request("UPDATE retail SET amount=1 WHERE id=1"))
        .unwrap();
    session.end(true).unwrap();
    assert!(run("SELECT id FROM retail WHERE amount=1").rows.len() == 1);
    println!("{kind} commit passed");
    let session = tx(q, &p, c.clone());
    session
        .execute(request("DELETE FROM retail WHERE id=1"))
        .unwrap();
    session.cancel.cancel();
    assert!(session.cancel.wait_finished(Duration::from_secs(8)));
    drop(session);
    assert!(run("SELECT id FROM retail WHERE id=1").rows.len() == 1);
    println!("{kind} cancellation and reconnect passed");
    if ms {
        run("CREATE TABLE [账单.明细]]A] (id INT PRIMARY KEY)");
        let meta = q.structure(&p, &c, scope, "dbo.\"账单.明细]A\"").unwrap();
        assert!(meta.columns[0].primary_key);
        println!("{kind} quoted Unicode name passed");
    }
}
