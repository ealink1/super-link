//! The worker stays alive across sleep. Never retry an ambiguous commit.
use super::*;
use std::time::SystemTime;

#[derive(Default)]
struct Ledger {
    durable: i64,
    pending_commit: bool,
}

impl Ledger {
    fn verify(&mut self, value: &serde_json::Value) {
        if self.pending_commit && *value == self.durable + 1 {
            self.durable += 1;
        }
        assert!(*value == self.durable, "ledger mismatch");
        self.pending_commit = false;
    }
}

struct Load<'a> {
    q: &'a Arc<QueryService>,
    p: Profile,
    c: Credentials,
}

impl Load<'_> {
    fn open(&self) -> Result<Manual, &'static str> {
        Manual::open(
            self.q.clone(),
            self.p.clone(),
            self.c.clone(),
            String::new(),
            String::new(),
            QueryCancel::new(),
        )
        .map_err(|_| "open")
    }

    fn verify(&self, ledger: &mut Ledger) -> Result<(), &'static str> {
        let rows = self
            .q
            .execute(&self.p, &self.c, "SELECT balance FROM ledger", 2)
            .map_err(|_| "readback")?;
        assert!(rows.rows.len() == 1);
        ledger.verify(&rows.rows[0][0]);
        Ok(())
    }

    fn cycle(
        &self,
        ledger: &mut Ledger,
        cycles: u64,
        mut mark: impl FnMut(usize),
    ) -> Result<(), &'static str> {
        let session = self.open()?;
        mark(0);
        session
            .execute(request("UPDATE ledger SET balance=balance+1 WHERE id=1"))
            .map_err(|_| "update")?;
        mark(1);
        self.verify(ledger)?;
        mark(2);
        let finish = session.cancel.clone();
        match cycles % 4 {
            0 => {
                ledger.pending_commit = true;
                session.end(true).map_err(|_| "commit")?;
                ledger.durable += 1;
                ledger.pending_commit = false;
            }
            1 => {
                session.end(false).map_err(|_| "rollback")?;
            }
            2 => drop(session),
            _ => assert!(
                session
                    .execute(request("INSERT INTO ledger VALUES(1,0)"))
                    .is_err()
            ),
        }
        assert!(finish.wait_finished(Duration::from_secs(3)));
        mark(3);
        self.verify(ledger)?;
        mark(4);
        let sample = self
            .q
            .sample(&self.p, &self.c, &QueryCancel::new())
            .map_err(|_| "sample")?;
        assert_eq!(sample.metrics.len(), 3);
        mark(5);
        let diagram = self
            .q
            .diagram(&self.p, &self.c, "", &QueryCancel::new())
            .map_err(|_| "diagram")?;
        assert!(diagram.contains_key("ledger"));
        mark(6);
        if cycles.is_multiple_of(50) {
            let session = self.open()?;
            let stop = session.cancel.clone();
            let join = std::thread::spawn(move || {
                session.execute(request("SELECT sum(a.value*b.value) FROM (WITH RECURSIVE n(value) AS (VALUES(1) UNION ALL SELECT value+1 FROM n WHERE value<50000) SELECT * FROM n) a CROSS JOIN (WITH RECURSIVE n(value) AS (VALUES(1) UNION ALL SELECT value+1 FROM n WHERE value<50000) SELECT * FROM n) b"))
            });
            std::thread::sleep(Duration::from_millis(15));
            stop.cancel();
            assert!(stop.wait_finished(Duration::from_secs(3)));
            assert!(join.join().unwrap().is_err());
        }
        mark(7);
        Ok(())
    }
}

mod profile;
pub use profile::profile;

// Keep only interval totals. Stage order matches Load::cycle and the short profile.
const STAGES: [&str; 8] = [
    "open",
    "update",
    "read_before",
    "finish",
    "read_after",
    "metrics",
    "diagram",
    "cancel",
];

#[derive(Default)]
struct StageTimes([Duration; STAGES.len()]);

impl StageTimes {
    fn recorder(&mut self, mut last: Instant) -> impl FnMut(usize) + '_ {
        move |index| {
            let now = Instant::now();
            self.0[index] += now - last;
            last = now;
        }
    }

    fn micros(&self) -> [u64; STAGES.len()] {
        self.0.map(|d| d.as_micros() as u64)
    }
}

pub fn run(q: &Arc<QueryService>, seconds: u64) {
    std::panic::set_hook(Box::new(|info| {
        if let Some(loc) = info.location() {
            println!("failed line={}", loc.line());
        }
    }));
    let dir = tempfile::tempdir().unwrap();
    let load = Load {
        q,
        p: sqlite(&dir.path().join("workload.db")),
        c: Credentials::default(),
    };
    let run = |s| sql(q, &load.p, &load.c, s);
    run("CREATE TABLE ledger(id INTEGER PRIMARY KEY, balance INTEGER NOT NULL)");
    run("INSERT INTO ledger VALUES (1,0)");
    let idle = load.open().unwrap();
    let start = Instant::now();
    let mut cycles = 0;
    let mut ledger = Ledger::default();
    let mut next = 30;
    let mut work = Duration::ZERO;
    let mut sleep = Duration::ZERO;
    let mut sleeps = 0_u64;
    let mut stages = StageTimes::default();
    while start.elapsed() < Duration::from_secs(seconds) {
        let active = Instant::now();
        let wall = SystemTime::now();
        let result = load.cycle(&mut ledger, cycles, stages.recorder(active));
        let gap = wall
            .elapsed()
            .unwrap_or_default()
            .saturating_sub(active.elapsed());
        if let Err(stage) = result
            && gap < Duration::from_secs(5)
        {
            println!("failed stage={}", stage);
            panic!("unexpected operation failure");
        }
        if gap >= Duration::from_secs(5) {
            // Only an interrupted COMMIT may change the last confirmed value.
            // Read through a fresh connection before issuing any new write.
            println!(
                "suspend seconds={} stage={}",
                gap.as_secs(),
                result.err().unwrap_or("ok")
            );
            load.verify(&mut ledger).unwrap();
        }
        work += active.elapsed();
        cycles += 1;
        let elapsed = start.elapsed().as_secs();
        if elapsed >= next {
            println!(
                "elapsed={elapsed}s cycles={cycles} idle_live={} work_us={} sleep_us={} sleeps={sleeps} stages_us={}",
                idle.live(),
                work.as_micros(),
                sleep.as_micros(),
                serde_json::to_string(&stages.micros()).unwrap()
            );
            stages = StageTimes::default();
            next = elapsed + 30;
            work = Duration::ZERO;
            sleep = Duration::ZERO;
            sleeps = 0;
        }
        if elapsed >= 183 {
            assert!(!idle.live());
        }
        // Measure actual pacing, including scheduler wake-up delays, separately
        // from the transaction, readback, cancellation and metadata work.
        let paused = Instant::now();
        std::thread::sleep(Duration::from_millis(75));
        sleep += paused.elapsed();
        sleeps += 1;
    }
    drop(idle);
    load.verify(&mut ledger).unwrap();
    assert!(run("PRAGMA integrity_check").rows[0][0] == "ok");
    println!(
        "soak passed: cycles={cycles} elapsed={}s",
        start.elapsed().as_secs()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stage_costs_accumulate_in_wire_order_and_reset_each_interval() {
        let mut stages = StageTimes::default();
        for _ in 0..2 {
            stages.recorder(Instant::now() - Duration::from_millis(1))(3);
        }
        let totals = stages.micros();
        assert_eq!(STAGES[3], "finish");
        assert!(totals[3] >= 2000);
        assert_eq!(totals.iter().sum::<u64>(), totals[3]);
        assert_eq!(
            serde_json::to_string(&StageTimes::default().micros()).unwrap(),
            "[0,0,0,0,0,0,0,0]"
        );
    }

    #[test]
    fn uncertain_commit_accepts_only_the_original_or_single_increment() {
        for actual in [3, 4] {
            let mut ledger = Ledger {
                durable: 3,
                pending_commit: true,
            };
            ledger.verify(&actual.into());
            assert_eq!(ledger.durable, actual);
            assert!(!ledger.pending_commit);
        }
    }

    #[test]
    #[should_panic(expected = "ledger mismatch")]
    fn replayed_commit_is_never_accepted_after_wake() {
        let mut ledger = Ledger {
            durable: 3,
            pending_commit: true,
        };
        ledger.verify(&5.into());
    }

    #[test]
    #[should_panic(expected = "ledger mismatch")]
    fn rollback_cannot_advance_the_ledger_after_wake() {
        Ledger::default().verify(&1.into());
    }
}
