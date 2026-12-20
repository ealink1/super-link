use super::*;
use std::time::Instant;
use superlink_domain::{
    Note, NoteGroup,
    note::{MAX_NOTE_BODY, MAX_NOTE_GROUPS, MAX_NOTES},
};

fn workspace() -> (tempfile::TempDir, NotebookService) {
    let root = tempfile::tempdir().unwrap();
    let svc = NotebookService::new(
        Arc::new(Store::open(root.path().join("state.db")).unwrap()),
        Arc::new(LocalVault::new(root.path())),
    );
    (root, svc)
}
fn fixture(count: usize) -> Notebook {
    let groups = count.min(MAX_NOTE_GROUPS);
    Notebook {
        groups: (0..groups)
            .map(|i| NoteGroup {
                id: format!("g{i}"),
                name: format!("测试/项目{i}"),
            })
            .collect(),
        notes: (0..count)
            .map(|i| Note {
                id: uuid::Uuid::new_v4().to_string(),
                group_id: format!("g{}", i % groups),
                title: format!("笔记{i}"),
                tags: "跨设备,数据保存".into(),
                starred: i % 5 == 0,
                pinned: i % 3 == 0,
                deleted: i % 7 == 0,
                body: format!("sample-only-{i}\n{}", "压测🙂a".repeat(105)),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}
#[test]
fn portable_crosses_keys_but_rejects_wrong_password_tampering_and_stale_restore() {
    let (dir, from) = workspace();
    let (_dest, to) = workspace();
    let path = dir.path().join("transfer.slnotes");
    let mut original = fixture(601);
    original.notes[2].body = "a".repeat(MAX_NOTE_BODY);
    let source = from.save(&original).unwrap();
    let prior = to.save(&fixture(2)).unwrap();
    let pass = uuid::Uuid::new_v4().to_string();
    assert!(
        from.portable_backup(&path, source.clone(), "short")
            .is_err()
    );
    assert!(!path.exists());
    from.portable_backup(&path, from.load_index().unwrap(), &pass)
        .unwrap();
    assert!(matches!(
        to.open_backup(&path),
        Err(NotebookError::NeedsPassword)
    ));
    assert!(
        to.open_portable(&path, &uuid::Uuid::new_v4().to_string())
            .is_err()
    );
    let mut raw = std::fs::read(&path).unwrap();
    for field in [pass.as_bytes(), b"sample-only-", "跨设备".as_bytes()] {
        assert!(!raw.windows(field.len()).any(|v| v == field));
    }
    let restored = to.open_portable(&path, &pass).unwrap();
    assert_eq!(restored.notes, source.notes);
    assert_eq!(restored.groups, source.groups);
    raw[48] ^= 1;
    std::fs::write(&path, &raw).unwrap();
    assert!(to.open_portable(&path, &pass).is_err());
    std::fs::write(&path, &raw[..31]).unwrap();
    assert!(to.open_portable(&path, &pass).is_err());
    assert_eq!(to.load().unwrap(), prior);
    let newer = to.save(&prior).unwrap();
    assert!(to.restore_revision(&restored).unwrap_err().conflict());
    assert_eq!(to.load().unwrap(), newer);
    let mut restored = restored;
    restored.revision = newer.revision;
    to.restore_revision(&restored).unwrap();
    assert_eq!(to.load().unwrap().notes, source.notes);
    assert_eq!(from.load().unwrap(), source);
}
#[test]
#[ignore = "isolated 10k-note short comparison"]
fn compare_ten_thousand() {
    let (root, service) = workspace();
    let (_other, target) = workspace();
    let mut book = fixture(MAX_NOTES);
    for n in &mut book.notes {
        n.tags.push_str(&"a".repeat(470))
    }
    let raw = book.validated_snapshot().unwrap();
    eprintln!(
        "notes={} groups={} JSON={} bytes",
        book.notes.len(),
        book.groups.len(),
        raw.len()
    );
    assert!(raw.len() > 8 << 20);
    let start = Instant::now();
    let legacy = service.vault.seal_notes(&raw).unwrap();
    let baseline = start.elapsed();
    let start = Instant::now();
    book.revision = service.save_revision(&book).unwrap();
    eprintln!("first publish {:?}", start.elapsed());
    let start = Instant::now();
    let mut partial = service.load_index().unwrap();
    service
        .hydrate(partial.revision, &mut partial.notes[80..81])
        .unwrap();
    let lazy = start.elapsed();
    let start = Instant::now();
    let full = service.load().unwrap();
    let eager = start.elapsed();
    assert_eq!(full, book);
    partial.notes[80].body.push('!');
    let start = Instant::now();
    service.checkpoint(&partial).unwrap();
    let draft = start.elapsed();
    assert_eq!(service.draft().unwrap().unwrap(), partial);
    let start = Instant::now();
    partial.revision = service.save_revision(&partial).unwrap();
    let incremental = start.elapsed();
    eprintln!(
        "read_all={eager:?} index+one={lazy:?} draft={draft:?} full_seal_only={baseline:?} incremental_publish={incremental:?} bytes={}",
        legacy.len()
    );
    let path = root.path().join("ten-thousand.slnotes");
    let pass = uuid::Uuid::new_v4().to_string();
    let start = Instant::now();
    service
        .portable_backup(&path, partial.clone(), &pass)
        .unwrap();
    let export = start.elapsed();
    let start = Instant::now();
    let restored = target.open_portable(&path, &pass).unwrap();
    target.restore_revision(&restored).unwrap();
    let import = start.elapsed();
    book.notes[80].body.push('!');
    assert_eq!(target.load().unwrap().notes, book.notes);
    assert_eq!(service.load().unwrap().notes, book.notes);
    eprintln!(
        "portable export={export:?} restore+publish={import:?} bytes={}",
        path.metadata().unwrap().len()
    );
}

#[test]
#[ignore = "short 128 MiB boundary and archive round trip"]
fn full_capacity_round_trip() {
    use superlink_domain::note::MAX_NOTEBOOK_BYTES;
    let (root, source) = workspace();
    let (_dest, target) = workspace();
    let mut book = fixture(MAX_NOTEBOOK_BYTES / MAX_NOTE_BODY);
    for n in &mut book.notes {
        n.body.clear();
    }
    let metadata = book.validated_snapshot().unwrap().len();
    // Include enough high-entropy text to exceed the original vault limit even
    // after compression. Remaining bodies exercise the expanded size limit.
    for (i, n) in book.notes.iter_mut().enumerate() {
        if i < 8 {
            let mut bytes = vec![0; MAX_NOTE_BODY];
            getrandom::getrandom(&mut bytes).unwrap();
            for byte in &mut bytes {
                *byte = b'0' + (*byte & 63);
                if *byte == b'\\' {
                    *byte = b'~';
                }
            }
            n.body = String::from_utf8(bytes).unwrap();
        } else {
            n.body = "文".repeat(MAX_NOTE_BODY / 3);
            n.body.push_str(&"x".repeat(MAX_NOTE_BODY % 3));
        }
    }
    assert!(book.validate().is_err());
    let last = book.notes.last_mut().unwrap();
    last.body = "z".repeat(MAX_NOTE_BODY - metadata + 1);
    assert!(book.validate().is_err());
    book.notes.last_mut().unwrap().body.pop();
    assert_eq!(book.validated_snapshot().unwrap().len(), MAX_NOTEBOOK_BYTES);
    let pass = uuid::Uuid::new_v4().to_string();
    let path = root.path().join("limit.slnotes");
    let start = Instant::now();
    source.portable_backup(&path, book.clone(), &pass).unwrap();
    let len = path.metadata().unwrap().len();
    assert!(len > 8 << 20);
    let recovered = target.open_portable(&path, &pass).unwrap();
    assert!(recovered == book);
    eprintln!(
        "128 MiB portable round trip {:?}, encrypted file {len} bytes",
        start.elapsed()
    );
}

#[test]
#[ignore = "isolated single-note save comparison"]
fn ten_thousand_edits() {
    let (_dir, svc) = workspace();
    let mut book = fixture(MAX_NOTES);
    for n in &mut book.notes {
        n.tags.push_str(&"a".repeat(470));
    }
    svc.save_revision(&book).unwrap();
    let mut partial = svc.load_index().unwrap();
    svc.hydrate(partial.revision, &mut partial.notes[80..81])
        .unwrap();
    let start = Instant::now();
    partial.validate().unwrap();
    let check = start.elapsed();
    let start = Instant::now();
    svc.catalog().unwrap();
    eprintln!(
        "standalone validation={check:?} reopen+verify={:?}",
        start.elapsed()
    );
    let mut times = Vec::new();
    for i in 0..7 {
        partial.notes[80].body.push('!');
        let start = Instant::now();
        svc.checkpoint(&partial).unwrap();
        let draft = start.elapsed();
        let start = Instant::now();
        partial.revision = svc.save_revision(&partial).unwrap();
        let elapsed = start.elapsed();
        times.push(elapsed);
        let reference = svc.store.notebook_ref().unwrap().unwrap().0;
        eprintln!(
            "edit={i} draft={draft:?} save={elapsed:?} packed_index={}",
            svc.vault.get_note_bundle(&reference).unwrap().len()
        );
    }
    times.sort();
    eprintln!("median={:?}", times[3]);
    book.notes[80].body.push_str("!!!!!!!");
    assert_eq!(svc.load().unwrap().notes, book.notes);
    assert_eq!(svc.history(&book.notes[80].id).unwrap().len(), 7);
}

#[test]
fn overlay_reopen_draft_rollback_and_compaction() {
    let (_dir, svc) = workspace();
    let original = fixture(300);
    svc.save_revision(&original).unwrap();
    let base = svc.store.notebook_ref().unwrap().unwrap().0;
    let mut index = svc.load_index().unwrap();
    let stale = index.clone();
    let other = NotebookService::new(svc.store.clone(), svc.vault.clone());
    other.load_index().unwrap();
    svc.hydrate(index.revision, &mut index.notes[0..1]).unwrap();
    for i in 0..12 {
        index.notes[0].body.push_str("\r\n\"🙂");
        index.notes[1].title = format!("retitled-{i}");
        index.notes[1].starred = !index.notes[1].starred;
        index.notes[2].group_id = index.groups[12].id.clone();
        svc.checkpoint(&index).unwrap();
        assert_eq!(svc.draft().unwrap().unwrap(), index);
        index.revision = svc.save_revision(&index).unwrap();
        assert_eq!(
            svc.cached_index(index.revision)
                .unwrap()
                .validated_len()
                .unwrap(),
            index.validated_len().unwrap()
        );
    }
    assert!(other.save_revision(&stale).unwrap_err().conflict());
    let head = svc.store.notebook_ref().unwrap().unwrap().0;
    assert_ne!(head, base);
    assert!(svc.vault.get_note_bundle(&base).is_ok());
    let loaded = other.load().unwrap();
    assert_eq!(loaded.notes[0], index.notes[0]);
    assert_eq!(
        loaded.validated_len().unwrap(),
        index.validated_len().unwrap()
    );
    assert_eq!(loaded.notes[1].body, original.notes[1].body);
    for n in &loaded.notes[..2] {
        assert_eq!(other.history(&n.id).unwrap().len(), 10);
    }
    let mut next = other.load_index().unwrap();
    for n in &mut next.notes[3..129] {
        n.pinned = !n.pinned;
    }
    next.revision = other.save_revision(&next).unwrap();
    assert!(svc.vault.get_note_bundle(&base).is_err());
    assert!(svc.vault.get_note_bundle(&head).is_err());
    assert_eq!(svc.load_index().unwrap(), next);
    let mut invalid = next.clone();
    invalid.notes[213].title = "字".repeat(201);
    assert!(svc.save_revision(&invalid).is_err());
    assert_eq!(svc.load_index().unwrap(), next);
    invalid = next.clone();
    invalid.notes[4].deferred.as_mut().unwrap().encoded_bytes = 0;
    assert!(svc.save_revision(&invalid).is_err());
    next.notes.remove(0);
    svc.save_revision(&next).unwrap();
    assert!(other.history(&loaded.notes[0].id).unwrap().is_empty());
}

#[test]
fn damaged_overlay_or_base_blocks_publish_and_can_be_repaired() {
    for base_missing in [true, false] {
        let (_dir, svc) = workspace();
        let mut book = svc.save(&fixture(256)).unwrap();
        let base = svc.store.notebook_ref().unwrap().unwrap().0;
        book.notes[0].title.push('!');
        book.revision = svc.save_revision(&book).unwrap();
        let head = svc.store.notebook_ref().unwrap().unwrap();
        svc.vault
            .delete(if base_missing { &base } else { &head.0 })
            .unwrap();
        assert!(svc.save_revision(&book).is_err());
        assert_eq!(svc.store.notebook_ref().unwrap().unwrap(), head);
        assert!(svc.load().is_err());
        book.revision = svc.restore_revision(&book).unwrap();
        assert_eq!(svc.load().unwrap(), book);
    }
}

#[test]
fn cached_index_rejects_replaced_workspace_key() {
    let (root, svc) = workspace();
    let saved = svc.save(&fixture(300)).unwrap();
    let mut changed = svc.load_index().unwrap();
    changed.notes[1].title.push('!');
    let path = root.path().join("credentials/master.key");
    let original = zeroize::Zeroizing::new(std::fs::read(&path).unwrap());
    let mut replacement = zeroize::Zeroizing::new([0u8; 32]);
    getrandom::getrandom(replacement.as_mut()).unwrap();
    std::fs::write(&path, replacement.as_slice()).unwrap();
    assert!(svc.checkpoint(&changed).is_err());
    assert!(svc.save_revision(&changed).is_err());
    std::fs::write(path, &*original).unwrap();
    assert_eq!(svc.load().unwrap(), saved);
}

#[test]
#[ignore = "isolated fresh service and full catalog comparison"]
fn ten_thousand_cold_and_republish() {
    let (root, svc) = workspace();
    let mut data = fixture(MAX_NOTES);
    for n in &mut data.notes {
        n.tags.push_str(&"a".repeat(470));
    }
    svc.save_revision(&data).unwrap();
    drop(svc);
    let mut reads = Vec::new();
    let mut writes = Vec::new();
    for i in 0..5 {
        let service = NotebookService::new(
            Arc::new(Store::open(root.path().join("state.db")).unwrap()),
            Arc::new(LocalVault::new(root.path())),
        );
        let start = Instant::now();
        let mut index = service.load_index().unwrap();
        service
            .hydrate(index.revision, &mut index.notes[80..81])
            .unwrap();
        reads.push(start.elapsed());
        assert_eq!(index.notes[80], data.notes[80]);
        assert_eq!(index.groups, data.groups);
        let name = format!("renamed-{i}");
        index.groups[0].name = name.clone();
        data.groups[0].name = name;
        let start = Instant::now();
        index.revision = service.save_revision(&index).unwrap();
        writes.push(start.elapsed());
        let r = service.store.notebook_ref().unwrap().unwrap().0;
        eprintln!(
            "trial={i} cold={:?} full={:?} packed={}",
            reads[i],
            writes[i],
            service.vault.get_note_bundle(&r).unwrap().len()
        );
        if i == 4 {
            let start = Instant::now();
            let packed = service.vault.read_note_index(&r).unwrap().0;
            let auth = start.elapsed();
            let start = Instant::now();
            let _raw = archive::unpack(packed, usize::MAX).unwrap();
            let unpack = start.elapsed();
            let start = Instant::now();
            index.validate().unwrap();
            eprintln!(
                "isolated read+auth={auth:?} unpack={unpack:?} validate={:?}",
                start.elapsed()
            );
            service.catalog().unwrap().1.compare_codecs();
            data.revision = index.revision;
            assert!(service.load().unwrap() == data);
        }
    }
    reads.sort();
    writes.sort();
    eprintln!("median cold={:?} full={:?}", reads[2], writes[2]);
}
