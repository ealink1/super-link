//! A single encrypted overlay replaces the previous overlay, never a chain.
//! Changes to membership, order or groups publish a fresh self-contained base.
use super::*;
use std::collections::BTreeSet;
use superlink_domain::note::MAX_NOTEBOOK_BYTES;

pub(super) const MAGIC: &[u8] = b"SLNOTES\x03";
const LIMIT: usize = 128;
const MIN_ROWS: usize = 256;

#[derive(Default)]
pub(super) struct Layer {
    pub key: Option<superlink_infra::secrets::NoteKeyId>,
    pub base: String,
    pub stamp: [u8; 32],
    pub head: String,
    pub head_stamp: [u8; 32],
    pub bytes: usize,
    pub touched: BTreeSet<usize>,
}

#[derive(Serialize, Deserialize)]
struct Overlay {
    revision: i64,
    base: String,
    rows: Vec<(usize, Note, Blob)>,
    versions: Vec<(Note, Blob)>,
}

pub(super) fn reopen(svc: &NotebookService, raw: &[u8], revision: i64) -> NotebookResult<Catalog> {
    let overlay: Overlay = serde_json::from_slice(raw).map_err(|_| NotebookError::Corrupt)?;
    if overlay.revision != revision || overlay.rows.len() > LIMIT || overlay.versions.len() > 256 {
        return Err(NotebookError::Corrupt);
    }
    let (bytes, stamp) = svc
        .vault
        .read_note_index(&overlay.base)
        .map_err(|e| match e {
            SecretError::Missing => NotebookError::MissingSnapshot,
            e => e.into(),
        })?;
    let raw = archive::unpack(bytes, usize::MAX)?;
    let mut cat = super::index_codec::decode(&raw)?;
    cat.layer.base = overlay.base;
    cat.layer.stamp = stamp;
    for (at, n, blob) in overlay.rows {
        let target = cat.book.notes.get_mut(at).ok_or(NotebookError::Corrupt)?;
        if n.id != target.id || !cat.layer.touched.insert(at) {
            return Err(NotebookError::Corrupt);
        }
        cat.bodies.insert(n.id.clone(), blob);
        *target = n;
    }
    cat.versions = overlay.versions;
    if cat.bodies.len() != cat.book.notes.len()
        || cat
            .book
            .notes
            .iter()
            .any(|n| !n.body.is_empty() || !cat.bodies.contains_key(&n.id))
    {
        return Err(NotebookError::Corrupt);
    }
    Ok(cat)
}

impl Catalog {
    pub(in crate::notebook) fn verify_key(&self, svc: &NotebookService) -> NotebookResult<()> {
        if let Some(key) = self.layer.key
            && key != svc.vault.note_key_id()?
        {
            return Err(NotebookError::Secret(SecretError::Corrupt));
        }
        Ok(())
    }

    // Compare every row before choosing the fast path. No reliance on a UI
    // dirty flag, and a caller cannot supply its own deferred byte budget.
    pub(in crate::notebook) fn changes(
        &self,
        book: &Notebook,
    ) -> NotebookResult<Option<Vec<usize>>> {
        if book.notes.len() < MIN_ROWS
            || self.layer.base.is_empty()
            || book.groups != self.book.groups
            || book.notes.len() != self.book.notes.len()
            || book.revision != self.book.revision
        {
            return Ok(None);
        }
        let mut changes = Vec::new();
        for (i, (n, old)) in book.notes.iter().zip(&self.book.notes).enumerate() {
            if n.id != old.id {
                return Ok(None);
            }
            let info = &self.bodies[&n.id].info;
            let same_body = if let Some(deferred) = &n.deferred {
                if !n.body.is_empty() || deferred != info {
                    return Err(NotebookError::Corrupt);
                }
                true
            } else {
                n.body.len() == info.bytes
                    && hex::encode(Sha256::digest(n.body.as_bytes())) == info.digest
            };
            if !same_body
                || n.title != old.title
                || n.tags != old.tags
                || n.group_id != old.group_id
                || n.updated_at != old.updated_at
                || n.deleted != old.deleted
                || n.pinned != old.pinned
                || n.starred != old.starred
            {
                changes.push(i);
                if changes.len() > LIMIT {
                    return Ok(None);
                }
            }
        }
        Ok(Some(changes))
    }

    fn updated_size(&self, book: &Notebook, changes: &[usize]) -> NotebookResult<usize> {
        // Equal row count/order and identical groups make all separators and
        // the surrounding JSON constant. Validate only the replacement rows.
        let mut subset = Notebook {
            groups: book.groups.clone(),
            ..Default::default()
        };
        for &i in changes {
            let mut old = self.book.notes[i].clone();
            old.deferred = Some(self.bodies[&old.id].info.clone());
            subset.notes.push(old);
        }
        let previous = subset.validated_len()?;
        subset.notes = changes.iter().map(|&i| book.notes[i].clone()).collect();
        let updated = subset.validated_len()?;
        let total = self
            .layer
            .bytes
            .checked_sub(previous)
            .ok_or(NotebookError::Corrupt)?
            + updated;
        if total > MAX_NOTEBOOK_BYTES {
            return Err(DomainError::validation("笔记本超过 128 MiB，请先导出并整理").into());
        }
        Ok(total)
    }

    pub(super) fn verify_cache(&self, svc: &NotebookService) -> NotebookResult<()> {
        self.verify_key(svc)?;
        let layer = &self.layer;
        if svc.vault.note_fingerprint(&layer.base)? != layer.stamp
            || (layer.base != layer.head
                && svc.vault.note_fingerprint(&layer.head)? != layer.head_stamp)
        {
            return Err(NotebookError::Corrupt);
        }
        Ok(())
    }

    fn edit(
        mut self,
        svc: &NotebookService,
        book: &Notebook,
        changes: Vec<usize>,
        created: &mut Vec<String>,
    ) -> NotebookResult<i64> {
        self.verify_cache(svc)?;
        self.layer.bytes = self.updated_size(book, &changes)?;
        let mut batch = Some(svc.vault.note_batch()?);
        let mut history = Vec::new();
        for i in changes {
            let n = &book.notes[i];
            let blob = self.blob(svc, n, &mut batch, created)?;
            let prior = self
                .bodies
                .insert(n.id.clone(), blob.clone())
                .ok_or(NotebookError::Corrupt)?;
            let old = &mut self.book.notes[i];
            if prior.reference != blob.reference || n.title != old.title || n.tags != old.tags {
                history.push((old.clone(), prior));
            }
            *old = n.clone();
            old.body = String::new();
            old.deferred = None;
        }
        let mut expired = HashSet::new();
        let mut counts = HashMap::<String, usize>::new();
        history.append(&mut self.versions);
        for (n, b) in history {
            let count = counts.entry(n.id.clone()).or_default();
            *count += 1;
            if *count <= 10 && self.versions.len() < 256 {
                self.versions.push((n, b));
            } else {
                expired.insert(b.reference);
            }
        }
        for (n, b) in &self.versions {
            expired.remove(&b.reference);
            expired.remove(&self.bodies[&n.id].reference);
        }
        // A title-only version may share its body with the live row, even
        // when all history for that row fell off the global limit.
        if !expired.is_empty() {
            for b in self.bodies.values() {
                expired.remove(&b.reference);
            }
        }
        if self.layer.head != self.layer.base {
            expired.insert(self.layer.head.clone());
        }
        let overlay = Overlay {
            revision: book.revision + 1,
            base: self.layer.base.clone(),
            versions: self.versions.clone(),
            rows: self
                .layer
                .touched
                .iter()
                .map(|&i| {
                    let n = &self.book.notes[i];
                    (i, n.clone(), self.bodies[&n.id].clone())
                })
                .collect(),
        };
        let mut raw = MAGIC.to_vec();
        serde_json::to_writer(&mut raw, &overlay).map_err(|_| NotebookError::Corrupt)?;
        let head = svc.stage(&archive::pack(raw)?, created)?;
        self.layer.head_stamp = svc.vault.note_fingerprint(&head)?;
        self.layer.head = head.clone();
        let discard: Vec<_> = expired
            .iter()
            .filter(|r| r.starts_with("note:v1:"))
            .map(String::as_str)
            .collect();
        let rev = svc
            .store
            .publish_notes(&head, book.revision, batch.as_ref(), &discard)?;
        self.book.revision = rev;
        if let Ok(mut cache) = svc.cache.lock() {
            *cache = Some(Arc::new(self));
        }
        for r in expired.iter().filter(|r| r.starts_with("local:v1:")) {
            let _ = svc.vault.delete(r);
        }
        Ok(rev)
    }
}

impl NotebookService {
    pub(in crate::notebook) fn try_incremental(
        &self,
        book: &Notebook,
    ) -> NotebookResult<Option<i64>> {
        if book.notes.len() < MIN_ROWS {
            return Ok(None);
        }
        let mut cache = self.cache.lock().map_err(|_| NotebookError::Corrupt)?;
        let Some(cat) = cache.as_ref() else {
            return Ok(None);
        };
        let Some(changes) = cat.changes(book)? else {
            return Ok(None);
        };
        let mut touched = cat.layer.touched.clone();
        touched.extend(&changes);
        if touched.len() > LIMIT {
            return Ok(None);
        }
        let Some((head, rev)) = self.store.notebook_ref()? else {
            return Err(DomainError::Conflict.into());
        };
        if rev != book.revision || head != cat.layer.head {
            return Err(DomainError::Conflict.into());
        }
        let Some(mut cat) = cache.take().and_then(Arc::into_inner) else {
            return Ok(None);
        };
        drop(cache);
        cat.layer.touched = touched;
        let mut created = Vec::new();
        let result = cat.edit(self, book, changes, &mut created);
        if result.is_err() {
            for reference in created {
                let _ = self.vault.delete(&reference);
            }
        }
        result.map(Some)
    }
}
