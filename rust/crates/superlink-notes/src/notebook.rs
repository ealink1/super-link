use std::sync::{Arc, Mutex};
mod archive;
mod catalog;
mod recovery;

use superlink_domain::{DomainError, Notebook};
use superlink_infra::{LocalVault, SecretError, Store, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum NotebookError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Secret(#[from] SecretError),
    #[error(transparent)]
    Domain(#[from] DomainError),
    #[error("笔记本快照损坏")]
    Corrupt,
    #[error("无法读写笔记备份，请检查文件、目录权限及文件名是否已存在")]
    Backup,
    #[error("请输入跨设备备份口令")]
    NeedsPassword,
    #[error("备份口令需至少 12 个字符，最多 1024 字节")]
    Passphrase,
    #[error("备份口令错误，或文件已损坏")]
    Authentication,
    #[error("已保存的笔记快照或本地密钥缺失，请检查工作区或恢复备份")]
    MissingSnapshot,
}

pub type NotebookResult<T> = Result<T, NotebookError>;

/// Owns the encrypted notebook snapshot: validate, seal, then publish the
/// reference under a revision check.
pub struct NotebookService {
    store: Arc<Store>,
    vault: Arc<LocalVault>,
    writer: Mutex<()>,
    session_order: Mutex<u64>,
    cache: Mutex<Option<Arc<catalog::Catalog>>>,
}

impl NotebookService {
    pub fn new(store: Arc<Store>, vault: Arc<LocalVault>) -> Self {
        Self {
            store,
            vault,
            session_order: Mutex::new(0),
            writer: Mutex::new(()),
            cache: Mutex::new(None),
        }
    }

    fn guarded(&self) -> NotebookResult<std::sync::MutexGuard<'_, ()>> {
        self.writer.lock().map_err(|_| NotebookError::Corrupt)
    }

    pub fn load(&self) -> NotebookResult<Notebook> {
        let _lock = self.guarded()?;
        let (_, catalog) = self.catalog()?;
        let mut book = catalog.index();
        catalog.fill(self, &mut book.notes)?;
        book.validate()?;
        Ok(book)
    }

    pub fn load_index(&self) -> NotebookResult<Notebook> {
        let _lock = self.guarded()?;
        let cat = Arc::new(self.catalog()?.1);
        let book = cat.index();
        self.cache
            .lock()
            .map_err(|_| NotebookError::Corrupt)?
            .replace(cat);
        Ok(book)
    }

    /// After a bulk write the UI can drop imported bodies without re-reading
    /// the encrypted catalog. A superseded revision is a cache miss.
    pub fn cached_index(&self, revision: i64) -> Option<Notebook> {
        let cat = self.cache.lock().ok()?.clone()?;
        (cat.book.revision == revision).then(|| cat.index())
    }

    pub fn hydrate(
        &self,
        revision: i64,
        notes: &mut [superlink_domain::Note],
    ) -> NotebookResult<()> {
        if !notes.iter().any(|n| n.deferred.is_some()) {
            return Ok(());
        }
        let _lock = self.guarded()?;
        let cat = self.current_catalog(revision)?;
        cat.fill(self, notes)
    }

    pub fn history(&self, id: &str) -> NotebookResult<Vec<superlink_domain::Note>> {
        let _lock = self.guarded()?;
        self.catalog()?.1.history(self, id)
    }

    pub fn save(&self, notebook: &Notebook) -> NotebookResult<Notebook> {
        let mut snapshot = notebook.clone();
        snapshot.revision = self.save_revision(notebook)?;
        Ok(snapshot)
    }

    pub fn save_revision(&self, notebook: &Notebook) -> NotebookResult<i64> {
        self.commit(notebook, false)
    }

    /// Only after explicit confirmation of a fully decoded, authenticated backup.
    pub fn restore_revision(&self, notebook: &Notebook) -> NotebookResult<i64> {
        if notebook.notes.iter().any(|n| n.deferred.is_some()) {
            return Err(NotebookError::Corrupt);
        }
        self.commit(notebook, true)
    }

    fn commit(&self, notebook: &Notebook, restoring: bool) -> NotebookResult<i64> {
        let _lock = self.guarded()?;
        if !restoring && let Some(revision) = self.try_incremental(notebook)? {
            self.clear_recovery();
            return Ok(revision);
        }
        let bytes = notebook.validated_len()?;
        let (previous, mut cat) = match self.for_publish(notebook, restoring) {
            Ok(data) => data,
            Err(
                NotebookError::MissingSnapshot
                | NotebookError::Corrupt
                | NotebookError::Secret(SecretError::Corrupt),
            ) if restoring => {
                let mut empty = catalog::Catalog::default();
                empty.book.revision = self
                    .store
                    .notebook_ref()?
                    .ok_or(NotebookError::MissingSnapshot)?
                    .1;
                // Do not garbage-collect a damaged index or its unknown children.
                (None, empty)
            }
            Err(e) => return Err(e),
        };
        if cat.book.revision != notebook.revision {
            return Err(DomainError::Conflict.into());
        }
        if restoring {
            cat.verify_reusable(self)?;
        }
        let mut created = Vec::new();
        let result = cat.publish(self, notebook, previous, &mut created, bytes);
        if result.is_err() {
            for reference in created {
                let _ = self.vault.delete(&reference);
            }
        } else {
            self.clear_recovery();
        }
        result
    }

    fn clear_recovery(&self) {
        let _ = self.vault.delete(recovery::DRAFT);
        let _ = self.vault.delete(recovery::SESSION);
    }
}

impl NotebookError {
    pub fn conflict(&self) -> bool {
        matches!(
            self,
            Self::Domain(DomainError::Conflict)
                | Self::Store(StoreError::Domain(DomainError::Conflict))
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use superlink_domain::{Note, NoteGroup};

    struct Fixture {
        dir: std::path::PathBuf,
        service: NotebookService,
    }

    impl Fixture {
        fn new() -> Self {
            let dir =
                std::env::temp_dir().join(format!("superlink-notes-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            let store = Arc::new(Store::open(dir.join("state.db")).unwrap());
            let vault = Arc::new(LocalVault::new(&dir));
            Self {
                dir,
                service: NotebookService::new(store, vault),
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn starts_empty_then_round_trips() {
        let fixture = Fixture::new();
        assert!(fixture.service.load().unwrap().notes.is_empty());
        let notebook = Notebook {
            notes: vec![Note {
                id: "n1".into(),
                title: "周报".into(),
                body: "# 本周".into(),
                ..Default::default()
            }],
            groups: vec![NoteGroup {
                id: "g1".into(),
                name: "工作".into(),
            }],
            revision: 0,
        };
        let saved = fixture.service.save(&notebook).unwrap();
        assert_eq!(saved.revision, 1);
        let loaded = fixture.service.load().unwrap();
        assert_eq!(loaded.notes.len(), 1);
        assert_eq!(loaded.notes[0].title, "周报");
        assert_eq!(loaded.groups[0].name, "工作");
    }

    #[test]
    fn rejects_invalid_notebooks_before_encrypting() {
        let fixture = Fixture::new();
        let notebook = Notebook {
            notes: vec![Note {
                id: "n1".into(),
                body: "x".repeat(superlink_domain::note::MAX_NOTE_BODY + 1),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(fixture.service.save(&notebook).is_err());
    }

    #[test]
    fn missing_snapshot_is_not_an_empty_workspace() {
        let f = Fixture::new();
        f.service.save(&Notebook::default()).unwrap();
        let (reference, revision) = f.service.store.notebook_ref().unwrap().unwrap();
        f.service.vault.delete(&reference).unwrap();
        assert!(matches!(
            f.service.load(),
            Err(NotebookError::MissingSnapshot)
        ));
        assert_eq!(
            f.service.store.notebook_ref().unwrap(),
            Some((reference, revision))
        );
    }

    #[test]
    fn stale_snapshots_conflict() {
        let fixture = Fixture::new();
        let notebook = Notebook {
            notes: vec![Note {
                id: "n1".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let first = fixture.service.save(&notebook).unwrap();
        let stale = Notebook {
            revision: 0,
            ..notebook.clone()
        };
        assert!(fixture.service.save(&stale).is_err());
        assert_eq!(fixture.service.load().unwrap(), first);
        let next = Notebook {
            revision: first.revision,
            ..notebook
        };
        assert_eq!(fixture.service.save(&next).unwrap().revision, 2);
    }
}

#[cfg(test)]
mod scale_tests;
