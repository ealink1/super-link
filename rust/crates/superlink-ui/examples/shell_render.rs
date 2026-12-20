//! cargo run -p superlink-ui --features shell-bench --example shell_render
//! One real GPUI window per attached display. No user workspace or live shell.
use gpui::{
    App, AppContext, Application, Bounds, DisplayId, Entity, Window, WindowBounds, WindowOptions,
    px, size,
};
use std::{
    cell::Cell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use superlink_app::{HostService, SettingsService};
use superlink_infra::{LocalVault, Store};
use superlink_ui::{TerminalPage, Theme, icons};

const BLOCK: usize = 36;
#[derive(Default)]
struct Measurements {
    paint: Vec<u128>,
    frames: Vec<u128>,
    shaped: usize,
}

struct Run {
    page: Entity<TerminalPage>,
    index: usize,
    display: DisplayId,
    step: usize,
    last: Instant,
    remaining: Rc<Cell<usize>>,
    stats: [Measurements; 4],
}

impl Run {
    // Alternate in ABBA order, then repeat under a full-screen burst.
    fn mode(&self) -> usize {
        let block = self.step / BLOCK;
        (block / 4) * 2 + usize::from(matches!(block % 4, 1 | 2))
    }

    fn feed(&mut self, cx: &mut App) {
        let mode = self.mode();
        let count = if mode < 2 { 8 } else { 64 };
        let mut text = String::new();
        for n in 0..count {
            use std::fmt::Write;
            write!(
                text,
                "\x1b[32mOK\x1b[0m output {:05} 测试状态 0123456789 abcdefghijklmnopqrstuvwxyz\r\n",
                self.step % BLOCK * count + n
            )
            .unwrap();
        }
        self.last = Instant::now();
        self.page.update(cx, |p, cx| {
            p.benchmark_feed(text.into_bytes(), mode % 2 == 1, cx)
        });
    }

    fn next(mut self, window: &mut Window) {
        window.on_next_frame(move |window, cx| {
            if self.collect(cx) {
                if self.step == 8 * BLOCK {
                    self.report(window, cx);
                    return;
                }
                self.feed(cx);
            }
            window.refresh();
            self.next(window);
        });
    }

    fn collect(&mut self, cx: &mut App) -> bool {
        let elapsed = self.last.elapsed();
        let Some((paint, shaped)) = self.page.update(cx, |p, _| {
            p.benchmark_sample(self.step % BLOCK == BLOCK - 1)
        }) else {
            return false;
        };
        if self.step % BLOCK >= 4 {
            let mode = self.mode();
            let sample = &mut self.stats[mode];
            sample.paint.push(paint.as_micros());
            sample.frames.push(elapsed.as_micros());
            sample.shaped += shaped;
        }
        self.step += 1;
        true
    }

    fn report(mut self, window: &Window, cx: &mut App) {
        if let Some(actual) = window.display(cx) {
            assert_eq!(actual.id(), self.display);
        } else if std::env::args().any(|s| s == "--require-multiple") {
            std::process::exit(3);
        }
        assert!(window.scale_factor() > 0.);
        for (i, sample) in self.stats.iter_mut().enumerate() {
            sample.paint.sort_unstable();
            sample.frames.sort_unstable();
            let n = sample.paint.len();
            eprintln!(
                "display={} scale={} rows_in={} reuse={} frames={} shaped={} paint_us_p50={} paint_us_p95={} frame_us_p50={} frame_us_p95={}",
                self.index,
                window.scale_factor(),
                if i < 2 { 8 } else { 64 },
                i % 2,
                n,
                sample.shaped,
                sample.paint[n / 2],
                sample.paint[n * 95 / 100],
                sample.frames[n / 2],
                sample.frames[n * 95 / 100]
            );
        }
        assert!(self.stats[1].shaped < self.stats[0].shaped);
        self.remaining.set(self.remaining.get() - 1);
        if self.remaining.get() == 0 {
            cx.quit();
        }
    }
}

fn main() {
    // GPUI may terminate via process exit. The parent owns cleanup even if
    // the rendering process or display-link watchdog exits early.
    if !std::env::args().any(|s| s == "--worker") {
        let sandbox = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(std::env::args_os().skip(1))
            .arg("--worker")
            .env("TMPDIR", sandbox.path())
            .env("TMP", sandbox.path())
            .env("TEMP", sandbox.path())
            .status()
            .unwrap();
        sandbox.close().unwrap();
        assert!(status.success(), "native rendering failed: {status}");
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(45));
        eprintln!("native frame probe timed out");
        std::process::exit(2);
    });
    let temp = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(temp.path().join("bench.db")).unwrap());
    let hosts = Arc::new(HostService::new(
        store.clone(),
        Arc::new(LocalVault::new(temp.path())),
    ));
    let settings = Arc::new(SettingsService::new(store));
    Application::new()
        .with_assets(icons::Assets::discover())
        .run(move |cx| {
            let mut displays = cx.displays();
            if std::env::args().any(|s| s == "--require-multiple") && displays.len() < 2 {
                eprintln!("two active physical displays required");
                std::process::exit(3);
            }
            let direct = displays.is_empty() || std::env::args().any(|s| s == "--draw");
            eprintln!("native probe direct_draw={direct}");
            if displays.is_empty() {
                eprintln!("active display list empty, using OS primary display");
                displays.extend(cx.primary_display());
            }
            assert!(!displays.is_empty());
            let remaining = Rc::new(Cell::new(displays.len()));
            for (index, display) in displays.into_iter().enumerate() {
                let display = display.id();
                let bounds = Bounds::centered(Some(display), size(px(1024.), px(700.)), cx);
                let options = WindowOptions {
                    display_id: Some(display),
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                };
                let handle = cx
                    .open_window(options, |_, cx| {
                        cx.new(|cx| {
                            TerminalPage::new(hosts.clone(), settings.clone(), Theme::dark(), cx)
                        })
                    })
                    .unwrap();
                let page = handle.entity(cx).unwrap();
                let mut run = Run {
                    page,
                    display,
                    index,
                    step: 0,
                    last: Instant::now(),
                    remaining: remaining.clone(),
                    stats: Default::default(),
                };
                cx.defer(move |cx| {
                    cx.update_window(handle.into(), move |_, window, cx| {
                        if direct {
                            // No display link (e.g. screen asleep). Build a full native
                            // scene on the UI thread without claiming presentation time.
                            for _ in 0..8 * BLOCK {
                                run.feed(cx);
                                window.refresh();
                                window.draw(cx).clear();
                                assert!(run.collect(cx));
                            }
                            run.report(window, cx);
                        } else {
                            run.feed(cx);
                            run.next(window);
                        }
                    })
                    .unwrap();
                });
            }
            cx.activate(true);
        });
}
