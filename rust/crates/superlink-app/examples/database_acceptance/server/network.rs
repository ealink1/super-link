//! Fixed-size loopback controls. The parent owns the link emulator and
//! disposable databases. Only timings and control messages leave this runner.
use super::*;
use serde_json::json;
use std::io::{self, Write};

fn link(mode: &str) {
    println!("{mode}");
    io::stdout().flush().unwrap();
    let mut ack = String::new();
    io::stdin().read_line(&mut ack).unwrap();
    assert!(ack.trim() == "ok");
}
fn timed<T>(f: impl FnOnce() -> T) -> (u128, T) {
    let start = Instant::now();
    let value = f();
    (start.elapsed().as_micros(), value)
}

fn startup(q: &QueryService, p: &Profile, c: &Credentials) -> serde_json::Value {
    let (verify, path) = timed(|| q.agent_path("postgres").expect("verified driver"));
    let (launch, mut agent) =
        timed(|| superlink_drivers::DriverSession::open(path, "postgres").unwrap());
    let (connect, ()) = timed(|| {
        agent.connect(&c.apply(&p.config)).unwrap();
        assert!(agent.open_sql_session().unwrap())
    });
    let (probe, ()) = timed(|| {
        agent.reader_transition(true).unwrap();
        assert!(agent.query("SELECT 1", &[], 1).unwrap().rows[0][0] == 1);
        agent.reader_transition(false).unwrap();
    });
    json!({"verify":verify,"launch":launch,"connect":connect,"probe":probe})
}

pub fn run(q: &QueryService) {
    let (direct, c) = fixture();
    let mut p = direct.clone();
    p.config.port = env::var("SUPERLINK_QA_LINK_PORT").unwrap().parse().unwrap();
    let pg = p.config.kind == "postgres";
    let id_sql = if pg {
        "SELECT pg_backend_pid()"
    } else {
        "SELECT CONNECTION_ID()"
    };
    let bound = !pg && env::var_os("SUPERLINK_QA_BOUND").is_some();
    let run_read = |p: &Profile| {
        if bound {
            let req = Execution {
                text: "SELECT CONNECTION_ID() WHERE ? = 7".into(),
                args: vec![json!(7)],
                max_rows: 1,
                ..Default::default()
            };
            q.execute_request(p, &c, &req, &QueryCancel::new())
                .map(|mut sets| sets.remove(0))
        } else {
            q.execute(p, &c, id_sql, 1)
        }
    };
    let id = |p: &Profile| run_read(p).unwrap().rows[0][0].as_i64().unwrap();
    let child = if pg { "public.sl_t0" } else { "sl_t0" };
    let parent = if pg { "public.sl_parent" } else { "sl_parent" };
    let graph = || q.diagram(&p, &c, "slqa", &QueryCancel::new()).unwrap();
    let external = QueryService::new(superlink_app::drivers_dir());
    let ddl = |s: &str| {
        sql(&external, &direct, &c, s);
    };
    let mut results = json!({});
    if pg {
        results["startup"] = startup(q, &p, &c);
    }
    let (cold, mut previous) = timed(graph);
    assert_eq!(previous[parent].inbound.len(), 48);
    results["cold"] = json!(cold);
    let first = id(&p);
    // Profiles without an id always open one-shot sessions and read
    // the full catalog. Run those controls after each timed series.
    let mut fresh = p.clone();
    fresh.id.clear();
    for (i, mode) in ["local", "delay", "weak"].iter().enumerate() {
        link(mode);
        let mut reads = Vec::new();
        let mut warm = Vec::new();
        for _ in 0..3 {
            let (t, current) = timed(|| id(&p));
            assert!(current == first, "lease not reused");
            reads.push(t);
            let (t, current) = timed(graph);
            assert!(
                Arc::ptr_eq(&previous, &current),
                "unchanged catalog reloaded"
            );
            warm.push(t);
        }
        ddl(if i % 2 == 0 {
            "ALTER TABLE sl_t0 ADD COLUMN sl_net INTEGER"
        } else {
            "ALTER TABLE sl_t0 DROP COLUMN sl_net"
        });
        let (change, current) = timed(graph);
        assert_eq!(current[child].fields.len(), 23 - i % 2);
        assert_eq!(current[parent].inbound.len(), 48);
        // Sample different offsets in the jitter cycle for fresh handshakes.
        let mut once = Vec::new();
        for _ in 0..4 {
            let (t, other) = timed(|| id(&fresh));
            assert!(other != first, "one-shot control reused a session");
            once.push(t);
        }
        let (full, reference) =
            timed(|| q.diagram(&fresh, &c, "slqa", &QueryCancel::new()).unwrap());
        assert!(current == reference, "incremental/full catalog mismatch");
        previous = current;
        results[*mode] = json!({"read":reads,"warm":warm,"change":change,"once":once,"full":full});
    }
    ddl("ALTER TABLE sl_t0 DROP COLUMN sl_net");
    link("disconnect");
    let (read, next) = timed(|| id(&p));
    assert!(next != first, "disconnected socket survived");
    let (refresh, current) = timed(graph);
    assert_eq!(current[child].fields.len(), 22);
    assert_eq!(current[parent].inbound.len(), 48);
    results["recovery"] = json!({"read":read,"graph":refresh});
    let mut brief = p.clone();
    brief.config.query_timeout = 1;
    let before = id(&brief);
    link("stall");
    let (timeout, outcome) = timed(|| run_read(&brief));
    assert!(outcome.is_err() && (800_000..1_800_000).contains(&timeout));
    link("restore");
    let (restore, next) = timed(|| id(&brief));
    assert!(next != before, "failed lease survived");
    results["timeout"] = json!(timeout);
    results["restore"] = json!(restore);
    q.release_readers(&p.id);
    println!("{results}");
}
