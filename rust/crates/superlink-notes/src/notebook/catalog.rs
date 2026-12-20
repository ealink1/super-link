use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use superlink_domain::{Note, note::BodyInfo};

#[path = "index_codec.rs"]
mod index_codec;
// Binary discriminator makes old clients fail closed instead of decoding an empty Notebook.
#[path = "incremental.rs"]
mod incremental;
const MAGIC: &[u8] = b"SLNOTES\x02";
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Catalog {
    pub book: Notebook,
    bodies: HashMap<String, Blob>,
    versions: Vec<(Note, Blob)>,
    pub legacy: Option<String>,
    #[serde(skip)]
    layer: incremental::Layer,
}

#[derive(Clone, Serialize, Deserialize)]
struct Blob {
    reference: String,
    info: BodyInfo,
}

impl Blob {
    fn read(&self, svc: &NotebookService) -> NotebookResult<String> {
        let body = if self.reference.starts_with("note:v1:") {
            let payload = svc
                .store
                .note_ciphertext(&self.reference)?
                .ok_or(NotebookError::MissingSnapshot)?;
            svc.vault.open_note_body(&self.reference, &payload)?
        } else {
            svc.read_sealed(&self.reference)?
        };
        if body.len() != self.info.bytes || hex::encode(Sha256::digest(&body)) != self.info.digest {
            return Err(NotebookError::Corrupt);
        }
        String::from_utf8(body).map_err(|_| NotebookError::Corrupt)
    }
}

impl NotebookService {
    pub(super) fn read_sealed(&self, r: &str) -> NotebookResult<Vec<u8>> {
        match self.vault.get(r) {
            Ok(data) => Ok(data),
            Err(SecretError::Missing) => Err(NotebookError::MissingSnapshot),
            Err(e) => Err(e.into()),
        }
    }

    fn stage(&self, bytes: &[u8], created: &mut Vec<String>) -> NotebookResult<String> {
        let r = format!("local:v1:{}", uuid::Uuid::new_v4());
        self.vault.put_note_bundle(&r, bytes)?;
        created.push(r.clone());
        Ok(r)
    }

    // Only immutable rows are shared. The SQLite revision is authoritative.
    pub(super) fn current_catalog(&self, revision: i64) -> NotebookResult<Arc<Catalog>> {
        if self.store.notebook_ref()?.map_or(0, |(_, r)| r) != revision {
            return Err(DomainError::Conflict.into());
        }
        let mut cache = self.cache.lock().map_err(|_| NotebookError::Corrupt)?;
        if let Some(cat) = cache.as_ref().filter(|c| c.book.revision == revision) {
            return Ok(cat.clone());
        }
        let cat = Arc::new(self.catalog()?.1);
        if cat.book.revision != revision {
            return Err(DomainError::Conflict.into());
        }
        *cache = Some(cat.clone());
        Ok(cat)
    }
    // Reuse an authenticated base only while the key, both immutable records
    // and the database reference still match. Repairs always reopen from disk.
    pub(super) fn for_publish(
        &self,
        book: &Notebook,
        restoring: bool,
    ) -> NotebookResult<(Option<String>, Catalog)> {
        if !restoring {
            let mut cache = self.cache.lock().map_err(|_| NotebookError::Corrupt)?;
            if let Some(cat) = cache.as_ref().filter(|cat| !cat.layer.base.is_empty()) {
                let Some((head, rev)) = self.store.notebook_ref()? else {
                    return Err(DomainError::Conflict.into());
                };
                if rev != book.revision {
                    return Err(DomainError::Conflict.into());
                }
                if cat.book.revision == rev && cat.layer.head == head {
                    cat.verify_cache(self)?;
                    if let Some(cat) = cache.take().and_then(Arc::into_inner) {
                        return Ok((Some(head), cat));
                    }
                }
            }
        }
        self.catalog()
    }

    pub(super) fn catalog(&self) -> NotebookResult<(Option<String>, Catalog)> {
        let Some((r, revision)) = self.store.notebook_ref()? else {
            return Ok((None, Catalog::default()));
        };
        let (raw, stamp) = match self.vault.read_note_index(&r) {
            Ok((data, stamp)) => (archive::unpack(data, usize::MAX)?, stamp),
            Err(SecretError::Missing) => return Err(NotebookError::MissingSnapshot),
            Err(e) => return Err(e.into()),
        };
        let mut cat = if let Some(raw) = raw.strip_prefix(incremental::MAGIC) {
            incremental::reopen(self, raw, revision)?
        } else if raw.starts_with(b"SLNOTES") {
            let mut c = index_codec::decode(&raw)?;
            c.layer.base = r.clone();
            c.layer.stamp = stamp;
            c
        } else {
            let book: Notebook =
                serde_json::from_slice(&raw).map_err(|_| NotebookError::Corrupt)?;
            Catalog {
                book,
                legacy: Some(r.clone()),
                ..Default::default()
            }
        };
        cat.book.revision = revision;
        cat.layer.bytes = cat.index().validated_len()?;
        cat.layer.head = r;
        cat.layer.head_stamp = stamp;
        cat.layer.key = Some(self.vault.note_key_id()?);
        Ok((Some(cat.layer.head.clone()), cat))
    }
}

impl Catalog {
    pub(super) fn index(&self) -> Notebook {
        let mut book = self.book.clone();
        for note in &mut book.notes {
            note.deferred = self.bodies.get(&note.id).map(|blob| blob.info.clone());
        }
        book
    }

    pub(super) fn compact_draft(&self, book: &Notebook) -> NotebookResult<(Notebook, Vec<String>)> {
        let mut copy = book.clone();
        let mut missing = Vec::new();
        for n in &mut copy.notes {
            if let Some(blob) = self.bodies.get(&n.id) {
                let same = n.deferred.as_ref().map_or_else(
                    || {
                        n.body.len() == blob.info.bytes
                            && hex::encode(Sha256::digest(n.body.as_bytes())) == blob.info.digest
                    },
                    |info| *info == blob.info && n.body.is_empty(),
                );
                if same {
                    n.body = String::new();
                    missing.push(n.id.clone());
                    continue;
                }
            }
            if n.deferred.is_some() {
                return Err(NotebookError::Corrupt);
            }
        }
        Ok((copy, missing))
    }

    pub(super) fn fill(&self, svc: &NotebookService, notes: &mut [Note]) -> NotebookResult<()> {
        for n in notes {
            if let Some(info) = &n.deferred {
                let blob = self
                    .bodies
                    .get(&n.id)
                    .filter(|b| b.info == *info && n.body.is_empty())
                    .ok_or(NotebookError::Corrupt)?;
                n.body = blob.read(svc)?;
                n.deferred = None;
            }
        }
        Ok(())
    }

    pub(super) fn history(&self, svc: &NotebookService, id: &str) -> NotebookResult<Vec<Note>> {
        self.versions
            .iter()
            .filter(|(n, _)| n.id == id)
            .map(|(n, b)| {
                let mut version = n.clone();
                version.body = b.read(svc)?;
                Ok(version)
            })
            .collect()
    }

    // A matching digest in the index is insufficient during repair. A referenced
    // file may be missing, so never reuse it or promote it to a history entry.
    pub(super) fn verify_reusable(&mut self, svc: &NotebookService) -> NotebookResult<()> {
        let mut bad = HashSet::new();
        for b in self
            .bodies
            .values()
            .chain(self.versions.iter().map(|(_, b)| b))
        {
            match b.read(svc) {
                Ok(_) => {}
                Err(
                    NotebookError::MissingSnapshot
                    | NotebookError::Corrupt
                    | NotebookError::Secret(SecretError::Corrupt),
                ) => {
                    bad.insert(b.reference.clone());
                }
                Err(e) => return Err(e),
            }
        }
        if !self.bodies.is_empty() {
            self.bodies.retain(|_, b| !bad.contains(&b.reference));
            self.book.notes.retain(|n| self.bodies.contains_key(&n.id));
        }
        self.versions.retain(|(_, b)| !bad.contains(&b.reference));
        Ok(())
    }

    fn references(&self) -> HashSet<String> {
        self.bodies
            .values()
            .chain(self.versions.iter().map(|(_, b)| b))
            .map(|b| b.reference.clone())
            .chain(self.legacy.clone())
            .collect()
    }

    fn blob(
        &self,
        svc: &NotebookService,
        n: &Note,
        batch: &mut Option<superlink_infra::secrets::NoteBatch>,
        created: &mut Vec<String>,
    ) -> NotebookResult<Blob> {
        let old = self.bodies.get(&n.id);
        if let Some(info) = &n.deferred {
            return old
                .filter(|b| b.info == *info)
                .cloned()
                .ok_or(NotebookError::Corrupt);
        }
        let digest = hex::encode(Sha256::digest(n.body.as_bytes()));
        if let Some(b) = old.filter(|b| b.info.digest == digest) {
            return Ok(b.clone());
        }
        let info = BodyInfo {
            summary: n.body.trim_start().chars().take(100).collect(),
            bytes: n.body.len(),
            encoded_bytes: serde_json::to_vec(&n.body)
                .map_err(|_| NotebookError::Corrupt)?
                .len()
                - 2,
            digest,
        };
        Ok(Blob {
            reference: if let Some(batch) = batch {
                batch.push(n.body.as_bytes())?
            } else {
                svc.stage(n.body.as_bytes(), created)?
            },
            info,
        })
    }

    pub(super) fn publish(
        mut self,
        svc: &NotebookService,
        book: &Notebook,
        previous: Option<String>,
        created: &mut Vec<String>,
        bytes: usize,
    ) -> NotebookResult<i64> {
        let mut next = Self {
            book: book.clone(),
            legacy: self.legacy.clone(),
            ..Default::default()
        };
        let ids: HashSet<_> = book.notes.iter().map(|n| n.id.as_str()).collect();
        if self.book.notes.iter().any(|n| !ids.contains(n.id.as_str())) {
            next.legacy = None;
        }
        // Large imports avoid an fsync per document. Small writes and legacy
        // documents continue to use immutable standalone vault files.
        let mut batch = if book
            .notes
            .iter()
            .filter(|n| n.deferred.is_none())
            .take(64)
            .count()
            == 64
        {
            Some(svc.vault.note_batch()?)
        } else {
            None
        };
        // Migrate once. Keep a pre-edit version even if the first edit replaces a legacy body.
        if self.bodies.is_empty() {
            for n in self
                .book
                .notes
                .iter()
                .filter(|n| ids.contains(n.id.as_str()))
            {
                self.bodies
                    .insert(n.id.clone(), self.blob(svc, n, &mut batch, created)?);
            }
            for n in &mut self.book.notes {
                n.body = String::new();
            }
        }
        let mut garbage = self.references();
        garbage.extend(previous);
        if !self.layer.base.is_empty() {
            garbage.insert(self.layer.base.clone());
        }
        let prior_notes: HashMap<_, _> =
            self.book.notes.iter().map(|n| (n.id.as_str(), n)).collect();
        for n in &mut next.book.notes {
            let blob = self.blob(svc, n, &mut batch, created)?;
            n.body = String::new();
            n.deferred = None;
            if let Some(old) = prior_notes.get(n.id.as_str()).copied() {
                let prior = self.bodies.get(&n.id).ok_or(NotebookError::Corrupt)?;
                if prior.reference != blob.reference || n.title != old.title || n.tags != old.tags {
                    next.versions.push((old.clone(), prior.clone()));
                }
            }
            next.bodies.insert(n.id.clone(), blob);
        }
        next.versions.extend(self.versions);
        let mut count = HashMap::<String, usize>::new();
        next.versions.retain(|(n, _)| {
            let k = count.entry(n.id.clone()).or_default();
            *k += 1;
            *k <= 10 && ids.contains(n.id.as_str())
        });
        next.versions.truncate(256);
        let live = next.references();
        let raw = index_codec::encode(&next)?;
        let reference = svc.stage(&archive::pack(raw)?, created)?;
        let stamp = svc.vault.note_fingerprint(&reference)?;
        next.layer = incremental::Layer {
            key: Some(svc.vault.note_key_id()?),
            base: reference.clone(),
            stamp,
            head: reference.clone(),
            head_stamp: stamp,
            bytes,
            ..Default::default()
        };
        let discard: Vec<_> = garbage
            .difference(&live)
            .filter(|r| r.starts_with("note:v1:"))
            .map(String::as_str)
            .collect();
        let revision =
            svc.store
                .publish_notes(&reference, book.revision, batch.as_ref(), &discard)?;
        next.book.revision = revision;
        if let Ok(mut cache) = svc.cache.lock() {
            *cache = Some(Arc::new(next));
        }
        for r in garbage
            .difference(&live)
            .filter(|r| r.starts_with("local:v1:"))
        {
            let _ = svc.vault.delete(r);
        }
        Ok(revision)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    fn fixture() -> (TempDir, NotebookService) {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Store::open(dir.path().join("state.db")).unwrap());
        let vault = Arc::new(LocalVault::new(dir.path()));
        (dir, NotebookService::new(db, vault))
    }
    fn book(n: usize) -> Notebook {
        Notebook {
            notes: (0..n)
                .map(|i| Note {
                    id: i.to_string(),
                    title: format!("测试 {i}"),
                    body: format!("hidden-{i} 🙂\n\t\""),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }
    #[test]
    fn json_base_with_overlay_migrates_without_losing_dates_or_history() {
        let (_dir, svc) = fixture();
        let mut original = book(300);
        original.notes[0].updated_at = chrono::DateTime::from_timestamp(-1, 123456789);
        original.notes[0].starred = true;
        original.notes[0].pinned = true;
        let rev = svc.save_revision(&original).unwrap();
        let mut raw = MAGIC.to_vec();
        serde_json::to_writer(&mut raw, &svc.catalog().unwrap().1).unwrap();
        let r = svc
            .stage(&archive::pack(raw).unwrap(), &mut Vec::new())
            .unwrap();
        svc.store.save_notebook_ref(&r, rev).unwrap();
        let svc = NotebookService::new(svc.store, svc.vault);
        let mut indexed = svc.load_index().unwrap();
        assert_eq!(svc.load().unwrap().notes, original.notes);
        svc.hydrate(indexed.revision, &mut indexed.notes[..1])
            .unwrap();
        indexed.notes[0].body.push('!');
        indexed.revision = svc.save_revision(&indexed).unwrap();
        assert_eq!(svc.catalog().unwrap().1.layer.base, r);
        indexed.notes.pop();
        svc.save_revision(&indexed).unwrap();
        let reopened = NotebookService::new(svc.store, svc.vault);
        let mut expected = original.clone();
        expected.notes.pop();
        expected.notes[0].body.push('!');
        assert_eq!(reopened.load().unwrap().notes, expected.notes);
        assert_eq!(reopened.history("0").unwrap(), [original.notes[0].clone()]);
    }

    #[test]
    fn migration_incremental_history_and_erasure() {
        let (_dir, svc) = fixture();
        let v1 = format!("local:v1:{}", uuid::Uuid::new_v4());
        let original = book(3);
        svc.vault
            .put(&v1, &original.validated_snapshot().unwrap())
            .unwrap();
        svc.store.save_notebook_ref(&v1, 0).unwrap();
        let mut full = svc.load_index().unwrap();
        assert_eq!(full.notes, original.notes);
        full.notes[0].body = "new".into();
        svc.save_revision(&full).unwrap();
        assert_eq!(svc.legacy().unwrap().unwrap().notes, original.notes);
        assert_eq!(svc.history("0").unwrap(), [original.notes[0].clone()]);
        let prior = svc.catalog().unwrap().1;
        let mut partial = svc.load_index().unwrap();
        assert!(
            partial
                .notes
                .iter()
                .all(|n| n.body.is_empty() && n.deferred.is_some())
        );
        assert!(partial.validated_snapshot().is_err());
        svc.hydrate(partial.revision, &mut partial.notes[..1])
            .unwrap();
        for i in 0..13 {
            partial.notes[0].body = format!("changed {i}");
            partial.revision = svc.save_revision(&partial).unwrap();
        }
        let after = svc.catalog().unwrap().1;
        assert_eq!(after.bodies["1"].reference, prior.bodies["1"].reference);
        assert_eq!(svc.history("0").unwrap().len(), 10);
        assert_eq!(svc.load().unwrap().notes[1..], original.notes[1..]);
        assert!(svc.vault.get(&prior.bodies["0"].reference).is_err());
        partial.notes.remove(0);
        svc.save_revision(&partial).unwrap();
        assert!(svc.history("0").unwrap().is_empty());
        assert!(svc.legacy().unwrap().is_none());
        assert!(svc.vault.get(&v1).is_err());
        assert!(svc.vault.get(&after.bodies["0"].reference).is_err());
    }
    #[test]
    fn draft_restart_and_backup_integrity() {
        let (dir, svc) = fixture();
        svc.save_revision(&book(4)).unwrap();
        let mut partial = svc.load_index().unwrap();
        svc.hydrate(partial.revision, &mut partial.notes[..1])
            .unwrap();
        partial.notes[0].body = "local edit".into();
        svc.checkpoint(&partial).unwrap();
        let reopened = NotebookService::new(svc.store.clone(), svc.vault.clone());
        let recovered = reopened.draft().unwrap().unwrap();
        assert_eq!(recovered, partial);
        let path = dir.path().join("backup.slnotes");
        svc.backup(&path, recovered.clone()).unwrap();
        assert!(svc.backup(&path, recovered.clone()).is_err());
        let mut bytes = std::fs::read(&path).unwrap();
        assert!(!bytes.windows(10).any(|w| w == b"local edit"));
        let (_other_dir, other) = fixture();
        other.save_revision(&book(1)).unwrap();
        assert!(other.open_backup(&path).is_err());
        let copy = svc.open_backup(&path).unwrap();
        assert_eq!(copy.notes[0].body, "local edit");
        assert_eq!(copy.notes[2], book(4).notes[2]);
        bytes[30] ^= 1;
        std::fs::write(path.clone(), bytes).unwrap();
        assert!(svc.open_backup(&path).is_err());
        reopened.save_revision(&recovered).unwrap();
        assert!(svc.draft().unwrap().is_none());
        assert!(svc.checkpoint(&partial).is_err());
        assert!(svc.save_revision(&partial).unwrap_err().conflict());
    }
    #[test]
    fn refuse_overwrite_or_export_missing_body() {
        let (_dir, svc) = fixture();
        svc.save_revision(&book(2)).unwrap();
        let mut index = svc.load_index().unwrap();
        index.notes[0].body = "unexpected".into();
        assert!(svc.save_revision(&index).is_err());
        let blob = svc.catalog().unwrap().1.bodies["0"].reference.clone();
        svc.vault.delete(&blob).unwrap();
        assert!(matches!(svc.load(), Err(NotebookError::MissingSnapshot)));
        assert!(
            svc.backup(&_dir.path().join("out"), svc.load_index().unwrap())
                .is_err()
        );
    }
    #[test]
    fn confirmed_repair_rebuilds_missing_body_or_index_and_rejects_stale_restore() {
        let (dir, svc) = fixture();
        let saved = svc.save(&book(2)).unwrap();
        let path = dir.path().join("backup");
        svc.backup(&path, saved.clone()).unwrap();
        let backup = svc.open_backup(&path).unwrap();
        let blob = svc.catalog().unwrap().1.bodies["0"].reference.clone();
        svc.vault.delete(&blob).unwrap();
        assert!(svc.load().is_err());
        svc.restore_revision(&backup).unwrap();
        assert_eq!(svc.load().unwrap().notes, saved.notes);
        assert!(svc.restore_revision(&backup).unwrap_err().conflict());
        let (index, _) = svc.store.notebook_ref().unwrap().unwrap();
        svc.vault.delete(&index).unwrap();
        let backup = svc.open_backup(&path).unwrap();
        assert!(svc.save_revision(&backup).is_err());
        svc.restore_revision(&backup).unwrap();
        assert_eq!(svc.load().unwrap().notes, saved.notes);
    }

    #[test]
    fn short_large_notebook_comparison() {
        let (_dir, svc) = fixture();
        let mut data = book(300);
        for n in &mut data.notes {
            n.body.push_str(&"中".repeat(6200))
        }
        let v1 = format!("local:v1:{}", uuid::Uuid::new_v4());
        let start = std::time::Instant::now();
        for _ in 0..3 {
            svc.vault
                .put(&v1, &data.validated_snapshot().unwrap())
                .unwrap();
        }
        let old = start.elapsed();
        svc.save_revision(&data).unwrap();
        let start = std::time::Instant::now();
        let mut index = svc.load_index().unwrap();
        svc.hydrate(index.revision, &mut index.notes[..1]).unwrap();
        let lazy = start.elapsed();
        let start = std::time::Instant::now();
        assert_eq!(svc.load().unwrap().notes, data.notes);
        let full = start.elapsed();
        let start = std::time::Instant::now();
        for _ in 0..3 {
            index.notes[0].body.push('!');
            index.revision = svc.save_revision(&index).unwrap();
        }
        eprintln!(
            "300 notes, 3 writes snapshot {old:?}, incremental {:?}, read index + 1 {lazy:?}, read all {full:?}",
            start.elapsed()
        );
        let mut hydrated = svc.load().unwrap();
        assert_eq!(hydrated.notes[299], data.notes[299]);
        hydrated.notes[1].body.push('!');
        let start = std::time::Instant::now();
        svc.checkpoint(&hydrated).unwrap();
        let raw = svc.vault.get(super::super::recovery::DRAFT).unwrap();
        eprintln!(
            "after search draft {:?}, {} bytes instead of {}",
            start.elapsed(),
            raw.len(),
            hydrated.validated_snapshot().unwrap().len()
        );
        assert!(raw.len() < 100_000);
        let mut draft = svc.draft().unwrap().unwrap();
        svc.hydrate(draft.revision, &mut draft.notes).unwrap();
        assert_eq!(draft, hydrated);
    }

    #[test]
    fn batch_conflict_preserves_old_body_and_purge_invalidates_session() {
        let (_root, svc) = fixture();
        let full = svc.save(&book(100)).unwrap();
        let blob = svc.catalog().unwrap().1.bodies["0"].reference.clone();
        assert!(svc.store.note_ciphertext(&blob).unwrap().is_some());
        svc.write_session(full.revision, 2, b"recent".to_vec())
            .unwrap();
        svc.write_session(full.revision, 1, b"older".to_vec())
            .unwrap();
        assert_eq!(svc.read_session(full.revision).unwrap().unwrap(), b"recent");
        let mut batch = svc.vault.note_batch().unwrap();
        let fresh = batch.push(b"unpublished").unwrap();
        assert!(
            svc.store
                .publish_notes("unused", 0, Some(&batch), &[&blob])
                .is_err()
        );
        assert!(svc.store.note_ciphertext(&fresh).unwrap().is_none());
        assert_eq!(svc.load().unwrap(), full);
        let mut partial = svc.cached_index(full.revision).unwrap();
        assert!(partial.notes.iter().all(|n| n.deferred.is_some()));
        partial.notes.remove(0);
        let revision = svc.save_revision(&partial).unwrap();
        assert!(svc.cached_index(full.revision).is_none());
        assert!(svc.store.note_ciphertext(&blob).unwrap().is_none());
        assert!(svc.read_session(revision).unwrap().is_none());
        assert!(svc.read_session(full.revision).unwrap().is_none());
        assert!(
            svc.write_session(full.revision, 3, b"late".to_vec())
                .is_err()
        );
        assert!(svc.history("0").unwrap().is_empty());
    }
}
