//! SQL workspace: query tabs, toolbar, statement input and a result table.

mod part_new;
mod part_saved_panel;
mod part_toolbar;
mod workspace_tabs;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, Entity, FontWeight, Render, SharedString, Window, div, prelude::*, px,
};
use serde_json::Value;
use superlink_app::{
    DraftService, HistoryService, ProfileService, QueryService, SavedQueryService, SettingsService,
    placeholder_count,
};
use superlink_domain::{Draft, History, Profile, ResultSet, SavedQuery};

use crate::connection_form::ConnectionForm;
use crate::editor::SqlEditor;
use crate::icons;
use crate::multiline_editor::SqlTextEditor;
use crate::theme::Theme;
use superlink_sql::CompletionTable;

mod controls;
mod detached;
mod execution;
mod insights;
mod manual;
mod result_tools;
mod tools;
pub(crate) use execution::TaskInfo;
mod run_mode;
use run_mode::{Review, RunMode};
mod exporting;
mod grid;
mod grid_rows;
mod library;
mod limit_picker;
mod protocols;
mod scope_picker;

const DISPLAY_ROWS: usize = 300;
/// 与表工作台复用有界的列宽估算参数。
pub(crate) use crate::table_layout::{COLUMN_SAMPLE_ROWS, COLUMN_WIDTH_MAX, COLUMN_WIDTH_MIN};
/// 行号列固定宽度。
pub(crate) const ROW_NUMBER_WIDTH: f32 = 52.0;
const HISTORY_WIDTH: f32 = 300.0;
/// 工具栏库名按钮宽度；弹层共享同一左缘。
pub(crate) const SCOPE_BUTTON_WIDTH: f32 = 150.0;
/// 工具栏连接按钮定宽：图标 + 名称 + 箭头，长名称省略号截断。
pub(crate) const PROFILE_PILL_WIDTH: f32 = 150.0;
const SAVED_WIDTH: f32 = 320.0;

#[derive(Default)]
struct TabView {
    editor: crate::multiline_editor::EditorState,
    page: usize,
    column: usize,
    widths: HashMap<usize, f32>,
    horizontal: gpui::ScrollHandle,
    vertical: gpui::UniformListScrollHandle,
    row_details: bool,
    inspected: Option<(usize, usize)>,
    panel: ResultTab,
    collapsed: bool,
    height: Option<f32>,
    status: Option<SharedString>,
    redacted: Option<usize>,
}

#[derive(Default)]
struct QueryTab {
    advice: Vec<&'static str>,
    view: TabView,
    id: String,
    title: String,
    text: String,
    output: Option<ResultSet>,
    other_results: Vec<ResultSet>,
    selected_result: usize,
    error: Option<SharedString>,
    last_sql: Option<String>,
    last_request: Option<superlink_domain::Execution>,
    last_duration: Option<u64>,
    parameters: String,
    scope: String,
    schema: String,
}

/// 结果区分区标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResultTab {
    Log,
    Params,
    #[default]
    Result,
    Fields,
    Insights,
    Ddl,
}

impl ResultTab {
    pub fn label(self) -> &'static str {
        match self {
            ResultTab::Log => "日志",
            ResultTab::Params => "参数",
            ResultTab::Result => "结果",
            ResultTab::Fields => "字段",
            ResultTab::Insights => "分析",
            ResultTab::Ddl => "SQL",
        }
    }

    pub const ALL: [ResultTab; 6] = [
        ResultTab::Log,
        ResultTab::Params,
        ResultTab::Result,
        ResultTab::Fields,
        ResultTab::Insights,
        ResultTab::Ddl,
    ];
}

pub struct QueryProfileChanged(pub String);
impl gpui::EventEmitter<QueryProfileChanged> for QueryPage {}

pub struct QueryPage {
    transaction: Option<manual::Transaction>,
    protocol: protocols::ProtocolControls,
    finished: std::collections::VecDeque<TaskInfo>,
    export_operation: Option<superlink_app::QueryCancel>,
    export_open: bool,
    other_results: Vec<ResultSet>,
    selected_result: usize,
    jobs: HashMap<String, execution::Job>,
    review: Option<Review>,
    result_vertical: gpui::UniformListScrollHandle,
    request_generation: u64,
    draft_generation: u64,
    library_generation: u64,
    library_busy: bool,
    profile_choices: Vec<Profile>,
    parameters: Entity<SqlEditor>,
    /// 库选择器的搜索框（输入即过滤）。
    scope_search: Entity<SqlEditor>,
    /// 输入框上次绘制的屏幕区域，用来区分点击输入框与点击外部。
    scope_input_bounds: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// 候选弹层上次绘制的屏幕区域，同上。
    scope_popup_bounds: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    scope_open: bool,
    profiles_open: bool,
    /// 行数上限下拉：是否展开、弹层锚点。
    limit_open: bool,
    limit_anchor: gpui::Point<gpui::Pixels>,
    /// 行数上限按钮上次绘制的屏幕区域，供弹层对齐。
    limit_bounds: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// 连接下拉的弹层锚点与按钮区域。
    profiles_anchor: gpui::Point<gpui::Pixels>,
    profile_bounds: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    scope_options: Vec<String>,
    /// 候选列表的键盘光标位置。
    scope_cursor: usize,
    /// 运行按钮下拉菜单：是否展开、锚点与按钮区域。
    run_menu_open: bool,
    run_anchor: gpui::Point<gpui::Pixels>,
    run_bounds: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// 结果区是否收起（标签栏保留，内容隐藏）。
    result_collapsed: bool,
    scope: String,
    schema: String,
    editor_height: f32,
    resizing: Option<(gpui::Pixels, f32)>,
    display_page: usize,
    column_page: usize,
    column_widths: HashMap<usize, f32>,
    column_drag: Option<(usize, gpui::Pixels, f32)>,
    result_horizontal: gpui::ScrollHandle,
    row_details: bool,
    inspected: Option<(usize, usize)>,
    profiles: Arc<ProfileService>,
    queries: Arc<QueryService>,
    drafts: Arc<DraftService>,
    history: Arc<HistoryService>,
    settings: Arc<SettingsService>,
    theme: Theme,
    tools: tools::Tools,
    editor: Entity<SqlTextEditor>,
    profile: Option<Profile>,
    tab_cache: HashMap<String, (Vec<QueryTab>, usize)>,
    tabs: Vec<QueryTab>,
    active: usize,
    result: Option<ResultSet>,
    error: Option<SharedString>,
    status: SharedString,
    result_tab: ResultTab,
    last_sql: Option<String>,
    last_request: Option<superlink_domain::Execution>,
    last_duration: Option<u64>,
    running: bool,
    history_open: bool,
    entries: Vec<History>,
    /// Unredacted statements from this session, keyed by history row id.
    recent_sql: HashMap<i64, String>,
    /// Some(count) while a redacted statement is loaded and needs literals.
    redacted_notice: Option<usize>,

    /// 新建 / 编辑连接表单。
    connection_form: Entity<ConnectionForm>,
    /// Saved query library panel.
    saved: Arc<SavedQueryService>,
    saved_open: bool,
    saved_context: Option<(String, String)>,
    saved_items: Vec<SavedQuery>,
    saved_title: Entity<SqlEditor>,
    /// Inline rename: (entry id, title editor).
    saved_renaming: Option<(String, Entity<SqlEditor>)>,
    saved_note: Option<SharedString>,
}

/// Only a redacted statement that still has placeholders needs a confirmation.
fn needs_execution_confirmation(redacted: bool, placeholders: usize) -> bool {
    redacted && placeholders > 0
}

/// Entries recorded in this window keep their exact text; older ones only have
/// the redacted copy that was persisted.
fn resolve_history_text(recent: Option<String>, redacted: String) -> (String, &'static str) {
    match recent {
        Some(text) => (text, "已回填上次执行的 SQL"),
        None => (redacted, "已回填历史语句（字面量已脱敏）"),
    }
}

pub(crate) fn cell_text(value: &Value) -> SharedString {
    match value {
        Value::Null => "NULL".into(),
        Value::String(text) => text.clone().into(),
        Value::Bool(flag) => flag.to_string().into(),
        Value::Number(number) => number.to_string().into(),
        other => other.to_string().into(),
    }
}

/// Borrow text values until after truncation instead of cloning their full contents per frame.
pub(crate) fn cell_preview(value: &Value, limit: usize) -> String {
    match value {
        Value::String(text) => crate::text::shorten(text, limit),
        other => crate::text::shorten(&cell_text(other), limit),
    }
}

impl QueryPage {
    pub(crate) fn end_drag(&mut self) {
        self.column_drag = None;
        self.resizing = None;
    }

    /// 只有执行过查询才展示结果区；之前编辑区独占剩余高度。
    pub(super) fn has_result_output(&self) -> bool {
        self.last_sql.is_some()
            || self.result.is_some()
            || !self.other_results.is_empty()
            || self.error.is_some()
    }

    pub(crate) fn form_open(&self, cx: &App) -> bool {
        self.connection_form.read(cx).is_open()
    }
    pub(crate) fn quick_connect(
        &mut self,
        kind: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.connection_form.update(cx, |form, cx| {
            form.open_picker(window, cx);
            form.choose_kind(kind, window, cx);
            if kind == "sqlite" {
                form.pick_database_file(cx);
            }
        });
        cx.notify();
    }
    pub(crate) fn status_details(&self, cx: &App) -> (String, String) {
        let (row, col) = self.editor.read(cx).caret_position();
        let location = self
            .profile
            .as_ref()
            .map(|p| {
                [p.name.as_str(), self.scope.as_str(), self.schema.as_str()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" / ")
            })
            .unwrap_or_default();
        let jobs = if self.jobs.is_empty() {
            String::new()
        } else {
            format!("{} 个查询执行中    ", self.jobs.len())
        };
        let message = if location.is_empty() {
            self.status.to_string()
        } else {
            format!("{location}    ·    {}", self.status)
        };
        (message, format!("{jobs}第 {row} 行，第 {col} 列"))
    }

    pub(crate) fn draft_service(&self) -> Arc<DraftService> {
        self.drafts.clone()
    }
    pub(crate) fn prepare_quit(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Vec<superlink_app::QueryCancel> {
        let mut cancels = Vec::new();
        cancels.extend(self.jobs.drain().map(|(_, job)| job.cancel));
        if let Some(cancel) = self.export_operation.take() {
            cancels.push(cancel);
        }
        self.save_active(cx);
        self.stop_query(cx);
        cancels
    }
    pub(crate) fn save_document(&mut self, cx: &mut Context<Self>) {
        self.save_active(cx);
    }
}

impl Render for QueryPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.surface)
            .capture_any_mouse_down(cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                let popup = *this.scope_popup_bounds.borrow();
                this.scope_mouse_down_out(event.position, popup, cx);
            }))
            // 库搜索框里的 Esc / Enter / ↑↓ 交给候选列表处理，其余按键照常编辑。
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if this.scope_key_down(event, window, cx) || this.tool_key(event, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_mouse_move(
                cx.listener(|this, event: &gpui::MouseMoveEvent, window, cx| {
                    if event.pressed_button != Some(gpui::MouseButton::Left) {
                        this.end_drag();
                        return;
                    }
                    if let Some((column, origin, width)) = this.column_drag {
                        this.column_widths.insert(
                            column,
                            (width + f32::from(event.position.x - origin))
                                .clamp(COLUMN_WIDTH_MIN, COLUMN_WIDTH_MAX),
                        );
                        cx.notify();
                    }
                    if let Some((origin, height)) = this.resizing {
                        this.editor_height = (height + f32::from(event.position.y - origin)).clamp(
                            100.0,
                            (f32::from(window.viewport_size().height) - 220.0).max(100.0),
                        );
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.resizing = None;
                    this.column_drag = None;
                }),
            )
            .child(if self.connection_form.read(cx).is_open() {
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.0))
                    .child(self.connection_form.clone())
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .child(self.toolbar(cx))
                    .children(self.manual_bar(cx))
                    .children(self.tools_bar(cx))
                    .child(self.limit_picker_panel(cx))
                    .child(self.run_menu(cx))
                    .children(self.profiles_open.then(|| self.profile_options(cx)))
                    .children(self.protocol_controls(cx))
                    // The confirmation replaces the notice: two stacked amber bars are noise.
                    .children(
                        self.review
                            .is_none()
                            .then(|| self.redacted_notice.map(|_| self.redacted_banner(cx)))
                            .flatten(),
                    )
                    .children(
                        self.review
                            .as_ref()
                            .map(|review| self.review_panel(review, cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_h(px(0.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .child(self.editor_panel())
                                    .children(self.has_result_output().then(|| {
                                        div()
                                            .id("query-divider")
                                            .h(px(8.0))
                                            .cursor(gpui::CursorStyle::ResizeUpDown)
                                            .border_b_1()
                                            .border_color(theme.border)
                                            .on_mouse_down(
                                                gpui::MouseButton::Left,
                                                cx.listener(
                                                    |this, event: &gpui::MouseDownEvent, _, cx| {
                                                        this.resizing = Some((
                                                            event.position.y,
                                                            this.editor_height,
                                                        ));
                                                        cx.notify();
                                                    },
                                                ),
                                            )
                                    }))
                                    .children(
                                        self.has_result_output().then(|| self.result_panel(cx)),
                                    ),
                            )
                            .children(self.history_open.then(|| self.history_panel(cx)))
                            .children(self.saved_open.then(|| self.saved_panel(cx))),
                    )
                    .into_any_element()
            })
    }
}

#[cfg(test)]
mod history_tests {
    use super::resolve_history_text;

    #[test]
    fn prefers_the_unredacted_text_from_this_session() {
        let (text, note) = resolve_history_text(Some("SELECT 'alice'".into()), "SELECT ?".into());
        assert_eq!(text, "SELECT 'alice'");
        assert!(note.contains("上次执行"));
    }

    #[test]
    fn falls_back_to_the_redacted_copy() {
        let (text, note) = resolve_history_text(None, "SELECT ?".into());
        assert_eq!(text, "SELECT ?");
        assert!(note.contains("脱敏"));
    }
}

#[cfg(test)]
mod confirm_tests {
    use super::needs_execution_confirmation;

    #[test]
    fn only_redacted_statements_with_placeholders_are_guarded() {
        assert!(needs_execution_confirmation(true, 2));
        assert!(!needs_execution_confirmation(false, 2));
        assert!(!needs_execution_confirmation(true, 0));
    }
}
