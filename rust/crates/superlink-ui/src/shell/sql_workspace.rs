use super::*;

impl SuperLinkApp {
    /// All SQL surfaces share the object tree; opening a table never replaces it.
    pub(super) fn sql_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let form = self.query_page.read(cx).form_open(cx);
        if self.profiles.is_empty() && !form && !self.welcome_dismissed {
            return self.welcome(cx);
        }
        let width = super::workspace_chrome::sidebar_width(
            self.sidebar_width,
            f32::from(window.viewport_size().width),
        );
        let show_tree = (!self.sidebar_hidden || self.profiles.is_empty()) && !form;
        div()
            .relative()
            .flex()
            .flex_1()
            .w_full()
            .min_w(px(0.))
            .min_h(px(0.))
            .when(show_tree, |root| {
                root.child(self.sidebar(width, window, cx))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .min_h(px(0.))
                    .when(!form, |panel| panel.child(self.sql_table_tabs(cx)))
                    .child(if self.table_draft_active() {
                        self.table_draft_panel()
                    } else if self.object_preview.is_some() {
                        self.object_preview_panel(cx)
                    } else if self.workbench.is_some() {
                        self.workbench_panel(cx)
                    } else {
                        self.query_page.clone().into_any_element()
                    }),
            )
            .children(
                (self.table_draft_active() && window.viewport_size().width > px(width + 710.))
                    .then(|| self.table_draft_details()),
            )
            // The sidebar already paints a 1px border. Keep a wider invisible
            // grip above both panes without adding a second visible strip.
            .when(show_tree, |root| {
                root.child(
                    div()
                        .id("sidebar-divider")
                        .absolute()
                        .left(px(width - 4.))
                        .top_0()
                        .bottom_0()
                        .w(px(8.))
                        .cursor(gpui::CursorStyle::ResizeLeftRight)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.sidebar_drag = Some((event.position.x, width));
                                cx.notify();
                            }),
                        ),
                )
            })
            .into_any_element()
    }

    fn sql_table_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let mut strip = div()
            .id("sql-table-tabs")
            .flex()
            .items_center()
            .h(px(36.))
            .flex_shrink_0()
            .overflow_x_scroll()
            .gap_1()
            .pl_1()
            .pr_2()
            .bg(theme.toolbar)
            .border_b_1()
            .border_color(theme.border);
        strip = strip
            .children(self.table_draft_tab(cx))
            .children(self.query_workspace_tabs(cx));
        for id in &self.table_tab_order {
            let Some(bench) = self
                .workbench
                .iter()
                .chain(self.parked_workbenches.iter())
                .find(|b| &b.id == id)
            else {
                continue;
            };
            let active = self.workbench.as_ref().is_some_and(|b| b.id == *id);
            let switch = id.clone();
            let close = id.clone();
            let menu_id = tab_menu::TabId::Table(id.clone());
            let profile = self
                .profiles
                .get(bench.conn)
                .map(|p| p.name.as_str())
                .unwrap_or("已移除连接");
            strip = strip.child(
                div()
                    .id(SharedString::from(format!("table-tab-{id}")))
                    .group("sql-tab")
                    .tooltip(
                        theme.hint(format!("{profile} / {} / {}", bench.database, bench.table)),
                    )
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .w(px(170.))
                    .h(px(28.))
                    .px_3()
                    .gap(px(6.))
                    .rounded_md()
                    .border_1()
                    .bg(if active {
                        theme.accent_soft
                    } else {
                        gpui::transparent_black()
                    })
                    .border_color(if active {
                        theme.accent.opacity(0.38)
                    } else {
                        gpui::transparent_black()
                    })
                    .cursor_pointer()
                    .hover(move |style| {
                        style.bg(if active {
                            theme.accent.opacity(0.14)
                        } else {
                            theme.muted.opacity(0.16)
                        })
                    })
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.show_sql_tab_menu(menu_id.clone(), event.position, window, cx);
                        }),
                    )
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.activate_table_tab(&switch, cx)),
                    )
                    .child(icons::icon(
                        "superlink/table.svg",
                        12.,
                        if active { theme.accent } else { theme.muted },
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(crate::ui_typography::size(12.))
                            .text_color(theme.text)
                            .child(crate::text::shorten(
                                &format!(
                                    "{}{}@{profile}.{}",
                                    bench.table,
                                    if bench.edits.is_empty()
                                        && !bench
                                            .designer
                                            .as_ref()
                                            .is_some_and(|d| d.read(cx).is_dirty())
                                    {
                                        ""
                                    } else {
                                        " *"
                                    },
                                    bench.database
                                ),
                                22,
                            )),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("close-table-tab-{id}")))
                            .opacity(if active { 1.0 } else { 0.0 })
                            .group_hover("sql-tab", |style| style.opacity(1.0))
                            .tooltip(theme.hint("关闭标签"))
                            .size(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_sm()
                            .hover(move |s| s.bg(theme.hover))
                            .child(icons::icon("shell/x.svg", 10., theme.muted))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.close_table_tab(&close, cx);
                            })),
                    ),
            );
        }
        div()
            .flex()
            .w_full()
            .min_w(px(0.))
            .h(px(36.))
            .flex_shrink_0()
            .bg(theme.toolbar)
            .border_b_1()
            .border_color(theme.border)
            .gap_0()
            .items_center()
            .pr_2()
            .child(
                div()
                    .id("sql-object-tab")
                    .ml_1()
                    .px_3()
                    .h(px(28.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .border_1()
                    .text_size(crate::ui_typography::size(12.))
                    .text_color(if self.object_preview.is_some() {
                        theme.accent
                    } else {
                        theme.muted
                    })
                    .bg(if self.object_preview.is_some() {
                        theme.accent_soft
                    } else {
                        gpui::transparent_black()
                    })
                    .border_color(if self.object_preview.is_some() {
                        theme.accent.opacity(0.38)
                    } else {
                        gpui::transparent_black()
                    })
                    .cursor_pointer()
                    .hover(move |style| {
                        style.bg(if self.object_preview.is_some() {
                            theme.accent.opacity(0.14)
                        } else {
                            theme.muted.opacity(0.16)
                        })
                    })
                    .child("对象")
                    .on_click(cx.listener(|this, _, _, cx| this.show_object_tab(cx))),
            )
            .child(strip.flex_1().min_w(px(0.)).h_full())
            .child(self.sidebar_icon_button(
                "global-new-query",
                "shell/plus.svg",
                false,
                cx,
                Self::new_query_action,
            ))
            .child(self.tab_overflow_button(cx))
            .into_any_element()
    }

    pub(super) fn park_workbench(&mut self, cx: &mut Context<Self>) -> bool {
        if self.protect_cell(cx) {
            return false;
        }
        if let Some(bench) = self.workbench.as_mut()
            && (bench.loading
                || bench.ddl_loading
                || bench
                    .designer
                    .as_ref()
                    .is_some_and(|d| d.read(cx).is_busy()))
        {
            bench.error = Some("请等待当前操作完成后切换标签".into());
            cx.notify();
            return false;
        }
        self.object_preview = None;
        if let Some(draft) = self.table_draft.as_mut() {
            draft.visible = false;
            draft.close_armed = false;
        }
        if let Some(mut bench) = self.workbench.take() {
            // A draft editor is shared; staged changes and row selection belong to the table.
            bench.cell = None;
            self.parked_workbenches.push(bench);
        }
        true
    }

    pub(super) fn activate_table_tab(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.workbench.as_ref().is_some_and(|b| b.id == id) {
            return;
        }
        if !self.park_workbench(cx) {
            return;
        }
        if let Some(position) = self.parked_workbenches.iter().position(|b| b.id == id) {
            self.workbench = Some(self.parked_workbenches.remove(position));
            if self
                .workbench
                .as_ref()
                .is_some_and(|b| b.result.is_none() && !b.stale)
            {
                self.fetch_workbench_data(cx);
            }
        }
        if let Some(b) = self.workbench.as_ref() {
            self.remember(b.conn, Some((b.database.clone(), b.table.clone())));
        }
        // 切到表标签时侧栏高亮跟随该表所属连接。
        if let Some(conn) = self.workbench.as_ref().map(|b| b.conn)
            && self.selected != conn
        {
            self.selected = conn;
            self.sync_selection(cx);
        }
        cx.notify();
    }

    pub(super) fn close_table_tab(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.workbench.as_ref().is_some_and(|b| b.id == id) {
            if self
                .workbench
                .as_ref()
                .is_some_and(|b| b.loading || b.ddl_loading)
            {
                return;
            }
            self.close_workbench(cx);
        } else if self
            .workbench
            .as_ref()
            .is_some_and(|b| b.full_source.as_deref() == Some(id))
        {
            self.error = Some("该来源表正在同步，请等待结束或取消同步".into());
        } else if let Some(index) = self.parked_workbenches.iter().position(|b| b.id == id) {
            if !self.parked_workbenches[index].edits.is_empty()
                || self.parked_workbenches[index]
                    .designer
                    .as_ref()
                    .is_some_and(|d| d.read(cx).is_dirty() || d.read(cx).is_busy())
            {
                self.error = Some("该标签有暂存变更，请打开后提交或撤销".into());
            } else {
                if self.atlas.as_ref().is_some_and(|a| a.owner == id) {
                    self.clear_atlas(cx)
                }
                self.parked_workbenches.remove(index);
                self.table_tab_order.retain(|key| key != id);
            }
        }
        cx.notify();
    }
}
