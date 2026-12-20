use super::*;
impl NotePage {
    pub(super) fn install(&mut self, book: Notebook, cx: &mut Context<Self>) {
        self.install_with_view(book, None, cx)
    }
    pub(super) fn install_with_view(
        &mut self,
        book: Notebook,
        session: Option<session::Session>,
        cx: &mut Context<Self>,
    ) {
        self.desk.read_job = None;
        self.desk.search_job = None;
        self.notebook = book;
        self.loaded = true;
        self.desk.pages.clear();
        self.desk.section_y.clear();
        self.desk.editors.clear();
        self.desk.bound = None;
        self.desk.recent.clear();
        self.desk.tag = None;
        self.desk.remove_tag = None;
        self.desk.favorites = false;
        self.desk.panel = None;
        self.desk.finding = false;
        self.view = NoteView::Read;
        self.group_filter = None;
        self.checked.clear();
        self.move_open = false;
        self.reset_search(cx);
        if let Some(view) = session {
            view.apply(self)
        } else {
            self.selected = self.visible_notes().first().map(|n| n.id.clone().into());
        }
        self.bind_note(cx);
        cx.notify();
    }

    pub(super) fn fetch(&mut self, cx: &mut Context<Self>) {
        let Some(mut note) = self.current().filter(|n| n.deferred.is_some()).cloned() else {
            return;
        };
        let revision = self.notebook.revision;
        let service = self.service.clone();
        let task = cx.background_executor().spawn(async move {
            service
                .hydrate(revision, std::slice::from_mut(&mut note))
                .map(|_| note)
        });
        self.desk.read_job = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |p, cx| {
                if p.notebook.revision != revision {
                    p.fetch(cx);
                    return;
                }
                match result {
                    Ok(row) => {
                        if let Some(n) = p
                            .current_mut()
                            .filter(|n| n.id == row.id && n.deferred.is_some())
                        {
                            n.body = row.body;
                            n.deferred = None;
                            p.bind_note(cx);
                        }
                    }
                    // The save callback will fetch against its new revision.
                    Err(e) if e.conflict() && p.pending_save.is_some() => {}
                    Err(e) => p.error = Some(e.to_string().into()),
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn bind_body(&mut self, note: &Note, cx: &mut Context<Self>) {
        if self.desk.bound.as_deref() != Some(&note.id) {
            if let Some(old) = self.desk.bound.take() {
                let state = self.body_editor.update(cx, |e, _| e.take_state());
                if self.notebook.notes.iter().any(|n| n.id == old) {
                    self.desk
                        .editors
                        .push_back((old, state, self.desk.scroll.clone()));
                }
            }
            if note.deferred.is_some() {
                self.body_editor.update(cx, |e, cx| e.set_text("", cx));
                self.fetch(cx);
                return;
            }
            let cached = self
                .desk
                .editors
                .iter()
                .position(|(id, _, _)| *id == note.id)
                .and_then(|i| self.desk.editors.remove(i));
            let (_, state, scroll) = cached.unwrap_or_default();
            self.desk.scroll = scroll;
            self.body_editor.update(cx, |e, cx| {
                e.restore(
                    note.body.clone(),
                    state.checked(&note.body),
                    !note.deleted && note.deferred.is_none(),
                    cx,
                )
            });
            self.desk.bound = self.selected.as_ref().map(|id| id.to_string());
            if !note.id.is_empty() {
                self.desk.recent.retain(|id| id != &note.id);
                self.desk.recent.insert(0, note.id.clone());
            }
            self.prune_editors();
        }
        self.body_editor.update(cx, |e, cx| {
            e.set_theme(self.theme, cx);
            e.set_rich_markdown(self.editor_mode == EditorMode::Edit, cx);
            if e.text() != note.body {
                e.set_text(note.body.clone(), cx);
            }
        });
        if self.desk.finding {
            self.find_next(0, cx)
        } else {
            self.body_editor.update(cx, |e, cx| e.note_search("", cx));
        }
        self.schedule_view(cx);
    }

    pub(super) fn prune_editors(&mut self) {
        let ids: std::collections::HashSet<_> =
            self.notebook.notes.iter().map(|n| n.id.as_str()).collect();
        let exists = |id: &String| ids.contains(id.as_str());
        self.desk.pages.retain(|id, _| exists(id));
        self.desk.section_y.retain(|id, _| exists(id));
        self.desk.recent.retain(exists);
        self.desk.editors.retain(|(id, _, _)| exists(id));
        let mut budget = 16 << 20;
        for (_, state, _) in self.desk.editors.iter_mut().rev() {
            state.retain_history(&mut budget);
        }
    }
}
