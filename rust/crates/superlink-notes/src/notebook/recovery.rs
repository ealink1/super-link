use super::*;
const DELTA_DRAFT: &[u8] = b"SLDRAFT\x01";
type DraftChanges = (i64, Vec<(usize, superlink_domain::Note, bool)>);

// Atomic vault replacement, scoped to the workspace lease. Stale drafts never replace a newer revision.
pub(super) const DRAFT: &str = "local:v1:37a21bd0-fcc5-5077-bca7-0a55c4c936ab";
impl NotebookService {
    pub fn checkpoint(&self, book: &Notebook) -> NotebookResult<()> {
        let _lock = self.guarded()?;
        let catalog = self.current_catalog(book.revision)?;
        catalog.verify_key(self)?;
        if catalog.book.revision != book.revision {
            return Err(DomainError::Conflict.into());
        }
        if let Some(changed) = catalog.changes(book)? {
            let rows: Vec<_> = changed
                .iter()
                .map(|&i| (i, &book.notes[i], book.notes[i].deferred.is_some()))
                .collect();
            let mut raw = DELTA_DRAFT.to_vec();
            serde_json::to_writer(&mut raw, &(book.revision, rows))
                .map_err(|_| NotebookError::Corrupt)?;
            self.vault.put_note_bundle(DRAFT, &archive::pack(raw)?)?;
            return Ok(());
        }
        let (copy, missing) = catalog.compact_draft(book)?;
        let raw = serde_json::to_vec(&(book.revision, copy, missing))
            .map_err(|_| NotebookError::Corrupt)?;
        self.vault.put_note_bundle(DRAFT, &archive::pack(raw)?)?;
        Ok(())
    }

    pub fn draft(&self) -> NotebookResult<Option<Notebook>> {
        let _lock = self.guarded()?;
        let raw = match self.vault.get_note_bundle(DRAFT) {
            Ok(data) => archive::unpack(data, usize::MAX)?,
            Err(SecretError::Missing) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        if let Some(data) = raw.strip_prefix(DELTA_DRAFT) {
            let (rev, rows): DraftChanges =
                serde_json::from_slice(data).map_err(|_| NotebookError::Corrupt)?;
            if self.store.notebook_ref()?.map_or(0, |(_, r)| r) != rev {
                return Ok(None);
            }
            let mut book = self.current_catalog(rev)?.index();
            for (i, mut n, deferred) in rows {
                let old = book
                    .notes
                    .get_mut(i)
                    .filter(|old| old.id == n.id)
                    .ok_or(NotebookError::Corrupt)?;
                if deferred {
                    n.deferred = Some(old.deferred.take().ok_or(NotebookError::Corrupt)?);
                }
                *old = n;
            }
            return Ok(Some(book));
        }
        let (rev, mut book, missing): (i64, Notebook, Vec<String>) =
            serde_json::from_slice(&raw).map_err(|_| NotebookError::Corrupt)?;
        let current = self.catalog()?.1.index();
        if rev != current.revision {
            return Ok(None);
        }
        book.revision = rev;
        let mut info: std::collections::HashMap<_, _> = current
            .notes
            .into_iter()
            .map(|n| (n.id, n.deferred))
            .collect();
        let mut ids: std::collections::HashSet<_> = missing.into_iter().collect();
        for n in &mut book.notes {
            if ids.remove(&n.id) {
                n.deferred = Some(info.remove(&n.id).flatten().ok_or(NotebookError::Corrupt)?);
            }
        }
        if !ids.is_empty() {
            return Err(NotebookError::Corrupt);
        }
        Ok(Some(book))
    }

    pub fn discard_draft(&self) -> NotebookResult<()> {
        let _lock = self.guarded()?;
        Ok(self.vault.delete(DRAFT)?)
    }

    pub fn legacy(&self) -> NotebookResult<Option<Notebook>> {
        let _lock = self.guarded()?;
        let cat = self.catalog()?.1;
        let Some(r) = cat.legacy else { return Ok(None) };
        let mut book: Notebook =
            serde_json::from_slice(&self.read_sealed(&r)?).map_err(|_| NotebookError::Corrupt)?;
        book.validate()?;
        book.revision = cat.book.revision;
        Ok(Some(book))
    }
}

// UI state is local, encrypted and bound to an exact revision. It never travels
// in an archive, and an older asynchronous write cannot replace a newer save.
pub(super) const SESSION: &str = "local:v1:42294361-a126-5027-bec4-905635d0da19";
const SESSION_LIMIT: usize = 32 << 20;

impl NotebookService {
    pub fn read_session(&self, revision: i64) -> NotebookResult<Option<Vec<u8>>> {
        let _lock = self.guarded()?;
        let raw = match self.vault.get_note_bundle(SESSION) {
            Ok(raw) => archive::unpack(raw, SESSION_LIMIT)?,
            Err(SecretError::Missing) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let Some((header, body)) = raw.split_at_checked(8) else {
            return Err(NotebookError::Corrupt);
        };
        Ok((header == revision.to_le_bytes()).then(|| body.to_vec()))
    }

    pub fn write_session(&self, revision: i64, order: u64, data: Vec<u8>) -> NotebookResult<()> {
        if data.len() > SESSION_LIMIT - 8 {
            return Err(NotebookError::Corrupt);
        }
        let mut record = Vec::with_capacity(8 + data.len());
        record.extend_from_slice(&revision.to_le_bytes());
        record.extend_from_slice(&data);
        let record = archive::pack(record)?;
        let _lock = self.guarded()?;
        if self.store.notebook_ref()?.map_or(0, |(_, rev)| rev) != revision {
            return Err(DomainError::Conflict.into());
        }
        let mut last = self
            .session_order
            .lock()
            .map_err(|_| NotebookError::Corrupt)?;
        if order <= *last {
            return Ok(());
        }
        self.vault.put_note_bundle(SESSION, &record)?;
        *last = order;
        Ok(())
    }
}
