//! cargo run --locked -p superlink-ui --features note-check --example note_check
use gpui::{AppContext, Application, Bounds, WindowBounds, WindowOptions, px, size};
use std::{sync::Arc, time::Duration};
use superlink_app::NotebookService;
use superlink_domain::{Note, Notebook};
use superlink_infra::{LocalVault, Store};
use superlink_ui::{NotePage, Theme, icons};
fn main() {
    if !std::env::args().any(|s| s == "--worker") {
        let root = tempfile::tempdir().unwrap();
        let run = |mode: &str| {
            std::process::Command::new(std::env::current_exe().unwrap())
                .arg("--worker")
                .arg(mode)
                .env("SL_NOTE_CHECK", root.path())
                .env("TMPDIR", root.path())
                .env("TMP", root.path())
                .env("TEMP", root.path())
                .status()
                .unwrap()
        };
        assert_eq!(run("--interrupt").code(), Some(73));
        assert!(run("--reopen").success());
        assert!(run("--resume").success());
        let status = run("--page-resume");
        root.close().unwrap();
        assert!(status.success(), "native Note check failed");
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(55));
        std::process::exit(2);
    });
    let root = std::path::PathBuf::from(std::env::var_os("SL_NOTE_CHECK").unwrap());
    let service = Arc::new(NotebookService::new(
        Arc::new(Store::open(root.join("test.db")).unwrap()),
        Arc::new(LocalVault::new(&root)),
    ));
    if std::env::args().any(|s| s == "--interrupt") {
        assert!(service.load().unwrap().notes.is_empty());
        let mut book = Notebook {
            notes: (0..if std::env::var_os("SL_NOTE_SCALE").is_some() {
                10000
            } else {
                300
            })
                .map(|i| Note {
                    id: i.to_string(),
                    title: format!("Note {i}"),
                    tags: "文档, 项目".into(),
                    body: if i == 2 {
                        "x".repeat(superlink_domain::note::MAX_NOTE_BODY)
                    } else if i == 299 {
                        "only-last".into()
                    } else {
                        "previous".into()
                    },
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        book.revision = service.save_revision(&book).unwrap();
        book.notes[0].body = "# 草稿\n\n- [ ] 草稿\n\n```sql\nselect 42\n```\n".into();
        book.notes[0].body.push_str(&"滚动验证\n\n".repeat(120));
        service.checkpoint(&book).unwrap();
        // Terminate with live handles, bypassing normal quit/save and all Drop hooks.
        std::process::exit(73);
    }
    Application::new()
        .with_assets(icons::Assets::discover())
        .run(move |cx| {
            let h = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                            None,
                            size(px(920.), px(720.)),
                            cx,
                        ))),
                        ..Default::default()
                    },
                    |_, cx| cx.new(|cx| NotePage::new(service.clone(), Theme::light(), cx)),
                )
                .unwrap();
            let page = h.entity(cx).unwrap();
            cx.spawn(async move |cx| {
                let steps = if std::env::args().any(|s| s == "--page-resume") {
                    32..40
                } else if std::env::args().any(|s| s == "--resume") {
                    21..32
                } else {
                    0..21
                };
                for step in steps {
                    while !page.update(cx, |p, cx| p.check_step(step, cx)).unwrap() {
                        cx.background_executor()
                            .timer(Duration::from_millis(15))
                            .await;
                    }
                    let start = std::time::Instant::now();
                    cx.update_window(h.into(), |_, window, cx| {
                        window.refresh();
                        window.draw(cx).clear();
                    })
                    .unwrap();
                    eprintln!("Note native step {step} passed, draw {:?}", start.elapsed());
                }
                page.update(cx, |p, cx| p.check_quit(cx))
                    .unwrap()
                    .await
                    .unwrap();
                cx.update(|cx| cx.quit()).unwrap();
            })
            .detach();
        });
}
