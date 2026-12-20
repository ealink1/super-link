//! Tabs own independent PTYs and screens. Explicit copies can share SSH authentication.
//! Returning to the host list leaves all session entities alive.
use crate::{terminal_page::TerminalPage, theme::Theme};
mod tab_bar;
mod tabs;
mod welcome;
use gpui::{App, Context, Entity, Render, SharedString, Window, div, prelude::*, px};
use std::sync::Arc;
use superlink_app::HostService;
use superlink_domain::ShellHost;

struct Tab {
    id: String,
    title: String,
    page: Entity<TerminalPage>,
}
pub struct ShellWorkspace {
    settings: Arc<superlink_app::SettingsService>,
    hosts: Arc<HostService>,
    picker: Entity<TerminalPage>,
    tabs: Vec<Tab>,
    active: Option<usize>,
    home: bool,
    rail_expanded: bool,
    theme: Theme,
    tab_menu: Option<String>,
    menu_left: gpui::Pixels,
    last_active: Option<usize>,
}
impl ShellWorkspace {
    pub(crate) fn refresh_preferences(&mut self, cx: &mut Context<Self>) {
        self.picker.update(cx, |_, cx| cx.notify());
        for tab in &self.tabs {
            tab.page.update(cx, |_, cx| cx.notify());
        }
        cx.notify();
    }

    pub(crate) fn new_terminal(&mut self, cx: &mut Context<Self>) {
        self.open(None, cx);
    }
    pub(crate) fn manage_hosts(&mut self, cx: &mut Context<Self>) {
        if self.active.is_some() {
            self.last_active = self.active;
        }
        self.home = false;
        self.active = None;
        self.tab_menu = None;
        self.sync_foreground(cx);
        self.picker.update(cx, |page, cx| page.open_hosts(cx));
        cx.notify();
    }
    fn show_terminals(&mut self, cx: &mut Context<Self>) {
        self.active = if self.tabs.is_empty() {
            None
        } else {
            Some(self.last_active.unwrap_or(0).min(self.tabs.len() - 1))
        };
        self.home = self.active.is_none();
        self.sync_foreground(cx);
        if let Some(tab) = self.active.and_then(|i| self.tabs.get(i)) {
            tab.page.update(cx, |p, cx| p.request_focus(cx));
        }
        cx.notify();
    }
    pub fn new(
        hosts: Arc<HostService>,
        settings: Arc<superlink_app::SettingsService>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Self {
        let picker = cx.new(|cx| TerminalPage::new(hosts.clone(), settings.clone(), theme, cx));
        let weak = cx.entity().downgrade();
        picker.update(cx, |page, _| {
            page.set_open_handler(move |host, app: &mut App| {
                let weak = weak.clone();
                app.defer(move |app| {
                    let _ = weak.update(app, |this, cx| this.open(host, cx));
                });
            })
        });
        Self {
            settings,
            hosts,
            picker,
            tabs: Vec::new(),
            active: None,
            home: false,
            rail_expanded: false,
            theme,
            tab_menu: None,
            menu_left: px(64.),
            last_active: None,
        }
    }
    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        self.picker.update(cx, |p, cx| p.set_theme(theme, cx));
        for tab in &self.tabs {
            tab.page.update(cx, |p, cx| p.set_theme(theme, cx));
        }
        cx.notify();
    }
    fn open(&mut self, host: Option<ShellHost>, cx: &mut Context<Self>) {
        self.open_program(host, None, cx);
    }
    fn open_program(
        &mut self,
        host: Option<ShellHost>,
        program: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.create_tab(host, program, None, cx);
    }

    fn sync_foreground(&mut self, cx: &mut Context<Self>) {
        for (i, tab) in self.tabs.iter().enumerate() {
            tab.page
                .update(cx, |p, cx| p.set_foreground(self.active == Some(i), cx));
        }
        if self.active.is_some() {
            self.last_active = self.active;
        }
    }

    fn duplicate(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else {
            return;
        };
        let Some(copy) = tab.page.read(cx).copy_session() else {
            return;
        };
        self.create_tab(None, None, Some((tab.title.clone(), copy)), cx);
    }

    fn create_tab(
        &mut self,
        host: Option<ShellHost>,
        program: Option<String>,
        source: Option<(String, crate::terminal_page::SessionCopy)>,
        cx: &mut Context<Self>,
    ) {
        if self.tabs.len() >= 32 {
            return;
        }
        self.home = false;
        self.tab_menu = None;
        let page = cx
            .new(|cx| TerminalPage::new(self.hosts.clone(), self.settings.clone(), self.theme, cx));
        let title = source
            .as_ref()
            .map(|(title, _)| title.clone())
            .unwrap_or_else(|| {
                host.as_ref()
                    .map(|h| h.name.clone())
                    .unwrap_or_else(|| "本地终端".into())
            });
        let weak = cx.entity().downgrade();
        page.update(cx, |page, cx| {
            page.set_back_handler(move |app| {
                let weak = weak.clone();
                app.defer(move |app| {
                    let _ = weak.update(app, |this, cx| {
                        this.manage_hosts(cx);
                    });
                });
            });
            if let Some((_, copy)) = source {
                page.start_copy(copy, cx);
            } else if let Some(program) = program {
                page.start_local_program(program, cx);
            } else {
                page.start_session(host, cx);
            }
        });
        self.tabs.push(Tab {
            id: uuid::Uuid::new_v4().to_string(),
            title,
            page,
        });
        self.active = Some(self.tabs.len() - 1);
        self.sync_foreground(cx);
        cx.notify();
    }
    pub(crate) fn close_all(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Vec<superlink_terminal::SessionHandle> {
        let mut handles = Vec::new();
        for tab in &self.tabs {
            if let Some(handle) = tab
                .page
                .update(cx, |page, cx| page.take_session_for_quit(cx))
            {
                handles.push(handle);
            }
        }
        self.tabs.clear();
        self.tab_menu = None;
        self.active = None;
        self.last_active = None;
        handles
    }
    fn close(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        self.tabs[index]
            .page
            .update(cx, |page, cx| page.close_session(cx));
        self.tabs.remove(index);
        self.tab_menu = None;
        if self.tabs.is_empty() {
            self.home = true;
        }
        self.active = match self.active {
            Some(active) if active == index => {
                if self.tabs.is_empty() {
                    None
                } else {
                    Some(index.min(self.tabs.len() - 1))
                }
            }
            Some(active) if active > index => Some(active - 1),
            other => other,
        };
        self.sync_foreground(cx);
        if let Some(tab) = self.active.and_then(|i| self.tabs.get(i)) {
            tab.page.update(cx, |p, cx| p.request_focus(cx));
        }
        cx.notify();
    }
}
impl Render for ShellWorkspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let rail_width = if self.rail_expanded { 144. } else { 64. };
        // 图标栏由工作区统一绘制：切页时它不动，只有右侧内容区换。
        div()
            .relative()
            .flex()
            .size_full()
            .bg(theme.canvas)
            .on_key_down(
                cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| this.tab_key(event, cx)),
            )
            .child(self.rail(rail_width, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .min_h(px(0.))
                    .h_full()
                    .child(self.tab_row(rail_width, cx))
                    .child(div().flex().flex_1().min_h(px(0.0)).child(
                        if let Some(tab) = self.active.and_then(|i| self.tabs.get(i)) {
                            tab.page.clone().into_any_element()
                        } else if self.home {
                            self.welcome(cx)
                        } else {
                            self.picker.clone().into_any_element()
                        },
                    )),
            )
            .children(
                self.tab_menu
                    .as_ref()
                    .and_then(|id| self.tab_menu_panel(id, cx)),
            )
    }
}

impl ShellWorkspace {
    /// 标签栏只在有会话或首页时出现；主机管理页不显示，但图标栏始终固定。
    /// 工作区左侧图标栏，所有页面共用，位置恒定。
    fn rail(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme;
        let expanded = width > 64.;
        let session_visible = self.active.is_some() || self.home;
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .w(px(width))
            .h_full()
            .py_3()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.border)
            .child(self.rail_item(
                "rail-toggle",
                "shell/chevron-right.svg",
                "",
                false,
                expanded,
                cx,
                |this, cx| {
                    this.rail_expanded = !this.rail_expanded;
                    cx.notify();
                },
            ))
            .child(div().h(px(8.0)))
            .child(self.rail_item(
                "rail-hosts",
                "shell/server.svg",
                "主机",
                !session_visible,
                expanded,
                cx,
                |this, cx| this.manage_hosts(cx),
            ))
            .child(self.rail_item(
                "rail-terminal",
                "shell/terminal.svg",
                "终端",
                session_visible,
                expanded,
                cx,
                |this, cx| this.show_terminals(cx),
            ))
            .child(div().flex_1())
    }

    #[allow(clippy::too_many_arguments)]
    fn rail_item(
        &self,
        id: &'static str,
        icon: &'static str,
        label: &'static str,
        active: bool,
        expanded: bool,
        cx: &mut Context<Self>,
        handler: fn(&mut ShellWorkspace, &mut Context<ShellWorkspace>),
    ) -> impl IntoElement + use<> {
        let theme = self.theme;
        div()
            .id(id)
            .flex()
            .items_center()
            .gap_2()
            .when(expanded, |style| style.w_full().px_2().justify_start())
            .when(!expanded, |style| style.size(px(40.0)).justify_center())
            .h(px(40.0))
            .rounded_md()
            .cursor_pointer()
            .bg(if active {
                theme.accent_soft
            } else {
                theme.sidebar
            })
            .hover(move |style| style.bg(theme.accent_soft))
            .on_click(cx.listener(move |this, _event, _window, cx| handler(this, cx)))
            .child(crate::icons::icon(
                icon,
                22.0,
                if active { theme.accent } else { theme.muted },
            ))
            .children(if label.is_empty() || !expanded {
                None
            } else {
                Some(
                    div()
                        .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                        .text_color(theme.text)
                        .child(label),
                )
            })
    }
}
