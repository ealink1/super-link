use super::*;

pub(super) fn run(q: &QueryService) {
    let dir = tempfile::tempdir().unwrap();
    let p = sqlite(&dir.path().join("reads.db"));
    let c = Credentials::default();
    let run = |s: &str| sql(q, &p, &c, s);
    run("CREATE TABLE root(id INTEGER PRIMARY KEY); INSERT INTO root VALUES(1)");
    let start = Instant::now();
    for _ in 0..300 {
        assert_eq!(run("SELECT id FROM root").rows.len(), 1);
    }
    let reads = start.elapsed().as_micros();
    let fields = (0..20)
        .map(|i| format!("f{i} TEXT"))
        .collect::<Vec<_>>()
        .join(",");
    let mut ddl = "BEGIN;".to_string();
    for i in 0..100 {
        ddl.push_str(&format!(
            "CREATE TABLE t{i}(id INTEGER PRIMARY KEY, a REFERENCES root(id), {fields});"
        ));
    }
    ddl.push_str("COMMIT;");
    run(&ddl);
    let graph = || q.diagram(&p, &c, "", &QueryCancel::new()).unwrap();
    let start = Instant::now();
    assert_eq!(graph()["root"].inbound.len(), 100);
    let cold = start.elapsed().as_micros();
    let start = Instant::now();
    for _ in 0..12 {
        assert_eq!(graph().len(), 101);
    }
    let warm = start.elapsed().as_micros();
    let mut changed = 0;
    for i in 0..5 {
        run(&format!("ALTER TABLE t{i} ADD COLUMN extra TEXT"));
        let start = Instant::now();
        let map = graph();
        changed += start.elapsed().as_micros();
        assert_eq!(map[&format!("t{i}")].fields.len(), 23);
        assert_eq!(map["root"].inbound.len(), 100);
    }
    let req = Execution { text: "WITH RECURSIVE x(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM x WHERE n<50000) SELECT n, 'test', n*2 FROM x".into(), max_rows:50000,..Default::default() };
    let start = Instant::now();
    let mut received = Vec::new();
    let mut first = None;
    let mut result = q
        .execute_progress(&p, &c, &req, &QueryCancel::new(), |mut chunk| {
            first.get_or_insert_with(|| start.elapsed().as_micros());
            received.append(&mut chunk.rows);
            true
        })
        .unwrap()
        .pop()
        .unwrap();
    let first = first.expect("expected incremental delivery");
    received.append(&mut result.rows);
    result.rows = received;
    let total = start.elapsed().as_micros();
    assert_eq!(result.rows.len(), 50000);
    assert!(!result.truncated);
    for (i, row) in result.rows.drain(..).enumerate() {
        assert_eq!(row[0], i + 1);
    }
    println!(
        "{}",
        serde_json::json!({"reads_us":reads,"cold_us":cold,"warm_us":warm,"changed_us":changed,"first_us":first,"total_us":total})
    );
}
