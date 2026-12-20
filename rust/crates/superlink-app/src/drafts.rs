//! Coalesced, ordered autosave. The UI reads its snapshot and never waits for SQLite.
use crate::autosave::Autosave;
use crate::profiles::ServiceResult;
use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
};
use superlink_domain::Draft;
use superlink_infra::{Store, StoreError};

pub struct DraftService {
    cache: RwLock<HashMap<String, Draft>>,
    writer: Autosave<Option<Draft>>,
}

impl DraftService {
    pub fn new(store: Arc<Store>) -> Self {
        let cache = RwLock::new(
            store
                .open_drafts()
                .unwrap_or_default()
                .into_iter()
                .map(|d| (d.id.clone(), d))
                .collect(),
        );
        let writer = Autosave::new(move |id, draft: &Option<Draft>| {
            match draft {
                Some(draft) => store.save_draft(draft).map(|_| ()),
                None => store.delete_draft(id),
            }
            .map_err(|error| error.to_string())
        });
        Self { cache, writer }
    }

    pub fn for_profile(&self, profile_id: &str) -> Vec<Draft> {
        let mut drafts = self
            .cache
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .filter(|draft| draft.profile_id == profile_id && !draft.closed)
            .cloned()
            .collect::<Vec<_>>();
        drafts.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        drafts
    }
    pub fn list(&self) -> ServiceResult<Vec<Draft>> {
        let mut drafts = self
            .cache
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect::<Vec<_>>();
        drafts.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(drafts)
    }
    pub fn save(&self, draft: &Draft) -> ServiceResult<Draft> {
        if draft.text.len() > 1 << 20 {
            return Err(StoreError::DraftTooLarge.into());
        }
        let mut saved = draft.clone();
        saved.updated_at = Some(chrono::Utc::now());
        let mut cache = self.cache.write().unwrap_or_else(|e| e.into_inner());
        cache.insert(saved.id.clone(), saved.clone());
        self.writer.enqueue(saved.id.clone(), Some(saved.clone()));
        Ok(saved)
    }
    pub fn delete(&self, id: &str) -> ServiceResult<()> {
        let mut cache = self.cache.write().unwrap_or_else(|e| e.into_inner());
        cache.remove(id);
        self.writer.enqueue(id.into(), None);
        Ok(())
    }
    pub fn flush(&self) -> Result<(), String> {
        self.writer.flush()
    }
    pub fn persistence_error(&self) -> Option<String> {
        self.writer.error()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quitting_flushes_the_latest_buffer_and_deleted_tabs_stay_deleted() {
        let dir = std::env::temp_dir().join(format!("sl-drafts-{}", uuid::Uuid::new_v4()));
        let store = Arc::new(Store::open(dir.join("state.db")).unwrap());
        store
            .save_profile(&superlink_domain::Profile {
                id: "profile".into(),
                config: superlink_domain::ConnectionConfig {
                    kind: "sqlite".into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .unwrap();
        {
            let service = DraftService::new(store.clone());
            for i in 0..100 {
                service
                    .save(&Draft {
                        id: "one".into(),
                        profile_id: "profile".into(),
                        text: i.to_string(),
                        ..Default::default()
                    })
                    .unwrap();
            }
            service
                .save(&Draft {
                    id: "deleted".into(),
                    profile_id: "profile".into(),
                    ..Default::default()
                })
                .unwrap();
            service.delete("deleted").unwrap();
        }
        let drafts = store.drafts().unwrap();
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].text, "99");
        drop(store);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unrelated_success_does_not_hide_a_failed_draft_and_flush_retries() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open(dir.path().join("state.db")).unwrap());
        let service = DraftService::new(store.clone());
        let draft = Draft {
            id: "first".into(),
            profile_id: "missing".into(),
            text: "SELECT 1".into(),
            ..Default::default()
        };
        service.save(&draft).unwrap();
        assert!(service.flush().is_err());
        service.delete("unrelated").unwrap();
        assert!(service.flush().is_err());
        assert!(service.persistence_error().is_some());
        store
            .save_profile(&superlink_domain::Profile {
                id: "missing".into(),
                ..Default::default()
            })
            .unwrap();
        service.flush().unwrap();
        assert!(service.persistence_error().is_none());
        assert_eq!(store.drafts().unwrap()[0].text, draft.text);
    }
}
