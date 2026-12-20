//! Encrypted notebook workspace. Edits are debounced and persisted off the UI thread.
use crate::{editor::SqlEditor, icons, multiline_editor::SqlTextEditor, theme::Theme};
use gpui::{
    AnyElement, Context, Entity, Focusable, FontWeight, KeyDownEvent, Render, SharedString, Window,
    div, prelude::*, px,
};
use std::sync::Arc;
use superlink_app::NotebookService;
use superlink_domain::{Note, Notebook};
mod code;
mod content;
mod desk;
mod find;
mod loading;
mod protect;
mod session;
mod tools;
mod transfer;
use desk::Panel;
mod deletion;
mod editing;
mod files;
mod groups;
mod layout;
mod navigation;
mod note_list;
mod pages;
mod persistence;
mod preview;
mod resize;
mod search;
pub(crate) mod settings;
mod sidebar;
mod toolbar;
use preview::stamp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteView {
    Read,
    Trash,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
    desk: desk::Desk,
    find: Entity<SqlEditor>,
    replacement: Entity<SqlEditor>,
    tag_edit: Entity<SqlEditor>,
    search: Entity<SqlEditor>,
    query: search::Filter,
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
    preview: preview::Preview,
    dirty: bool,
    debounce: Option<gpui::Task<()>>,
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
                            if this.search.read(cx).text() == text && !this.closing {
                                this.filter_notes(&text, cx);
                            }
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
        title_editor.update(cx, |e, cx| e.set_placeholder("无标题笔记", cx));
        tags_editor.update(cx, |e, cx| e.set_placeholder("标签，逗号分隔", cx));
        cx.observe(&body_editor, |page, editor, cx| {
            let e = editor.read(cx);
            let position = (e.selection(), e.note_fraction().to_bits());
            if page.desk.position != position {
                page.desk.position = position;
                page.schedule_view(cx);
            }
        })
        .detach();
        let task_service = service.clone();
        let task = cx.background_executor().spawn(async move {
            task_service.load_index().map(|book| {
                let view = session::Session::read(&task_service, book.revision);
                (book, task_service.draft(), view)
            })
        });
        cx.spawn(async move |this, cx| {
            let loaded = task.await;
            let _ = this.update(cx, |this, cx| {
                match loaded {
                    Ok((book, draft, view)) => {
                        let failed = view.is_err();
                        this.install_with_view(book, view.ok().flatten(), cx);
                        if failed {
                            this.notice = Some("上次编辑状态不可用，已使用默认布局".into());
                        }
                        match draft {
                            Ok(Some(d)) => {
                                this.desk.incoming = Some(d);
                                this.desk.panel = Some(Panel::Draft);
                            }
                            Err(e) => this.error = Some(format!("恢复草稿读取失败 · {e}").into()),
                            _ => {}
                        }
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
            desk: Default::default(),
            find: cx.new(|cx| {
                let mut e = SqlEditor::new(cx);
                e.set_placeholder("查找正文", cx);
                let target = page.clone();
                e.set_on_run(
                    move |_, app| {
                        let target = target.clone();
                        app.defer(move |app| {
                            let _ = target.update(app, |p, cx| p.find_next(1, cx));
                        });
                    },
                    cx,
                );
                e.set_on_change(
                    move |_, app| {
                        let page = page.clone();
                        app.defer(move |app| {
                            let _ = page.update(app, |p, cx| p.find_next(0, cx));
                        });
                    },
                    cx,
                );
                e
            }),
            replacement: cx.new(|cx| {
                let mut e = SqlEditor::new(cx);
                e.set_placeholder("替换为", cx);
                e
            }),
            tag_edit: cx.new(|cx| {
                let mut e = SqlEditor::new(cx);
                e.set_placeholder("新标签名", cx);
                e
            }),
            search,
            query: Default::default(),
            selected: None,
            view: NoteView::Read,
            group_filter: None,
            notice: None,
            error: None,
            body_editor,
            title_editor,
            tags_editor,
            editor_mode: EditorMode::Edit,
            preview: Default::default(),
            dirty: false,
            debounce: None,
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
                editor.set_placeholder("分组或路径，如 工作/项目", cx);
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
    fn in_group_filter(&self, note: &Note) -> bool {
        match self.group_filter.as_deref() {
            None => true,
            Some("") => note.group_id.is_empty(),
            Some(id) => {
                note.group_id == id
                    || self
                        .notebook
                        .groups
                        .iter()
                        .find(|g| g.id == id)
                        .is_some_and(|parent| {
                            self.notebook
                                .groups
                                .iter()
                                .find(|g| g.id == note.group_id)
                                .is_some_and(|g| navigation::is_child(&parent.name, &g.name))
                        })
            }
        }
    }

    fn matches(&self, note: &Note) -> bool {
        self.query.includes(note, self.view == NoteView::Trash)
            && self.in_group_filter(note)
            && self.smart_match(note)
    }

    /// 当前可见的笔记，最近修改的排在前面。
    fn visible_notes(&self) -> Vec<&Note> {
        self.visible_rows()
            .into_iter()
            .map(|i| &self.notebook.notes[i])
            .collect()
    }

    fn visible_rows(&self) -> Vec<usize> {
        let allowed = self.group_filter.as_ref().map(|id| {
            let parent = self.group_name(id);
            let mut groups = std::collections::HashSet::from([id.as_str()]);
            if !id.is_empty() {
                groups.extend(
                    self.notebook
                        .groups
                        .iter()
                        .filter(|g| navigation::is_child(&parent, &g.name))
                        .map(|g| g.id.as_str()),
                );
            }
            groups
        });
        let mut notes: Vec<_> = self
            .notebook
            .notes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                (self.query.includes(n, self.view == NoteView::Trash)
                    && self.smart_match(n)
                    && allowed
                        .as_ref()
                        .is_none_or(|groups| groups.contains(n.group_id.as_str())))
                .then_some(i)
            })
            .collect();
        let mut ranks = std::collections::HashMap::new();
        if self.desk.sort == 2 {
            ranks.extend(
                self.desk
                    .recent
                    .iter()
                    .enumerate()
                    .map(|(i, id)| (id.as_str(), i)),
            );
        }
        let rank = |n: &Note| ranks.get(n.id.as_str()).copied().unwrap_or(usize::MAX);
        notes.sort_unstable_by(|&i, &j| {
            let (a, b) = (&self.notebook.notes[i], &self.notebook.notes[j]);
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| match self.desk.sort {
                    1 => a.title.cmp(&b.title),
                    2 => rank(a).cmp(&rank(b)),
                    3 => a.updated_at.cmp(&b.updated_at),
                    _ => b.updated_at.cmp(&a.updated_at),
                })
                .then_with(|| a.id.cmp(&b.id))
        });
        notes
    }

    fn checked_visible_ids(&self) -> Vec<String> {
        if self.checked.is_empty() {
            return Vec::new();
        }
        self.visible_notes()
            .into_iter()
            .filter(|note| self.checked.contains(&note.id))
            .map(|note| note.id.clone())
            .collect()
    }

    fn prune_checked(&mut self) {
        if self.checked.is_empty() {
            return;
        }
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

    /// 新建笔记与导入落到的分组。
    fn target_group(&self) -> String {
        self.group_filter.clone().unwrap_or_default()
    }

    fn select_group(&mut self, group: Option<String>, cx: &mut Context<Self>) {
        if self.group_filter == group {
            return;
        }
        self.group_filter = group;
        self.notes_scroll.handle.set_offset(Default::default());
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
        if self.selected.as_ref().map(|s| s.as_str()) == Some(id) {
            return;
        }
        self.selected = Some(id.to_string().into());
        self.notice = None;
        self.delete_confirm = None;
        self.batch_delete = None;
        self.bind_note(cx);
        cx.notify();
    }
    fn new_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.loaded || self.closing {
            return;
        }
        if self.notebook.notes.len() >= superlink_domain::note::MAX_NOTES {
            self.error = Some("笔记已达 10000 篇，请先清理回收站".into());
            cx.notify();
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
        self.desk.favorites = false;
        self.desk.tag = None;
        self.selected = Some(id.into());
        self.checked.clear();
        self.move_open = false;
        self.view = NoteView::Read;
        self.reset_search(cx);
        if self.editor_mode == EditorMode::Preview {
            self.set_mode(EditorMode::Edit, cx);
        }
        self.bind_note(cx);
        // 新建后直接进标题输入，省掉「先点一下标题框」这一步。
        self.title_editor
            .update(cx, |editor, cx| editor.select_all_text(cx));
        self.title_editor.read(cx).focus_handle(cx).focus(window);
        self.changed(cx);
    }
    fn toggle_trash(&mut self, cx: &mut Context<Self>) {
        self.desk.favorites = false;
        self.desk.tag = None;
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
        self.selected = self
            .visible_notes()
            .first()
            .map(|note| note.id.clone().into());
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

#[cfg(feature = "note-check")]
mod native_check;
