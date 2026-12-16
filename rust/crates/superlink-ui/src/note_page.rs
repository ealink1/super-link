//! Encrypted notebook workspace. Edits are debounced and persisted off the UI thread.
use crate::{editor::SqlEditor, icons, multiline_editor::SqlTextEditor, theme::Theme};
use gpui::{
    AnyElement, Context, Entity, Focusable, FontWeight, KeyDownEvent, Render, SharedString, Window,
    div, prelude::*, px,
};
use std::sync::Arc;
use superlink_app::NotebookService;
use superlink_domain::{Note, Notebook};
mod content;
mod deletion;
mod editing;
mod files;
mod groups;
mod layout;
mod navigation;
mod note_list;
mod persistence;
mod preview;
mod resize;
pub(crate) mod settings;
mod sidebar;
mod toolbar;
use preview::{markdown_blocks, stamp, trimmed};
const PREVIEW_BYTES: usize = 256 << 10;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteView {
    Read,
    Trash,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditorMode {
    Edit,
    Source,
    Preview,
    Split,
}

#[derive(Clone)]
struct PendingMove {
    ids: Vec<String>,
    group_id: String,
    group_name: String,
}

pub struct NotePage {
    service: Arc<NotebookService>,
    theme: Theme,
    notebook: Notebook,
    search: Entity<SqlEditor>,
    query: String,
    selected: Option<SharedString>,
    view: NoteView,
    /// 当前分组筛选。`None` 是「全部笔记」，`Some("")` 是默认分组，
    /// 这样才能单独筛选默认分组——旧实现用空串同时表示两者，点了没反应。
    group_filter: Option<String>,
    notice: Option<SharedString>,
    error: Option<SharedString>,
    body_editor: Entity<SqlTextEditor>,
    title_editor: Entity<SqlEditor>,
    tags_editor: Entity<SqlEditor>,
    editor_mode: EditorMode,
    dirty: bool,
    saving: bool,
    closing: bool,
    pending_save: Option<persistence::PendingSave>,
    loaded: bool,
    change: u64,
    sidebar_width: f32,
    group_list_height: Option<f32>,
    resize_drag: Option<resize::Drag>,
    groups_scroll: crate::vertical_scrollbar::VerticalScrollbar,
    notes_scroll: crate::vertical_scrollbar::VerticalScrollbar,
    groups_open: bool,
    group_focus_pending: bool,
    group_error: Option<SharedString>,
    group_editor: Entity<SqlEditor>,
    renaming_group: Option<String>,
    move_open: bool,
    delete_confirm: Option<SharedString>,
    group_delete_confirm: Option<String>,
    /// 多选中的笔记 id；只保留当前视图可见的笔记。
    checked: std::collections::HashSet<String>,
    batch_delete: Option<Vec<String>>,
    move_confirm: Option<PendingMove>,
    export_confirm: Option<Vec<String>>,
    delete_focus: gpui::FocusHandle,
}

impl NotePage {
    pub fn new(service: Arc<NotebookService>, theme: Theme, cx: &mut Context<Self>) -> Self {
        let page = cx.entity().downgrade();
        let search = cx.new(SqlEditor::new);
        search.update(cx, |e, cx| {
            e.set_placeholder("搜索笔记…", cx);
            let page = page.clone();
            e.set_on_change(
                move |text, app| {
                    let page = page.clone();
                    let text = text.to_string();
                    app.defer(move |app| {
                        let _ = page.update(app, |this, cx| {
                            this.query = text;
                            this.prune_checked();
                            if this.checked.is_empty() {
                                this.move_open = false;
                            }
                            cx.notify();
                        });
                    });
                },
                cx,
            );
        });
        let body_editor = cx.new(|cx| {
            let mut e = SqlTextEditor::new(cx);
            e.set_plain(true, cx);
            e.set_rich_markdown(true, cx);
            e.set_theme(theme, cx);
            e.set_placeholder("开始记录…", cx);
            e
        });
        let title_editor = cx.new(SqlEditor::new);
        let tags_editor = cx.new(SqlEditor::new);
        for (editor, field) in [
            (title_editor.clone(), "title"),
            (tags_editor.clone(), "tags"),
        ] {
            let page = page.clone();
            editor.update(cx, |e, cx| {
                e.set_placeholder(
                    if field == "title" {
                        "无标题笔记"
                    } else {
                        "标签，逗号分隔"
                    },
                    cx,
                );
                e.set_on_change(
                    move |text, app| {
                        let page = page.clone();
                        let text = text.to_string();
                        app.defer(move |app| {
                            let _ = page.update(app, |this, cx| this.update_note(field, text, cx));
                        });
                    },
                    cx,
                );
            });
        }
        body_editor.update(cx, |e, cx| {
            let page = page.clone();
            e.set_on_change(
                move |text, app| {
                    let page = page.clone();
                    let text = text.to_string();
                    app.defer(move |app| {
                        let _ = page.update(app, |this, cx| this.update_note("body", text, cx));
                    });
                },
                cx,
            );
        });
        let task_service = service.clone();
        let task = cx
            .background_executor()
            .spawn(async move { task_service.load() });
        cx.spawn(async move |this, cx| {
            let loaded = task.await;
            let _ = this.update(cx, |this, cx| {
                match loaded {
                    Ok(book) => {
                        this.loaded = true;
                        this.notebook = book;
                        this.selected = this
                            .notebook
                            .notes
                            .iter()
                            .find(|n| !n.deleted)
                            .map(|n| n.id.clone().into());
                        this.bind_note(cx);
                    }
                    Err(e) => this.error = Some(e.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
        Self {
            service,
            theme,
            notebook: Notebook::default(),
            search,
            query: String::new(),
            selected: None,
            view: NoteView::Read,
            group_filter: None,
            notice: None,
            error: None,
            body_editor,
            title_editor,
            tags_editor,
            editor_mode: EditorMode::Edit,
            dirty: false,
            saving: false,
            closing: false,
            pending_save: None,
            loaded: false,
            change: 0,
            sidebar_width: 280.,
            group_list_height: None,
            resize_drag: None,
            groups_scroll: Default::default(),
            notes_scroll: Default::default(),
            groups_open: false,
            group_focus_pending: false,
            group_error: None,
            group_editor: cx.new(|cx| {
                let mut editor = SqlEditor::new(cx);
                editor.set_placeholder("分组名称", cx);
                editor
            }),
            renaming_group: None,
            move_open: false,
            delete_confirm: None,
            group_delete_confirm: None,
            checked: Default::default(),
            batch_delete: None,
            move_confirm: None,
            export_confirm: None,
            delete_focus: cx.focus_handle(),
        }
    }
    pub(crate) fn save_document(&mut self, cx: &mut Context<Self>) {
        self.save(cx);
    }
    pub(crate) fn resume_after_quit_error(&mut self, error: String, cx: &mut Context<Self>) {
        self.closing = false;
        self.error = Some(error.into());
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        self.body_editor.update(cx, |e, cx| e.set_theme(theme, cx));
        cx.notify();
    }
    /// 只看视图（阅读/回收站）与搜索词，不看分组，用于分组计数。
    fn in_view(&self, note: &Note) -> bool {
        let needle = self.query.to_lowercase();
        note.deleted == (self.view == NoteView::Trash)
            && (needle.is_empty()
                || format!("{} {} {}", note.title, note.body, note.tags)
                    .to_lowercase()
                    .contains(&needle))
    }

    fn in_group_filter(&self, note: &Note) -> bool {
        match self.group_filter.as_deref() {
            None => true,
            Some("") => note.group_id.is_empty(),
            Some(id) => note.group_id == id,
        }
    }

    fn matches(&self, note: &Note) -> bool {
        self.in_view(note) && self.in_group_filter(note)
    }

    /// 当前可见的笔记，最近修改的排在前面。
    fn visible_notes(&self) -> Vec<&Note> {
        let mut notes: Vec<&Note> = self
            .notebook
            .notes
            .iter()
            .filter(|note| self.matches(note))
            .collect();
        notes.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        notes
    }

    fn checked_visible_ids(&self) -> Vec<String> {
        self.visible_notes()
            .into_iter()
            .filter(|note| self.checked.contains(&note.id))
            .map(|note| note.id.clone())
            .collect()
    }

    fn prune_checked(&mut self) {
        let visible: std::collections::HashSet<String> = self
            .visible_notes()
            .into_iter()
            .map(|note| note.id.clone())
            .collect();
        self.checked.retain(|id| visible.contains(id));
    }

    fn toggle_note_checked(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.checked.remove(id) {
            self.checked.insert(id.to_string());
        }
        if self.checked_visible_ids().is_empty() {
            self.move_open = false;
        }
        cx.notify();
    }

    fn set_all_visible_checked(&mut self, checked: bool, cx: &mut Context<Self>) {
        if checked {
            let ids: Vec<String> = self
                .visible_notes()
                .into_iter()
                .map(|note| note.id.clone())
                .collect();
            self.checked.extend(ids);
        } else {
            self.checked.clear();
        }
        if self.checked.is_empty() {
            self.move_open = false;
        }
        cx.notify();
    }

    fn clear_checked(&mut self, cx: &mut Context<Self>) {
        if self.checked.is_empty() && !self.move_open {
            return;
        }
        self.checked.clear();
        self.move_open = false;
        cx.notify();
    }

    /// 分组计数跟随当前视图与搜索词，但不受分组筛选影响，
    /// 否则选中一个分组后其余分组会全部显示 0。
    fn counted(&self, group: Option<&str>) -> usize {
        self.notebook
            .notes
            .iter()
            .filter(|note| self.in_view(note))
            .filter(|note| match group {
                None => true,
                Some("") => note.group_id.is_empty(),
                Some(id) => note.group_id == id,
            })
            .count()
    }

    /// 新建笔记与导入落到的分组。
    fn target_group(&self) -> String {
        self.group_filter.clone().unwrap_or_default()
    }

    fn select_group(&mut self, group: Option<String>, cx: &mut Context<Self>) {
        if self.group_filter == group {
            return;
        }
        self.group_filter = group;
        self.prune_checked();
        self.move_open = false;
        // 筛选后原选中项可能已不可见，落到列表第一篇。
        if !self.current().is_some_and(|note| self.matches(note)) {
            self.selected = self.visible_notes().first().map(|n| n.id.clone().into());
            self.bind_note(cx);
        }
        self.notice = None;
        self.delete_confirm = None;
        self.batch_delete = None;
        cx.notify();
    }

    fn group_name(&self, id: &str) -> String {
        self.notebook
            .groups
            .iter()
            .find(|g| g.id == id)
            .map(|g| g.name.clone())
            .unwrap_or_else(|| "默认分组".into())
    }
    fn select(&mut self, id: &str, cx: &mut Context<Self>) {
        self.selected = Some(id.to_string().into());
        self.notice = None;
        self.delete_confirm = None;
        self.batch_delete = None;
        self.bind_note(cx);
        cx.notify();
    }
    fn new_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.loaded {
            return;
        }
        let id = uuid::Uuid::new_v4().to_string();
        self.notebook.notes.push(Note {
            id: id.clone(),
            title: String::new(),
            group_id: self.target_group(),
            updated_at: Some(chrono::Utc::now()),
            ..Default::default()
        });
        self.selected = Some(id.into());
        self.checked.clear();
        self.move_open = false;
        self.view = NoteView::Read;
        self.query.clear();
        self.search.update(cx, |e, cx| e.set_text("", cx));
        self.bind_note(cx);
        // 新建后直接进标题输入，省掉「先点一下标题框」这一步。
        self.title_editor
            .update(cx, |editor, cx| editor.select_all_text(cx));
        self.title_editor.read(cx).focus_handle(cx).focus(window);
        self.changed(cx);
    }
    fn toggle_trash(&mut self, cx: &mut Context<Self>) {
        self.view = if self.view == NoteView::Trash {
            NoteView::Read
        } else {
            NoteView::Trash
        };
        self.group_filter = None;
        self.prune_checked();
        self.move_open = false;
        self.delete_confirm = None;
        self.batch_delete = None;
        self.selected = self
            .visible_notes()
            .first()
            .map(|note| note.id.clone().into());
        self.notice = None;
        self.bind_note(cx);
        cx.notify();
    }
    /// 移到回收站，并把选中项落到相邻的一篇，避免编辑区突然空白。
    fn delete_current(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected.as_ref().map(|id| id.to_string()) else {
            return;
        };
        let index = self
            .visible_notes()
            .iter()
            .position(|note| note.id == id)
            .unwrap_or(0);
        if let Some(note) = self.notebook.notes.iter_mut().find(|n| n.id == id) {
            note.deleted = true;
            note.updated_at = Some(chrono::Utc::now());
        }
        self.checked.remove(&id);
        self.selected = {
            let remaining = self.visible_notes();
            remaining
                .get(index.min(remaining.len().saturating_sub(1)))
                .map(|note| note.id.clone().into())
        };
        self.bind_note(cx);
        self.changed(cx);
    }
    fn set_deleted(&mut self, deleted: bool, cx: &mut Context<Self>) {
        if let Some(note) = self.current_mut() {
            note.deleted = deleted;
            note.updated_at = Some(chrono::Utc::now());
        }
        self.prune_checked();
        self.changed(cx);
        self.selected = None;
        self.bind_note(cx);
    }
    fn current(&self) -> Option<&Note> {
        self.selected
            .as_ref()
            .and_then(|id| self.notebook.notes.iter().find(|n| n.id == id.as_str()))
    }
    fn current_mut(&mut self) -> Option<&mut Note> {
        let id = self.selected.as_ref()?.to_string();
        self.notebook.notes.iter_mut().find(|n| n.id == id)
    }
}
