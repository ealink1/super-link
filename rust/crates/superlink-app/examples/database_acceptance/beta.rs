use super::*;
use superlink_app::transfer::export_options;

pub fn scale(q: &QueryService) {
    let dir = tempfile::tempdir().unwrap();
    let mut src = sqlite(&dir.path().join("sales.db"));
    src.config.query_timeout = 900;
    let mut dst = sqlite(&dir.path().join("mirror.db"));
    dst.id = "mirror".into();
    let c = Credentials::default();
    let run = |s| sql(q, &src, &c, s);
    let start = Instant::now();
    let ddl = "CREATE TABLE sales(id INTEGER PRIMARY KEY, units INTEGER, sku TEXT)";
    run(ddl);
    run("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<10000000)
        INSERT INTO sales SELECT i,i%101-50,CASE WHEN i%11<>0 THEN printf('货品-%05d',i%50000) END FROM n");
    assert!(run("SELECT COUNT(*),SUM(id) FROM sales").rows[0] == [10000000i64, 50000005000000]);
    assert!(
        run("SELECT id FROM sales ORDER BY id LIMIT 100 OFFSET 9999999").rows[0][0] == 10000000
    );
    let page = q
        .execute(&src, &c, "SELECT * FROM sales ORDER BY id", 100000)
        .unwrap();
    assert!(page.truncated && page.rows.len() == 100000);
    drop(page);
    let wide = q
        .execute(&src, &c, "SELECT printf('%04096d',id) FROM sales", 100000)
        .unwrap();
    assert!(wide.truncated && wide.rows.len() < 8192);
    drop(wide);
    println!(
        "10M count, checksum, pagination, row and byte limits passed in {:?}",
        start.elapsed()
    );
    let out = dir.path().join("export.csv");
    let req = Execution {
        revision: 1,
        text: "SELECT id,units FROM sales ORDER BY id".into(),
        ..Default::default()
    };
    let options = || export_options(&out, "sqlite", "sales").unwrap();
    let cancel = QueryCancel::new();
    let stop = cancel.clone();
    std::fs::write(&out, b"preserve").unwrap();
    let timer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        stop.cancel()
    });
    let interrupted = q.export_query(&src, &c, &req, &out, options(), &cancel);
    timer.join().unwrap();
    assert!(interrupted.is_err() && std::fs::read(&out).unwrap() == b"preserve");
    println!("export cancellation preserved destination");
    let exported = q
        .export_query(&src, &c, &req, &out, options(), &QueryCancel::new())
        .unwrap();
    assert_eq!(exported, 10000000);
    use std::io::BufRead;
    let mut input = std::io::BufReader::new(std::fs::File::open(&out).unwrap());
    let mut line = String::new();
    input.read_line(&mut line).unwrap();
    for i in 1..=10000000 {
        line.clear();
        input.read_line(&mut line).unwrap();
        assert!(
            line.trim_end() == format!("{i},{}", i % 101 - 50),
            "CSV failed at {i}"
        );
    }
    assert!(input.fill_buf().unwrap().is_empty());
    println!("10M streamed rows verified in {:?}", start.elapsed());
    run("CREATE TABLE subset(id INTEGER PRIMARY KEY, units INTEGER, sku TEXT)");
    run("INSERT INTO subset SELECT * FROM sales WHERE id%10=0");
    sql(q, &dst, &c, ddl);
    retail::transfer(q, (&src, &c, "subset"), (&dst, &c, "sales"), 1000000);
    assert!(sql(q, &dst, &c, "PRAGMA integrity_check").rows[0][0] == "ok");
    println!("scale passed in {:?}", start.elapsed());
}

/// Seed a fresh, isolated native UI workbench. Never use the regular data root.
pub fn workspace(q: &QueryService) {
    let root = std::path::PathBuf::from(env::args_os().nth(2).expect("new absolute directory"));
    assert!(root.is_absolute());
    std::fs::create_dir(&root).expect("workspace must not exist");
    let store =
        superlink_infra::Store::open(superlink_infra::state::workspace_path(&root)).unwrap();
    for i in 0..3 {
        let mut p = sqlite(&root.join(format!("orders{i}.db")));
        p.id = uuid::Uuid::new_v4().to_string();
        p.name = format!("Beta 销售 {i}");
        p.revision = 0;
        sql(q,&p,&Credentials::default(),"CREATE TABLE customers(id INTEGER PRIMARY KEY, name TEXT);
          CREATE TABLE orders(id INTEGER PRIMARY KEY, customer INTEGER REFERENCES customers(id), total INTEGER);
          INSERT INTO customers VALUES(1,'Beta');
          WITH RECURSIVE x(n) AS(VALUES(1) UNION ALL SELECT n+1 FROM x WHERE n<10001) INSERT INTO orders SELECT n,1,n*10 FROM x");
        store.save_profile(&p).unwrap();
    }
}

/// Pause only this process with an uncommitted write, then attempt to commit.
pub fn suspend(q: &Arc<QueryService>) {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let p = sqlite(&dir.path().join("suspend.db"));
    let c = Credentials::default();
    sql(q, &p, &c, "CREATE TABLE pending(id INTEGER PRIMARY KEY)");
    let session = tx(q, &p, c.clone());
    session
        .execute(request("INSERT INTO pending VALUES(1)"))
        .unwrap();
    println!("ready");
    std::io::stdout().flush().unwrap();
    let mut resume = String::new();
    std::io::stdin().read_line(&mut resume).unwrap();
    assert_eq!(resume.trim(), "resume");
    assert!(
        session.end(true).is_err(),
        "expired transaction was committed"
    );
    assert!(session.cancel.wait_finished(Duration::from_secs(5)));
    assert!(sql(q, &p, &c, "SELECT * FROM pending").rows.is_empty());
    let fresh = tx(q, &p, c.clone());
    fresh
        .execute(request("INSERT INTO pending VALUES(2)"))
        .unwrap();
    fresh.end(true).unwrap();
    assert!(sql(q, &p, &c, "SELECT id FROM pending").rows[0][0] == 2);
    println!("suspend passed");
}
