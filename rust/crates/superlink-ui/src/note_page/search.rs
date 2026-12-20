use super::*;
use std::collections::{HashMap, HashSet};

/// Match all groups once per query. Editing one note only retests that note.
#[derive(Default)]
pub(super) struct Filter {
    pub(super) needle: String,
    hits: HashSet<String>,
    pub(super) snippets: HashMap<String, String>,
}

impl Filter {
    pub fn is_empty(&self) -> bool {
        self.needle.is_empty()
    }
    pub fn reset(&mut self, text: &str, notes: &[Note]) {
        self.needle = text.trim().to_lowercase();
        self.hits.clear();
        self.snippets.clear();
        if !self.is_empty() {
            for n in notes {
                self.refresh(n);
            }
        }
    }

    pub fn refresh(&mut self, note: &Note) {
        if self.is_empty() {
            return;
        }
        let body = note.body.to_lowercase().contains(&self.needle);
        if body
            || note.title.to_lowercase().contains(&self.needle)
            || note.tags.to_lowercase().contains(&self.needle)
        {
            self.hits.insert(note.id.clone());
            self.snippets.insert(
                note.id.clone(),
                super::note_list::snippet(&note.body, if body { &self.needle } else { "" }),
            );
        } else {
            self.hits.remove(&note.id);
            self.snippets.remove(&note.id);
        }
    }

    fn scan(
        service: &NotebookService,
        mut source: Notebook,
        needle: String,
        token: std::sync::Weak<()>,
    ) -> Result<Option<Self>, superlink_app::NotebookError> {
        let mut filter = Self {
            needle,
            ..Default::default()
        };
        // Release each batch before reading the next, even if every note matches.
        for batch in source.notes.chunks_mut(8) {
            if token.upgrade().is_none() {
                return Ok(None);
            }
            service.hydrate(source.revision, batch)?;
            for n in batch {
                filter.refresh(n);
                n.body = String::new();
            }
        }
        Ok(Some(filter))
    }
    pub fn includes(&self, note: &Note, trash: bool) -> bool {
        note.deleted == trash && (self.is_empty() || self.hits.contains(&note.id))
    }
    pub fn counts<'a>(
        &self,
        notes: impl IntoIterator<Item = &'a Note>,
        trash: bool,
    ) -> (usize, HashMap<&'a str, usize>) {
        let mut total = 0;
        let mut groups = HashMap::new();
        for note in notes.into_iter().filter(|note| self.includes(note, trash)) {
            total += 1;
            *groups.entry(note.group_id.as_str()).or_default() += 1;
        }
        (total, groups)
    }
}

impl NotePage {
    pub(super) fn filter_notes(&mut self, text: &str, cx: &mut Context<Self>) {
        let needle = text.trim().to_lowercase();
        self.desk.search_job = None;
        if needle.is_empty() {
            self.query.reset("", &[]);
            self.finish_filter(cx);
            return;
        }
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        let worker_token = owner.clone();
        let job = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(125))
                .await;
            let Ok((svc, book, change)) =
                this.update(cx, |p, _| (p.service.clone(), p.notebook.clone(), p.change))
            else {
                return;
            };
            let rev = book.revision;
            let result = cx
                .background_executor()
                .spawn(async move { Filter::scan(&svc, book, needle, worker_token) })
                .await;
            let _ = this.update(cx, |p, cx| {
                // A cancelled scan must not clear the task for a newer query.
                if owner.upgrade().is_none() {
                    return;
                }
                p.desk.search_job = None;
                // SQLite can publish before the save callback adopts its revision.
                // Retry only our own in-flight write, never a persistent conflict.
                let publishing =
                    p.pending_save.is_some() && result.as_ref().is_err_and(|e| e.conflict());
                if p.change != change || p.notebook.revision != rev || publishing {
                    let text = p.search.read(cx).text().to_owned();
                    p.filter_notes(&text, cx);
                    return;
                }
                match result {
                    Ok(Some(filter)) => {
                        p.query = filter;
                        p.finish_filter(cx);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        p.error = Some(e.to_string().into());
                        cx.notify();
                    }
                }
            });
        });
        self.desk.search_job = Some((token, job));
        cx.notify();
    }
    fn finish_filter(&mut self, cx: &mut Context<Self>) {
        self.prune_checked();
        self.move_open = false;
        self.delete_confirm = None;
        self.batch_delete = None;
        self.notes_scroll.handle.set_offset(Default::default());
        if !self.current().is_some_and(|note| self.matches(note)) {
            self.selected = self
                .visible_notes()
                .first()
                .map(|note| note.id.clone().into());
            self.bind_note(cx);
        }
        cx.notify();
    }
    pub(super) fn reset_search(&mut self, cx: &mut Context<Self>) {
        self.desk.search_job = None;
        self.query.reset("", &[]);
        self.search.update(cx, |editor, cx| editor.set_text("", cx));
        self.notes_scroll.handle.set_offset(Default::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_tracks_changes_groups_and_trash() {
        let mut notes = [
            Note {
                id: "1".into(),
                title: "周报".into(),
                tags: "Rust".into(),
                ..Default::default()
            },
            Note {
                id: "2".into(),
                body: "RUST 笔记".into(),
                group_id: "g".into(),
                ..Default::default()
            },
            Note {
                id: "3".into(),
                title: "Rust".into(),
                deleted: true,
                ..Default::default()
            },
        ];
        let mut search = Filter::default();
        search.reset("  rust ", &notes);
        assert_eq!(
            search.counts(&notes, false),
            (2, HashMap::from([("", 1), ("g", 1)]))
        );
        assert_eq!(search.counts(&notes, true).0, 1);
        notes[1].body.clear();
        search.refresh(&notes[1]);
        assert_eq!(search.counts(&notes, false).0, 1);
        search.reset("周报", &notes);
        assert!(search.includes(&notes[0], false));
        search.reset("", &notes);
        assert_eq!(search.counts(&notes, false).0, 2);
    }

    #[test]
    fn compare_group_counts() {
        use std::time::Instant;
        let notes: Vec<_> = (0..300)
            .map(|i| Note {
                id: i.to_string(),
                group_id: (i % 50).to_string(),
                body: format!(
                    "{}{}",
                    "a".repeat(19_000),
                    if i % 3 == 0 { "DEMO" } else { "" }
                ),
                ..Default::default()
            })
            .collect();
        let groups: Vec<_> = (0..50).map(|i| i.to_string()).collect();
        let start = Instant::now();
        let old: Vec<_> = groups
            .iter()
            .map(|group| {
                notes
                    .iter()
                    .filter(|n| {
                        format!("{} {} {}", n.title, n.body, n.tags)
                            .to_lowercase()
                            .contains("demo")
                            && &n.group_id == group
                    })
                    .count()
            })
            .collect();
        let before = start.elapsed();
        let start = Instant::now();
        let mut filter = Filter::default();
        filter.reset("demo", &notes);
        let (total, counts) = filter.counts(&notes, false);
        let after = start.elapsed();
        assert_eq!(total, 100);
        assert_eq!(
            old,
            groups
                .iter()
                .map(|g| counts[g.as_str()])
                .collect::<Vec<_>>()
        );
        eprintln!("300 notes, 50 groups: {before:?} -> {after:?}");
    }
}
