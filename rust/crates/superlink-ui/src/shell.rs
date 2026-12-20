mod field_designer;
mod group_rows;
mod object_preview;
mod object_tree;
mod part_groups_panel;
mod part_new;
mod part_sidebar;
mod part_table_block;
mod part_toggle_table;
mod part_workbench_panel;
mod query_tabs;
mod settings_view;
mod sql_workspace;
mod tab_menu;
mod tab_overflow;
mod table_counts;
mod table_draft_workspace;
mod table_menu;
mod table_sections;
mod tree_style;
mod workbench_controls;
mod workbench_find;
mod workbench_grid;
mod workbench_header_actions;
mod workbench_rows;
mod workbench_scrollbar;
mod workbench_structure;
mod workbench_tooltip;
mod workspace_chrome;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use gpui::{
    AnyElement, App, Application, Bounds, Context, Entity, FontWeight, IntoElement, MouseButton,
    SharedString, Window, WindowBounds, WindowOptions, div, point, prelude::*, px, size,
};
use superlink_app::{
    Credentials, DraftService, HistoryService, HostService, NotebookService, ProfileService,
    QueryService, SavedQueryService, SettingsService,
};
use superlink_domain::Profile;
use superlink_drivers::TableStats;

use crate::editor::SqlEditor;
mod atlas;
mod changes;
mod data_edit;
mod database_export;
mod database_menu;
mod db_designer;
mod desktop;
mod driver_ui;
mod files;
pub(crate) mod full_sync;
mod group_actions;
mod health;
mod metadata;
mod monitor;
mod object_actions;
mod object_queries;
mod palette;
mod relations;
mod sync_data;
mod tasks;
mod windows_chrome;
use metadata::read_credentials;
mod update_ui;
use crate::icons;
use crate::note_page::NotePage;
use crate::query_page::QueryPage;
use crate::shell_workspace::ShellWorkspace;
use crate::theme::{Theme, ThemeMode};
pub use health::{HealthHandshake, arg_value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Workspace {
    Sql,
    Shell,
    Note,
}

/// 标题栏高度，对齐 Fyne 原生标题栏 accessory 的 36。
const TITLEBAR_HEIGHT: f32 = 40.0;
/// SQL / Shell / Note 分段宽度，Fyne 每段 56。
const MODE_TAB_WIDTH: f32 = 56.0;
/// 单个库最多后台预取的表结构数量，避免一次性打满连接。
const PREFETCH_LIMIT: usize = 200;
/// 预取过程中每处理若干张表刷新一次补全快照。
const PREFETCH_REFRESH_EVERY: usize = 8;

impl Workspace {
    fn label(self) -> &'static str {
        match self {
            Workspace::Sql => "SQL",
            Workspace::Shell => "Shell",
            Workspace::Note => "Note",
        }
    }
}

pub struct SuperLinkApp {
    monitor: monitor::Monitor,
    atlas: Option<atlas::Atlas>,
    palette: palette::Palette,
    drivers: driver_ui::DriverUi,
    updates: update_ui::UpdateUi,
    diagnostics: Vec<(String, String)>,
    designer: Option<object_actions::Designer>,
    table_draft: Option<table_draft_workspace::TableDraft>,
    connection_actions: Option<usize>,
    /// 连接右键菜单的弹出位置。
    connection_menu_position: Option<gpui::Point<gpui::Pixels>>,
    connection_delete_confirm: bool,
    object_tree_scroll: crate::vertical_scrollbar::VerticalScrollbar,
    sidebar_width: f32,
    sidebar_drag: Option<(gpui::Pixels, f32)>,
    quitting: bool,
    quit_pending: Vec<superlink_app::QueryCancel>,
    service: Arc<ProfileService>,
    query_page: Entity<QueryPage>,
    note_page: Entity<NotePage>,
    terminal_page: Entity<ShellWorkspace>,
    profiles: Vec<Profile>,
    selected: usize,
    collapsed_groups: HashSet<String>,
    settings: Arc<SettingsService>,
    mode: ThemeMode,
    settings_open: bool,
    /// 设置中心当前分区；默认停在「关于与更新」，与 Fyne 版一致。
    settings_section: settings_view::Section,
    settings_diagnostics_expanded: bool,
    sql_search: Entity<SqlEditor>,
    /// 对象页表头搜索框，只过滤当前对象的表列表。
    object_search: Entity<SqlEditor>,
    queries: Arc<QueryService>,
    expanded_conns: HashSet<usize>,
    conn_dbs: HashMap<usize, Option<Vec<String>>>,
    conn_db_note: HashMap<usize, SharedString>,
    expanded_dbs: HashSet<(usize, String)>,
    db_tables: HashMap<(usize, String), Option<Vec<superlink_drivers::TableEntry>>>,
    selected_table: Option<(usize, String, String)>,
    expanded_tables: HashSet<(usize, String, String)>,
    table_counts: HashMap<(usize, String, String), TableStats>,
    table_structures: HashMap<(usize, String, String), superlink_drivers::TableStructure>,
    column_errors: HashMap<(usize, String, String), SharedString>,
    groups: Arc<superlink_app::GroupService>,
    groups_open: bool,
    group_busy: bool,
    group_new: Entity<SqlEditor>,
    group_rename: Option<(String, Entity<SqlEditor>)>,
    group_move: Option<String>,
    declared_groups: Vec<String>,
    group_note: Option<SharedString>,
    /// 正在后台预取结构的（连接, 库），避免重复排队。
    prefetching: HashSet<(usize, String)>,
    /// 侧栏：搜索框是否展开、当前对象类型过滤。
    sidebar_hidden: bool,
    welcome_dismissed: bool,
    filter_kind: String,
    object_preview: Option<(usize, String)>,
    last_object_scope: Option<(usize, String)>,
    sql_tab_menu: Option<tab_menu::TabMenu>,
    table_menu: Option<table_menu::TableMenu>,
    /// 库节点右键菜单：目标连接与库名，弹出位置。
    database_menu: Option<DatabaseMenu>,
    database_export: database_export::ExportUi,
    app_menu_open: bool,
    tab_overflow_position: Option<gpui::Point<gpui::Pixels>>,
    workbench: Option<crate::workbench::Workbench>,
    parked_workbenches: Vec<crate::workbench::Workbench>,
    table_tab_order: Vec<String>,
    collapsed_object_groups: HashSet<String>,
    workbench_scroll_drag: Option<workbench_scrollbar::ScrollbarDrag>,
    wb_column_drag: Option<(usize, gpui::Pixels, f32)>,
    wb_column: Entity<SqlEditor>,
    wb_value: Entity<SqlEditor>,
    wb_import: Entity<SqlEditor>,
    wb_editor: Entity<SqlEditor>,
    /// 数据页 Cmd/Ctrl+F 的查找输入框。
    wb_find: Entity<SqlEditor>,
    workspace: Workspace,
    theme: Theme,
    resolved_dark: bool,
    notice: Option<SharedString>,
    error: Option<SharedString>,
}

/// 库节点右键菜单的目标与位置。
pub(super) struct DatabaseMenu {
    conn: usize,
    database: String,
    position: gpui::Point<gpui::Pixels>,
}

/// Tables whose structure is not cached yet, capped at "limit".
fn missing_structures(
    entries: &[superlink_drivers::TableEntry],
    cached: &HashSet<String>,
    limit: usize,
) -> Vec<String> {
    entries
        .iter()
        .filter(|entry| !cached.contains(&entry.name))
        .take(limit)
        .map(|entry| entry.name.clone())
        .collect()
}

impl Render for SuperLinkApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui_typography::set_preferences(
            self.settings.ui_font_size(),
            self.settings.ui_font_weight(),
        );
        crate::ui_typography::set_density(
            self.settings
                .get("sql.density")
                .and_then(|v| v.as_i64())
                .unwrap_or(0),
        );
        let theme = self.theme;
        // Windows 通过原生标题栏命中测试开始拖动，Linux 需要显式请求移动。
        let drag_area = |id: &'static str| {
            div()
                .id(id)
                .h_full()
                .window_control_area(gpui::WindowControlArea::Drag)
                .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
        };
        let mut tabs = Vec::with_capacity(3);
        for workspace in [Workspace::Sql, Workspace::Shell, Workspace::Note] {
            tabs.push(self.workspace_tab(workspace, cx));
        }
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.canvas)
            .font_family(if cfg!(windows) {
                ".SystemUIFont"
            } else {
                "PingFang SC"
            })
            .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
            .font_weight(crate::ui_typography::weight(FontWeight::NORMAL))
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    this.finish_drag(cx);
                    return;
                }
                this.drag_workbench_scrollbar(event, cx);
                if let Some((column, origin, width)) = this.wb_column_drag
                    && let Some(bench) = this.workbench.as_mut()
                {
                    bench.column_widths.insert(
                        column,
                        (width + f32::from(event.position.x - origin)).clamp(
                            crate::workbench::COLUMN_WIDTH_MIN,
                            crate::workbench::COLUMN_DRAG_MAX,
                        ),
                    );
                    cx.notify();
                }
                if let Some((origin, width)) = this.sidebar_drag {
                    this.sidebar_width =
                        (width + f32::from(event.position.x - origin)).clamp(200., 480.);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.finish_drag(cx);
                }),
            )
            // 根节点统一处理 Tab：焦点在任意输入框时都能前后切换。
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape"
                    && (std::mem::take(&mut this.app_menu_open)
                        | this.sql_tab_menu.take().is_some()
                        | this.tab_overflow_position.take().is_some())
                {
                    cx.stop_propagation();
                    cx.notify();
                } else if event.keystroke.key == "f"
                    && event.keystroke.modifiers.secondary()
                    && this.workspace == Workspace::Sql
                    && this.workbench.as_ref().is_some_and(|b| {
                        b.tab == crate::workbench::WorkbenchTab::Data
                            && !b.text_view
                            && b.result.is_some()
                    })
                {
                    // 焦点不在数据网格里时 Cmd/Ctrl+F 也能打开查找框。
                    cx.stop_propagation();
                    this.open_workbench_find(window, cx);
                } else if event.keystroke.key == "tab" {
                    cx.stop_propagation();
                    if event.keystroke.modifiers.shift {
                        window.focus_prev();
                    } else {
                        window.focus_next();
                    }
                }
            }))
            .child(
                // 工作区导航和全局操作。
                div()
                    .flex()
                    .items_center()
                    .h(px(TITLEBAR_HEIGHT))
                    .flex_shrink_0()
                    .w_full()
                    .bg(theme.canvas)
                    .border_b_1()
                    .border_color(theme.border)
                    .when(cfg!(windows), |bar| bar.child(self.menu_button(cx)))
                    .when(!cfg!(windows), |bar| {
                        bar.child(drag_area("titlebar-lead").w(px(72.0)))
                    })
                    .when(window.viewport_size().width > px(640.), |bar| {
                        bar.child(
                            drag_area("brand")
                                .flex()
                                .items_center()
                                .px_3()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child("SuperLink"),
                        )
                    })
                    .children(tabs)
                    .when(
                        self.workspace == Workspace::Sql
                            && !self.profiles.is_empty()
                            && !self.query_page.read(cx).form_open(cx),
                        |bar| {
                            bar.child(self.utility_button(
                                "sidebar-toggle",
                                "shell/panel-left-close.svg",
                                cx,
                                Self::toggle_sidebar,
                            ))
                        },
                    )
                    .child(drag_area("titlebar-drag").flex_1())
                    .child(self.palette_buttons(window, cx))
                    .child(self.utility_button(
                        "theme-toggle",
                        if self.theme.canvas.l < 0.5 {
                            "superlink/sun.svg"
                        } else {
                            "superlink/moon.svg"
                        },
                        cx,
                        Self::cycle_theme,
                    ))
                    .child(self.utility_button(
                        "open-settings",
                        "superlink/settings.svg",
                        cx,
                        Self::open_settings,
                    ))
                    .child(div().w(px(8.0)))
                    .when(cfg!(windows) && !window.is_fullscreen(), |bar| {
                        bar.child(windows_chrome::controls(theme, window.is_maximized()))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.0))
                    .child(if self.designer.is_some() {
                        self.db_designer_dialog(cx)
                    } else if self.settings_open {
                        self.settings_view(cx).into_any_element()
                    } else if self.groups_open {
                        self.groups_panel(cx).into_any_element()
                    } else if self.workspace == Workspace::Sql {
                        self.sql_workspace(window, cx)
                    } else {
                        div()
                            .flex()
                            .flex_1()
                            .min_h(px(0.0))
                            .child(match self.workspace {
                                Workspace::Shell => self.terminal_page.clone().into_any_element(),
                                Workspace::Note => self.note_page.clone().into_any_element(),
                                Workspace::Sql => div().into_any_element(),
                            })
                            .into_any_element()
                    }),
            )
            .when(
                self.workspace == Workspace::Sql || self.error.is_some(),
                |root| root.child(self.status_strip(cx)),
            )
            .children(self.sql_tab_menu_panel(cx))
            .children(self.table_menu_panel(cx))
            .children(self.database_menu_panel(cx))
            .children(self.connection_actions_panel(cx))
            .children(self.db_dropdown_panel(cx))
            .children(self.tab_overflow_panel(cx))
            .children(self.app_menu(cx))
            .children(self.database_export_panel(cx))
            .children(self.palette_panel(window, cx))
            .children(self.monitor_panel(window, cx))
            .children(
                (self.updates.dialog != update_ui::Dialog::Idle).then(|| self.update_dialog(cx)),
            )
    }
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    service: Arc<ProfileService>,
    queries: Arc<QueryService>,
    drafts: Arc<DraftService>,
    history: Arc<HistoryService>,
    saved: Arc<SavedQueryService>,
    groups: Arc<superlink_app::GroupService>,
    notebook: Arc<NotebookService>,
    hosts: Arc<HostService>,
    settings: Arc<SettingsService>,
    health: Option<HealthHandshake>,
) {
    let application = Application::new().with_assets(icons::Assets::discover());
    application.on_reopen(|cx| {
        for window in cx.windows() {
            let _ = window.update(cx, |_, window, _| window.activate_window());
        }
        cx.activate(true);
    });
    application.run(move |cx: &mut App| {
        let (bounds, minimum) =
            crate::window_layout::fit(cx.primary_display().map(|d| d.bounds()), false);
        let handle = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(minimum),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some("SuperLink".into()),
                        appears_transparent: true,
                        traffic_light_position: Some(point(px(8.0), px(11.0))),
                    }),
                    focus: true,
                    ..Default::default()
                },
                |window, cx| {
                    let service = service.clone();
                    let queries = queries.clone();
                    let drafts = drafts.clone();
                    let history = history.clone();
                    let groups = groups.clone();
                    let notebook = notebook.clone();
                    let hosts = hosts.clone();
                    let settings = settings.clone();
                    cx.new(|cx| {
                        SuperLinkApp::new(
                            service, queries, drafts, history, saved, groups, notebook, hosts,
                            settings, window, cx,
                        )
                    })
                },
            )
            .expect("failed to open the SuperLink window");
        desktop::register(handle, cx);
        // 更新助手在替换安装包后会等待这个握手文件；窗口首帧绘制后再写，
        // 与 Fyne 版 `<-window.Ready()` 的时机一致。
        if let Some(health) = health {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| {
                    window.on_next_frame(move |_, cx| {
                        cx.background_executor()
                            .spawn(async move {
                                if let Err(error) = health.write() {
                                    eprintln!("update health: {error}");
                                }
                            })
                            .detach();
                    });
                });
            });
        }
        // 窗口显示后再做一次静默检查：没有新版本时不弹出任何界面。
        cx.defer(move |cx| {
            let _ = handle.update(cx, |this, _, cx| this.check_updates_on_startup(cx));
        });
        cx.activate(true);
    });
}

#[cfg(test)]
mod prefetch_tests {
    use super::*;
    use superlink_drivers::TableEntry;

    fn entries(names: &[&str]) -> Vec<TableEntry> {
        names
            .iter()
            .map(|name| TableEntry {
                name: (*name).to_string(),
                kind: "table".into(),
            })
            .collect()
    }

    #[test]
    fn skips_cached_structures() {
        let cached: HashSet<String> = ["b".to_string()].into_iter().collect();
        let pending = missing_structures(&entries(&["a", "b", "c"]), &cached, 10);
        assert_eq!(pending, vec!["a".to_string(), "c".to_string()]);
    }

    #[test]
    fn caps_the_prefetch_batch() {
        let cached = HashSet::new();
        let pending = missing_structures(&entries(&["a", "b", "c"]), &cached, 2);
        assert_eq!(pending, vec!["a".to_string(), "b".to_string()]);
    }

    #[test]
    fn empty_list_needs_no_work() {
        assert!(missing_structures(&[], &HashSet::new(), 10).is_empty());
    }

    #[test]
    fn everything_cached_needs_no_work() {
        let cached: HashSet<String> = ["a".to_string()].into_iter().collect();
        assert!(missing_structures(&entries(&["a"]), &cached, 10).is_empty());
    }
}
