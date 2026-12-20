//! Fixed-size local control. Never produces a qualification record.
use super::*;
mod p1;

/// Two complete groups of 50 cycles, including two query cancellations.
pub fn profile(q: &Arc<QueryService>, mode: &str) {
    if mode == "p1" {
        return p1::run(q);
    }
    if mode == "catalog" {
        return catalog(q);
    }
    assert!(matches!(mode, "fixed" | "unpaced" | "timer"));
    let dir = tempfile::tempdir().unwrap();
    let load = Load {
        q,
        p: sqlite(&dir.path().join("profile.db")),
        c: Credentials::default(),
    };
    let run = |s| sql(q, &load.p, &load.c, s);
    run("CREATE TABLE ledger(id INTEGER PRIMARY KEY, balance INTEGER NOT NULL)");
    run("INSERT INTO ledger VALUES (1,0)");
    let idle = load.open().unwrap();
    let mut ledger = Ledger::default();
    let mut rows = Vec::with_capacity(100);
    let start = Instant::now();
    for i in 0..100 {
        let mut stages = StageTimes::default();
        let cycle = Instant::now();
        if mode != "timer" {
            load.cycle(&mut ledger, i, stages.recorder(cycle)).unwrap();
        }
        let wait = Instant::now();
        if mode != "unpaced" {
            std::thread::sleep(Duration::from_millis(75));
        }
        rows.push((
            stages.micros(),
            (wait - cycle).as_micros(),
            wait.elapsed().as_micros(),
        ));
    }
    let elapsed = start.elapsed().as_micros();
    let finished = idle.cancel.clone();
    drop(idle);
    assert!(finished.wait_finished(Duration::from_secs(3)));
    load.verify(&mut ledger).unwrap();
    assert_eq!(ledger.durable, if mode == "timer" { 0 } else { 25 });
    assert!(run("PRAGMA integrity_check").rows[0][0] == "ok");
    let count = rows.len() as u128;
    let rate = (mode != "timer").then(|| count as f64 * 1e6 / elapsed as f64);
    println!(
        "{}",
        serde_json::json!({
            "mode": mode, "elapsed_us": elapsed, "samples": rows,
            "cycles_per_second": rate,
            "mean_work_us": rows.iter().map(|r| r.1).sum::<u128>() / count,
            "mean_sleep_us": rows.iter().map(|r| r.2).sum::<u128>() / count,
            "stages": STAGES
        })
    );
}

/// Exercise a wider schema and a large result without printing data or SQL.
fn catalog(q: &QueryService) {
    let dir = tempfile::tempdir().unwrap();
    let p = sqlite(&dir.path().join("catalog.db"));
    let c = Credentials::default();
    let fields = (0..20)
        .map(|i| format!("f{i} TEXT"))
        .collect::<Vec<_>>()
        .join(",");
    let mut ddl = "BEGIN; CREATE TABLE Parent(id INTEGER PRIMARY KEY);".to_owned();
    for i in 0..100 {
        ddl.push_str(&format!(
            "CREATE TABLE t{i}(id INTEGER PRIMARY KEY, a REFERENCES parent(id), b REFERENCES Parent(id), c REFERENCES Parent, {fields});"
        ));
    }
    ddl.push_str("COMMIT;");
    sql(q, &p, &c, &ddl);
    let mut diagram_us = Vec::new();
    let mut rows_us = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        let diagram = q.diagram(&p, &c, "", &QueryCancel::new()).unwrap();
        diagram_us.push(start.elapsed().as_micros());
        assert_eq!(diagram.len(), 101);
        assert_eq!(diagram["Parent"].inbound.len(), 100);
        for i in 0..100 {
            let table = &diagram[&format!("t{i}")];
            assert_eq!((table.fields.len(), table.outbound.len()), (24, 3));
        }
        let start = Instant::now();
        let result = q.execute(&p, &c, "WITH RECURSIVE x(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM x WHERE n<10000) SELECT n,'sample',n*2,NULL FROM x", 10000).unwrap();
        rows_us.push(start.elapsed().as_micros());
        assert_eq!(result.rows.len(), 10000);
        assert!(!result.truncated);
    }
    println!(
        "{}",
        serde_json::json!({"mode":"catalog","diagram_us":diagram_us,"rows_us":rows_us})
    );
}
