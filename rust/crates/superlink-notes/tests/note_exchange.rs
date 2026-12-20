//! Public synthetic interoperability fixture. Never use user data here.
use std::{path::Path, sync::Arc};
use superlink_domain::{Note, NoteGroup, Notebook};
use superlink_infra::{LocalVault, Store};
use superlink_notes::NotebookService;

fn fixture() -> Notebook {
    Notebook {
        groups: vec![NoteGroup {
            id: "组".into(),
            name: "测试/交换".into(),
        }],
        notes: (0..3)
            .map(|i| Note {
                id: format!("id-{i}"),
                group_id: "组".into(),
                title: format!("跨平台 {i}"),
                tags: "é,e\u{301},🐚".into(),
                pinned: i == 0,
                deleted: i == 2,
                starred: i == 1,
                body: match i {
                    0 => "# SuperLink\r\n\n中文🚀\t\r\n".repeat(4096),
                    1 => "A".repeat(superlink_domain::note::MAX_NOTE_BODY),
                    _ => "回收站\n".into(),
                },
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}
fn open(dir: &Path) -> NotebookService {
    NotebookService::new(
        Arc::new(Store::open(dir.join("工作区.db")).unwrap()),
        Arc::new(LocalVault::new(dir)),
    )
}

#[test]
fn native_portable_exchange() {
    let root = tempfile::tempdir().unwrap();
    let pass = format!("SuperLink-{}-🚀-e\u{301}", "公开验收");
    let data = fixture();
    let source = open(root.path());
    let output = std::env::var_os("SL_NOTE_EXPORT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.path().join("备份 测试.slnotes"));
    source
        .portable_backup(&output, data.clone(), &pass)
        .unwrap();
    let mut paths = vec![output];
    if let Some(folder) = std::env::var_os("SL_NOTE_IMPORT") {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|ext| ext == "slnotes") {
                paths.push(path);
            }
        }
        let expected: usize = std::env::var("SL_NOTE_COUNT").unwrap().parse().unwrap();
        assert_eq!(paths.len(), expected + 1);
    }
    for path in paths {
        let dest = tempfile::tempdir().unwrap();
        let target = open(dest.path());
        let recovered = target.open_portable(&path, &pass).unwrap();
        assert!(recovered == data);
        target.restore_revision(&recovered).unwrap();
        drop(target);
        let loaded = open(dest.path()).load().unwrap();
        assert!(loaded.notes == data.notes && loaded.groups == data.groups);
    }
}
