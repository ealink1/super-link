//! Opt-in acceptance runner. Only use the disposable fixtures created by tools/database_acceptance.py.
mod beta;
mod engines;
mod enterprise;
mod retail;
mod server;
mod soak;
mod tunnel;
use std::{
    env,
    sync::Arc,
    time::{Duration, Instant},
};
use superlink_app::{
    Credentials, QueryCancel, QueryService,
    manual::{ACTION, Manual},
};
use superlink_domain::{ConnectionConfig, Execution, Profile, ResultSet};

fn sqlite(path: &std::path::Path) -> Profile {
    Profile {
        id: "sqlite".into(),
        revision: 1,
        config: ConnectionConfig {
            kind: "sqlite".into(),
            database: path.to_string_lossy().into_owned(),
            query_timeout: 15,
            ..Default::default()
        },
        ..Default::default()
    }
}
fn sql(q: &QueryService, p: &Profile, c: &Credentials, text: &str) -> ResultSet {
    q.execute(p, c, text, 100).expect("fixture query")
}
fn tx(q: &Arc<QueryService>, p: &Profile, c: Credentials) -> Manual {
    Manual::open(
        q.clone(),
        p.clone(),
        c,
        String::new(),
        String::new(),
        QueryCancel::new(),
    )
    .expect("open session")
}
fn request(text: &str) -> Execution {
    Execution {
        action: ACTION.into(),
        text: text.into(),
        write: true,
        revision: 1,
        max_rows: 8,
        ..Default::default()
    }
}

fn main() {
    let q = Arc::new(QueryService::new(superlink_app::drivers_dir()));
    match env::args().nth(1).as_deref() {
        Some("server-network") => server::network::run(&q),
        Some("server-reuse") => server::reuse::run(&q, &env::args().nth(2).unwrap()),
        Some("server-display") => server::display(&q),
        Some("server") => server::check(&q),
        Some("enterprise") => enterprise::run(&q),
        Some("workspace") => beta::workspace(&q),
        Some("scale") => beta::scale(&q),
        Some("suspend") => beta::suspend(&q),
        Some("engine") => engines::run(&q),
        Some("tunnel") => tunnel::run(&q),
        Some("retail") => retail::local(&q),
        Some("profile") => soak::profile(&q, &env::args().nth(2).unwrap()),
        Some("soak") => soak::run(&q, env::args().nth(2).unwrap().parse().unwrap()),
        _ => panic!("expected workload"),
    }
}
