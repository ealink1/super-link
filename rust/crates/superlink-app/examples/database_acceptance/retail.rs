use super::*;
use superlink_app::full_sync::{Endpoint, Phase};
use superlink_sql::{ColumnDefinition, Object, TableInfo};

pub fn source() -> Profile {
    let path = std::path::PathBuf::from(env::var_os("SUPERLINK_QA_RETAIL").unwrap());
    assert!(path.is_file());
    sqlite(&path)
}

pub fn endpoint(q: &QueryService, p: &Profile, c: &Credentials, name: &str) -> Endpoint {
    let columns = q
        .structure(p, c, &p.config.database, name)
        .expect("read database schema")
        .columns;
    assert!(!columns.is_empty());
    let columns = columns
        .into_iter()
        .map(|col| ColumnDefinition {
            name: col.name,
            data_type: col.data_type,
            key: if col.primary_key { "PRI" } else { "" }.into(),
            nullable: if col.nullable { "YES" } else { "NO" }.into(),
            extra: col.extra,
            ..Default::default()
        })
        .collect();
    Endpoint {
        profile: p.clone(),
        credentials: c.clone(),
        object: Object {
            name: name.into(),
            kind: "table".into(),
            ..Default::default()
        },
        info: TableInfo {
            columns,
            ..Default::default()
        },
    }
}

pub fn transfer(
    q: &QueryService,
    source: (&Profile, &Credentials, &str),
    target: (&Profile, &Credentials, &str),
    count: usize,
) {
    let start = Instant::now();
    let sync = |approved| {
        q.full_sync(
            endpoint(q, source.0, source.1, source.2),
            endpoint(q, target.0, target.1, target.2),
            approved,
            &QueryCancel::new(),
            |n, phase| {
                if n % 65536 == 0 {
                    println!(
                        "{} {:?} elapsed={}s",
                        n,
                        match phase {
                            Phase::Write => "write",
                            Phase::Verify => "verify",
                            Phase::Preview => "preview",
                        },
                        start.elapsed().as_secs()
                    )
                }
            },
        )
        .expect("full sync")
    };
    let report = sync(None);
    assert_eq!((report.scanned, report.inserted), (count, count));
    sync(Some(&report));
    let check = sync(None);
    assert_eq!(
        (check.scanned, check.inserted, check.updated),
        (count, 0, 0)
    );
    println!(
        "{} to {} verified, rows={count} elapsed={:?}",
        source.0.sql_dialect(),
        target.0.sql_dialect(),
        start.elapsed()
    );
}
pub const SCHEMA: &str = "(id INTEGER PRIMARY KEY,invoice TEXT,sku TEXT,description TEXT,quantity INTEGER,ordered_at TEXT,price_units INTEGER,customer INTEGER,country TEXT)";
pub fn local(q: &QueryService) {
    let dir = tempfile::tempdir().unwrap();
    let src = source();
    let mut dst = sqlite(&dir.path().join("target.db"));
    dst.id = "target".into();
    let c = Credentials::default();
    sql(q, &dst, &c, &format!("CREATE TABLE retail {SCHEMA}"));
    transfer(q, (&src, &c, "retail"), (&dst, &c, "retail"), 541909);
    let query = "SELECT country,COUNT(*),SUM(quantity*price_units),COUNT(customer),SUM(CASE WHEN quantity<0 THEN 1 ELSE 0 END) FROM retail GROUP BY country ORDER BY country";
    let expected = sql(q, &src, &c, query);
    assert!(!expected.truncated && !expected.rows.is_empty());
    assert!(expected.rows == sql(q, &dst, &c, query).rows);
    assert!(sql(q, &dst, &c, "PRAGMA integrity_check").rows[0][0] == "ok");
    println!("retail aggregate checks and integrity passed");
}
