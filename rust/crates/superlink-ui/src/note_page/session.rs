//! Session snapshots carry no search strings or transfer credentials.
use super::*;
use crate::multiline_editor::EditorState;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Serialize, Deserialize)]
pub(super) struct Session {
    selected: Option<String>,
    #[serde(default)]
    pages: std::collections::HashMap<String, usize>,
    #[serde(default)]
    section_y: std::collections::HashMap<String, f32>,
    mode: EditorMode,
    recent: Vec<String>,
    rows: Vec<(String, EditorState, f32)>,
    sort: usize,
    group: Option<String>,
    sidebar: f32,
    groups: Option<f32>,
    collapsed: bool,
    focus: bool,
    trash: bool,
    list_y: f32,
    groups_y: f32,
}
static ORDER: AtomicU64 = AtomicU64::new(1);
fn scroll_y(scroll: &gpui::ScrollHandle) -> f32 {
    f32::from(scroll.offset().y)
}
fn restore_scroll(scroll: &gpui::ScrollHandle, y: f32) {
    scroll.set_offset(gpui::point(px(0.), px(y.clamp(-1.0e8, 0.))));
}
impl Session {
    pub(super) fn read(service: &NotebookService, revision: i64) -> Result<Option<Self>, ()> {
        service
            .read_session(revision)
            .map_err(|_| ())?
            .map(|raw| serde_json::from_slice(&raw).map_err(|_| ()))
            .transpose()
    }
    pub(super) fn apply(self, p: &mut NotePage) {
        p.desk.pages = self.pages;
        p.desk.section_y = self.section_y;
        p.editor_mode = self.mode;
        p.desk.recent = self.recent;
        p.desk.collapsed = self.collapsed;
        p.desk.focus = self.focus;
        p.sidebar_width = self.sidebar.clamp(200., 480.);
        p.group_list_height = self.groups;
        p.desk.sort = self.sort.min(3);
        p.view = if self.trash {
            NoteView::Trash
        } else {
            NoteView::Read
        };
        p.group_filter = self
            .group
            .filter(|id| id.is_empty() || p.notebook.groups.iter().any(|g| g.id == *id));
        p.selected = self.selected.map(Into::into);
        if !p.current().is_some_and(|n| p.matches(n)) {
            p.selected = p.visible_notes().first().map(|n| n.id.clone().into());
        }
        for (id, state, y) in self.rows.into_iter().rev() {
            let scroll = gpui::ScrollHandle::new();
            restore_scroll(&scroll, y);
            p.desk.editors.push_back((id, state, scroll));
        }
        p.prune_editors();
        restore_scroll(&p.notes_scroll.handle, self.list_y);
        restore_scroll(&p.groups_scroll.handle, self.groups_y);
    }
}

impl NotePage {
    fn view_snapshot(&self, cx: &Context<Self>) -> Session {
        let mut rows = Vec::new();
        let mut budget = 4 << 20;
        let mut add = |id: &str, mut state: EditorState, scroll: &gpui::ScrollHandle| {
            if rows.len() < 256 {
                state.retain_history(&mut budget);
                rows.push((id.to_owned(), state, scroll_y(scroll)));
            }
        };
        if let Some(id) = &self.desk.bound
            && self.notebook.notes.iter().any(|n| n.id == *id)
        {
            add(
                id,
                self.body_editor.read(cx).snapshot_state(),
                &self.desk.scroll,
            );
        }
        for (id, state, scroll) in self.desk.editors.iter().rev().take(256) {
            add(id, state.clone(), scroll);
        }
        Session {
            selected: self.selected.as_ref().map(|id| id.to_string()),
            mode: self.editor_mode,
            pages: self.desk.pages.clone(),
            section_y: self.desk.section_y.clone(),
            rows,
            recent: self.desk.recent.iter().take(1024).cloned().collect(),
            sort: self.desk.sort,
            group: self.group_filter.clone(),
            sidebar: self.sidebar_width,
            groups: self.group_list_height,
            collapsed: self.desk.collapsed,
            focus: self.desk.focus,
            trash: self.view == NoteView::Trash,
            list_y: scroll_y(&self.notes_scroll.handle),
            groups_y: scroll_y(&self.groups_scroll.handle),
        }
    }

    pub(super) fn persist_view(&self, cx: &Context<Self>) -> gpui::Task<Result<(), String>> {
        if !self.loaded
            || self.dirty
            || self.desk.panel == Some(Panel::Draft)
            || self.notebook.revision == 0
        {
            return gpui::Task::ready(Ok(()));
        }
        let order = ORDER.fetch_add(1, Ordering::Relaxed);
        let view = self.view_snapshot(cx);
        let revision = self.notebook.revision;
        let service = self.service.clone();
        cx.background_executor().spawn(async move {
            let bytes = serde_json::to_vec(&view).map_err(|_| "无法编码笔记编辑状态".to_owned())?;
            service
                .write_session(revision, order, bytes)
                .map_err(|e| format!("笔记内容已保存，编辑状态写入失败 · {e}"))
        })
    }

    pub(super) fn schedule_view(&mut self, cx: &mut Context<Self>) {
        if self.closing || !self.loaded || self.dirty || self.desk.save_view.is_some() {
            return;
        }
        self.desk.save_view = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(900))
                .await;
            let Ok(job) = this.update(cx, |p, cx| {
                p.desk.save_view = None;
                p.persist_view(cx)
            }) else {
                return;
            };
            if let Err(msg) = job.await {
                let _ = this.update(cx, |p, cx| {
                    if !p.dirty && !p.closing {
                        p.notice = Some(msg.into());
                        cx.notify()
                    }
                });
            }
        }));
    }
}
