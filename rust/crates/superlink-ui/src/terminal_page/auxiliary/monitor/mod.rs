use super::*;
mod actions;
mod controls;
mod cpu_view;
mod menu;
mod overview;
mod presentation;
mod rows;
mod summary;
mod trend;
mod trend_model;
mod views;
mod widgets;
use presentation::{partition_percent, platform_caption};
use std::collections::VecDeque;
use std::time::Instant;
#[derive(Clone)]
pub(super) struct Sample {
    pub at: Instant,
    pub cpu: f64,
    pub down: f64,
    pub up: f64,
}
use superlink_terminal::monitor::{LargeFile, MonitorDetails, MonitorRates, ProcessMetric};

pub(in crate::terminal_page) struct State {
    view: usize,
    menu: bool,
    pub(in crate::terminal_page) paused: bool,
    pub(in crate::terminal_page) interval: u64,
    rates: MonitorRates,
    previous: Option<MonitorDetails>,
    history: VecDeque<Sample>,
    paths: Entity<SqlEditor>,
    minimum: u64,
    count: usize,
    files: Vec<LargeFile>,
    confirm: Option<ProcessMetric>,
    busy: bool,
    pub cancel: CancelToken,
    job: u64,
    notice: String,
}
impl State {
    pub fn new(cx: &mut Context<TerminalPage>) -> Self {
        let paths = cx.new(SqlEditor::new);
        paths.update(cx, |e, cx| e.set_text("/home /var /opt", cx));
        Self {
            view: 0,
            menu: false,
            paused: false,
            interval: 3,
            rates: Default::default(),
            previous: None,
            history: VecDeque::new(),
            paths,
            minimum: 100 << 20,
            count: 20,
            files: Vec::new(),
            confirm: None,
            busy: false,
            cancel: CancelToken::new(),
            job: 0,
            notice: String::new(),
        }
    }
    pub fn reset(&mut self) {
        self.cancel.cancel();
        self.cancel = CancelToken::new();
        self.job = self.job.wrapping_add(1);
        self.previous = None;
        self.rates = Default::default();
        self.history.clear();
        self.files.clear();
        self.confirm = None;
        self.busy = false;
        self.notice.clear();
    }
    pub fn update(&mut self, metrics: &Metrics, local_rates: Option<MonitorRates>) {
        self.rates = local_rates.unwrap_or_else(|| {
            self.previous
                .as_ref()
                .map(|previous| superlink_terminal::monitor::rates(previous, &metrics.details))
                .unwrap_or_default()
        });
        self.previous = Some(metrics.details.clone());
        if self.rates.ready {
            let (down, up) = host_totals(&self.rates);
            let at = metrics.details.sampled.unwrap_or_else(Instant::now);
            append_sample(
                &mut self.history,
                Sample {
                    at,
                    cpu: cpu_total(&self.rates),
                    down,
                    up,
                },
            );
        }
    }
}
fn append_sample(history: &mut VecDeque<Sample>, sample: Sample) {
    let at = sample.at;
    history.push_back(sample);
    while history.len() > 60
        || history
            .front()
            .is_some_and(|p| at.saturating_duration_since(p.at).as_secs_f64() > 60.)
    {
        history.pop_front();
    }
}
fn cpu_total(rates: &MonitorRates) -> f64 {
    rates
        .cpus
        .iter()
        .find(|c| c.name == "cpu")
        .map(|c| c.used)
        .unwrap_or_else(|| {
            rates.cpus.iter().map(|c| c.used).sum::<f64>() / rates.cpus.len().max(1) as f64
        })
}
fn cpu_core_count(metrics: &Metrics, rates: &MonitorRates) -> Option<usize> {
    // Remote counters are available before rate deltas; local sysinfo hosts
    // expose their cores only through rates. Neither includes the aggregate.
    let sampled = metrics
        .details
        .cpus
        .iter()
        .filter(|c| c.name != "cpu")
        .count();
    let count = if sampled > 0 {
        sampled
    } else {
        rates.cpus.iter().filter(|c| c.name != "cpu").count()
    };
    (count > 0).then_some(count)
}
fn cpu_caption(metrics: &Metrics, rates: &MonitorRates) -> String {
    if let Some(cpu) = rates.cpus.iter().find(|c| rates.ready && c.name == "cpu") {
        return format!("User: {:.1}% / Sys: {:.1}%", cpu.user, cpu.system);
    }
    let cores = cpu_core_count(metrics, rates)
        .map(|count| format!("{count} 核"))
        .unwrap_or_else(|| "核数未知".into());
    // /proc/loadavg ends with runnable/total tasks and the latest PID.
    // Only the first three fields are load averages.
    let load = metrics
        .load
        .split_whitespace()
        .take(3)
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "{cores} / 负载 {}",
        if load.is_empty() { "—" } else { &load }
    )
}
fn host_totals(rates: &MonitorRates) -> (f64, f64) {
    rates
        .networks
        .iter()
        .filter(|n| host_interface(&n.name))
        .fold((0., 0.), |(down, up), n| (down + n.received, up + n.sent))
}
fn host_interface(name: &str) -> bool {
    !["lo", "docker", "veth", "br-", "virbr", "vmnet"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}
#[cfg(test)]
mod tests {
    use super::*;
    use superlink_terminal::monitor::{parse_details, rates::CpuRate};

    #[test]
    fn first_remote_sample_shows_cores_and_only_load_averages() {
        let metrics = Metrics {
            load: "0.05 0.10 0.16 2/404 31206".into(),
            details: parse_details(
                "@CPU\ncpu 100 0 50 800 25 0 25 0\ncpu0 50 0 25 400 12 0 13 0\ncpu1 50 0 25 400 13 0 12 0\n",
                "",
            ),
            ..Default::default()
        };
        let rates = MonitorRates::default();
        assert!(!rates.ready);
        assert_eq!(cpu_core_count(&metrics, &rates), Some(2));
        assert_eq!(cpu_caption(&metrics, &rates), "2 核 / 负载 0.05 0.10 0.16");
    }

    #[test]
    fn sampled_core_count_is_independent_of_available_rate_deltas() {
        let metrics = Metrics {
            details: parse_details(
                "@CPU\ncpu 100 0 50 800 25 0 25 0\ncpu0 50 0 25 400 12 0 13 0\ncpu1 50 0 25 400 13 0 12 0\n",
                "",
            ),
            ..Default::default()
        };
        // A newly online core may not have a previous counter for a delta yet.
        let rates = MonitorRates {
            ready: true,
            cpus: vec![
                CpuRate {
                    name: "cpu".into(),
                    user: 12.5,
                    system: 3.0,
                    ..Default::default()
                },
                CpuRate {
                    name: "cpu0".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert_eq!(cpu_core_count(&metrics, &rates), Some(2));
        assert_eq!(cpu_caption(&metrics, &rates), "User: 12.5% / Sys: 3.0%");
    }

    #[test]
    fn local_first_sample_uses_sysinfo_core_list() {
        let metrics = Metrics {
            load: "1.25 0.50 0.25".into(),
            ..Default::default()
        };
        let rates = MonitorRates {
            cpus: vec![
                CpuRate {
                    name: "cpu0".into(),
                    ..Default::default()
                },
                CpuRate {
                    name: "cpu1".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert_eq!(cpu_core_count(&metrics, &rates), Some(2));
        assert_eq!(cpu_caption(&metrics, &rates), "2 核 / 负载 1.25 0.50 0.25");
    }

    #[test]
    fn missing_cpu_information_is_not_reported_as_zero_cores() {
        let metrics = Metrics::default();
        let rates = MonitorRates {
            cpus: vec![CpuRate {
                name: "cpu".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(cpu_core_count(&metrics, &rates), None);
        assert_eq!(cpu_caption(&metrics, &rates), "核数未知 / 负载 —");
    }

    #[test]
    fn local_cores_average_and_remote_aggregate_is_not_double_counted() {
        let mut r = MonitorRates {
            cpus: vec![
                superlink_terminal::monitor::rates::CpuRate {
                    name: "cpu0".into(),
                    used: 20.,
                    ..Default::default()
                },
                superlink_terminal::monitor::rates::CpuRate {
                    name: "cpu1".into(),
                    used: 40.,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert_eq!(cpu_total(&r), 30.);
        r.cpus.push(superlink_terminal::monitor::rates::CpuRate {
            name: "cpu".into(),
            used: 25.,
            ..Default::default()
        });
        assert_eq!(cpu_total(&r), 25.);
        assert!(!host_interface("veth123"));
        assert!(host_interface("eth0"));
    }
    #[test]
    fn history_is_bounded_by_elapsed_time_when_remote_probes_are_slow() {
        let mut history = VecDeque::new();
        let start = Instant::now();
        for n in 0..100 {
            append_sample(
                &mut history,
                Sample {
                    at: start + Duration::from_secs(n * 10),
                    cpu: 1.,
                    down: 2.,
                    up: 3.,
                },
            );
        }
        assert_eq!(history.len(), 7);
        assert_eq!(
            history
                .back()
                .unwrap()
                .at
                .duration_since(history.front().unwrap().at)
                .as_secs(),
            60
        );
    }
}
