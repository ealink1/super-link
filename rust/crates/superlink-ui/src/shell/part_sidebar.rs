use super::*;

impl SuperLinkApp {
    /// 连接侧栏：标题与工具行、对象类型过滤行、分组树。
    pub(super) fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let mut column = div()
            .flex()
            .flex_col()
            .w(px(self.sidebar_width))
            .flex_shrink_0()
            .min_h(px(0.))
            .h_full()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(34.0))
                    .gap_1()
                    .flex_shrink_0()
                    .pl(px(6.))
                    .pr_2()
                    .child(self.sidebar_icon_button(
                        "conn-search",
                        "superlink/search.svg",
                        self.search_open,
                        cx,
                        Self::toggle_search,
                    ))
                    .child(self.sidebar_icon_button(
                        "conn-locate",
                        "superlink/locate.svg",
                        false,
                        cx,
                        Self::locate_connection,
                    ))
                    .child(self.sidebar_icon_button(
                        "refresh-connections",
                        "superlink/refresh.svg",
                        false,
                        cx,
                        Self::refresh_connections,
                    ))
                    .child(self.sidebar_icon_button(
                        "connection-menu",
                        "superlink/connection-menu.svg",
                        false,
                        cx,
                        Self::open_connection_menu,
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(6.))
                    .h(px(34.))
                    .mb_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .flex_shrink_0()
                    .child(self.sidebar_icon_button(
                        "filter-all",
                        "superlink/all-objects.svg",
                        self.filter_kind.is_empty(),
                        cx,
                        Self::filter_all,
                    ))
                    .child(self.sidebar_icon_button(
                        "filter-table",
                        "superlink/table.svg",
                        self.filter_kind == "table",
                        cx,
                        Self::filter_tables,
                    ))
                    .child(self.sidebar_icon_button(
                        "filter-view",
                        "superlink/view.svg",
                        self.filter_kind == "view",
                        cx,
                        Self::filter_views,
                    ))
                    .child(self.sidebar_icon_button(
                        "filter-function",
                        "superlink/function.svg",
                        self.filter_kind == "function",
                        cx,
                        Self::filter_functions,
                    ))
                    .child(self.sidebar_icon_button(
                        "saved-queries-icon",
                        "superlink/sql-doc.svg",
                        self.saved_open_indicator(cx),
                        cx,
                        Self::saved_queries_action,
                    ))
                    .child(self.sidebar_icon_button(
                        "execution-history",
                        "superlink/history.svg",
                        false,
                        cx,
                        Self::history_action,
                    )),
            );

        if self.search_open {
            column = column.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .mx_2()
                    .mb_2()
                    .px_2()
                    .h(px(crate::theme::CONTROL_MIN))
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .child(icons::icon("shell/search.svg", 13.0, theme.muted))
                    .child(self.sql_search.clone()),
            );
        }

        if self.profiles.is_empty() {
            column = column.child(
                div()
                    .mx_2()
                    .my_2()
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                    .child(
                        div()
                            .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                            .text_color(theme.text)
                            .child("创建第一个连接"),
                    )
                    .child(
                        div()
                            .text_color(theme.muted)
                            .child("点击上方「新建连接」，连接数据库并开始查询。"),
                    ),
            );
        }

        let mut tree = div()
            .id("sql-object-tree")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .pr(px(12.))
            .overflow_y_scroll()
            .track_scroll(&self.object_tree_scroll.handle);
        let needle = self.sql_search.read(cx).text().to_lowercase();
        let mut groups: BTreeMap<String, Vec<(usize, &Profile)>> = BTreeMap::new();
        for (index, profile) in self.profiles.iter().enumerate() {
            if !needle.is_empty()
                && !profile.name.to_lowercase().contains(&needle)
                && !profile.sql_dialect().to_lowercase().contains(&needle)
                && !profile.group.to_lowercase().contains(&needle)
                && !self.db_tables.iter().any(|((conn, _), tables)| {
                    *conn == index
                        && tables.as_ref().is_some_and(|tables| {
                            tables
                                .iter()
                                .any(|t| t.name.to_lowercase().contains(&needle))
                        })
                })
            {
                continue;
            }
            let key = if profile.group.trim().is_empty() {
                "未分组".to_string()
            } else {
                profile.group.clone()
            };
            groups.entry(key).or_default().push((index, profile));
        }
        for name in &self.declared_groups {
            groups.entry(name.clone()).or_default();
        }
        if groups.is_empty() {
            groups.entry("未分组".to_string()).or_default();
        }

        for (group, entries) in groups {
            let collapsed = self.collapsed_groups.contains(&group);
            let group_key = group.clone();
            let fold_group = group.clone();
            tree = tree.child(
                div()
                    .id(SharedString::from(format!("group-{group}")))
                    .flex()
                    .items_center()
                    .gap(px(tree_style::GAP))
                    .mx(px(4.))
                    .h(px(tree_style::ROW))
                    .flex_shrink_0()
                    .pl(px(4.))
                    .rounded_md()
                    .cursor_pointer()
                    .bg(gpui::transparent_black())
                    .hover(move |style| style.bg(theme.hover))
                    .on_click(
                        cx.listener(move |this, event: &gpui::ClickEvent, _window, cx| {
                            if event.click_count() != 2 {
                                return;
                            }
                            if !this.collapsed_groups.remove(&group_key) {
                                this.collapsed_groups.insert(group_key.clone());
                            }
                            cx.notify();
                        }),
                    )
                    .child(self.tree_fold_button(
                        SharedString::from(format!("fold-group-{group}")),
                        !collapsed,
                        move |this, cx| {
                            if !this.collapsed_groups.remove(&fold_group) {
                                this.collapsed_groups.insert(fold_group.clone());
                            }
                            cx.notify();
                        },
                        cx,
                    ))
                    .child(icons::icon(
                        "superlink/folder.svg",
                        tree_style::ICON,
                        gpui::Hsla::from(gpui::rgb(0xc88a24)),
                    ))
                    .child(
                        div()
                            .text_size(crate::ui_typography::size(tree_style::FONT))
                            .text_color(theme.text)
                            .child(SharedString::from(group.clone())),
                    )
                    .child(
                        div()
                            .text_size(crate::ui_typography::size(9.0))
                            .px(px(4.))
                            .rounded_full()
                            .bg(theme.border.opacity(0.3))
                            .text_color(theme.muted)
                            .child(format!("{}", entries.len())),
                    ),
            );
            if collapsed {
                continue;
            }
            for (index, profile) in entries {
                let active = index == self.selected;
                // 连接名没有长度上限，超长时截断，避免撑出侧栏。
                let name = SharedString::from(crate::text::shorten(&profile.name, 16));
                let expanded = self.expanded_conns.contains(&index);
                tree = tree.child(
                    div()
                        .id(("profile", index))
                        .flex()
                        .items_center()
                        .gap(px(tree_style::GAP))
                        .mx(px(4.))
                        .h(px(tree_style::ROW))
                        .flex_shrink_0()
                        .pl(px(tree_style::INSET + tree_style::INDENT - 4.))
                        .pr_2()
                        .rounded_md()
                        // 选中态用左侧绿条 + 浅绿底，与对象树的绿色选中语义一致；
                        // 之前只有极淡的灰底，几乎看不出选中。
                        .border_l_2()
                        .border_color(if active {
                            theme.success
                        } else {
                            gpui::transparent_black()
                        })
                        .cursor_pointer()
                        .bg(if active {
                            theme.success_soft
                        } else {
                            theme.sidebar
                        })
                        .hover(move |style| {
                            style.bg(if active {
                                theme.success.opacity(0.18)
                            } else {
                                theme.border.opacity(0.22)
                            })
                        })
                        .on_click(cx.listener(
                            move |this, event: &gpui::ClickEvent, _window, cx| {
                                this.connection_actions = None;
                                this.connection_menu_position = None;
                                this.selected = index;
                                this.workspace = Workspace::Sql;
                                this.sync_selection(cx);
                                if event.click_count() == 2 {
                                    this.toggle_conn(index, cx);
                                }
                                cx.notify();
                            },
                        ))
                        .child(
                            div()
                                .id(SharedString::from(format!("fold-conn-{index}")))
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(12.0))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _event, _window, cx| {
                                    cx.stop_propagation();
                                    this.toggle_conn(index, cx);
                                }))
                                .child(icons::icon(
                                    if expanded {
                                        "shell/chevron-down.svg"
                                    } else {
                                        "shell/chevron-right.svg"
                                    },
                                    12.0,
                                    theme.muted,
                                )),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                                this.selected = index;
                                this.connection_actions = if this.connection_actions == Some(index)
                                {
                                    None
                                } else {
                                    Some(index)
                                };
                                this.connection_delete_confirm = false;
                                let bounds = window.viewport_size();
                                this.connection_menu_position = Some(gpui::point(
                                    event.position.x.min((bounds.width - px(150.)).max(px(0.))),
                                    event.position.y.min((bounds.height - px(180.)).max(px(0.))),
                                ));
                                cx.notify();
                            }),
                        )
                        .child(icons::icon(
                            icons::connection_icon(profile),
                            tree_style::ICON,
                            theme.muted,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(crate::ui_typography::size(tree_style::FONT))
                                .text_color(if active { theme.success } else { theme.text })
                                .font_weight(crate::ui_typography::weight(if active {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                }))
                                .child(name),
                        )
                        .children(
                            self.conn_dbs
                                .get(&index)
                                .is_some_and(|dbs| dbs.is_some())
                                .then(|| {
                                    div()
                                        .size(px(6.0))
                                        .rounded_full()
                                        .bg(theme.success)
                                        .into_any_element()
                                }),
                        ),
                );
                if expanded {
                    tree = tree.child(self.conn_subtree(index, cx));
                }
            }
        }

        column = column.child(
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .child(tree)
                .child(self.object_tree_scroll.render("sql-tree-scrollbar", theme)),
        );

        column = column.child(
            div()
                .id("saved-queries")
                .flex()
                .items_center()
                .gap_2()
                .mx_2()
                .my_1()
                .h(px(28.0))
                .flex_shrink_0()
                .px_2()
                .rounded_md()
                .cursor_pointer()
                .hover(move |style| style.bg(theme.hover))
                .on_click(cx.listener(|this, _event, window, cx| {
                    if !this.park_workbench(cx) {
                        return;
                    }
                    this.workspace = Workspace::Sql;
                    this.query_page
                        .update(cx, |page, cx| page.open_saved(window, cx));
                    cx.notify();
                }))
                .child(icons::icon("superlink/folder-open.svg", 14.0, theme.muted))
                .child(
                    div()
                        .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                        .text_color(theme.muted)
                        .text_size(crate::ui_typography::size(tree_style::FONT))
                        .child("全部已存查询"),
                ),
        );

        column
    }
    pub(super) fn global_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        // 顶部工具栏：图标与文字横排，高度贴近图标行
        div()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .h(px(38.0))
            .w_full()
            .bg(theme.toolbar)
            .border_b_1()
            .border_color(theme.border)
            .child(self.header_action(
                "global-new-query",
                "superlink/new-query.svg",
                "新建查询",
                cx,
                Self::new_query_action,
            ))
            .child(self.header_action(
                "global-new-connection",
                "superlink/link.svg",
                "新建连接",
                cx,
                Self::new_connection_action,
            ))
            .child(self.header_action(
                "global-groups",
                "superlink/all-objects.svg",
                "管理连接分组",
                cx,
                Self::open_groups_action,
            ))
            .child(div().w(px(1.0)).h(px(16.0)).mx_2().bg(theme.border))
            .child(self.header_action(
                "global-history",
                "superlink/history.svg",
                "执行历史",
                cx,
                Self::history_action,
            ))
            .into_any_element()
    }

    pub(super) fn workspace_tab(
        &self,
        workspace: Workspace,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let active = self.workspace == workspace;
        let theme = self.theme;
        let mut line = div()
            .pb(px(3.0))
            .border_b_2()
            .border_color(gpui::transparent_black())
            .text_size(crate::ui_typography::size(14.0))
            .text_color(if active { theme.text } else { theme.muted })
            .child(workspace.label());
        if active {
            line = line.border_color(theme.accent);
        }
        div()
            .id(("workspace", workspace as usize))
            .flex()
            .items_center()
            .justify_center()
            .w(px(MODE_TAB_WIDTH))
            .h_full()
            .cursor_pointer()
            .child(line)
            .on_click(cx.listener(move |this, _event, _window, cx| {
                this.notice = None;
                // 设置 / 分组 / 设计器都是覆盖层，优先级高于工作区内容；
                // 不关掉会让人以为标签没生效。
                this.leave_overlays();
                this.workspace = workspace;
                cx.notify();
            }))
    }

    /// 工具栏按钮：图标与文字同行，紧凑横排。
    pub(super) fn header_action(
        &self,
        id: &'static str,
        icon: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
        handler: fn(&mut Self, &mut Window, &mut Context<Self>),
    ) -> impl IntoElement + use<> {
        let theme = self.theme;
        div()
            .id(id)
            .flex()
            .items_center()
            .gap_1()
            .h(px(26.0))
            .px_2()
            .rounded_md()
            .cursor_pointer()
            .hover(move |style| style.bg(theme.hover))
            .on_click(cx.listener(move |this, _event, window, cx| handler(this, window, cx)))
            .child(icons::icon(icon, 14.0, theme.text))
            .child(
                div()
                    .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                    .text_color(theme.text)
                    .whitespace_nowrap()
                    .child(label),
            )
    }

    /// 标题栏右侧的系统图标按钮：32×30，无边框，悬停给一层浅底。
    pub(super) fn utility_button(
        &self,
        id: &'static str,
        icon: &'static str,
        cx: &mut Context<Self>,
        handler: fn(&mut Self, &mut Window, &mut Context<Self>),
    ) -> impl IntoElement + use<> {
        let theme = self.theme;
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .w(px(32.0))
            .h(px(30.0))
            .rounded_md()
            .cursor_pointer()
            .hover(move |style| style.bg(theme.hover))
            .on_click(cx.listener(move |this, _event, window, cx| handler(this, window, cx)))
            .child(icons::icon(icon, 16.0, theme.muted))
    }

    /// 退出所有覆盖层（设置、分组、设计器），让下一次点击能回到主工作区。
    ///
    /// 这些覆盖层在渲染时优先于工作区内容；只是切换 `workspace` 字段看不出变化，
    /// 会让人以为工具栏按钮没生效。
    pub(super) fn leave_overlays(&mut self) {
        self.groups_open = false;
        self.group_rename = None;
        self.settings_open = false;
        self.designer = None;
    }

    pub(super) fn new_query_action(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.notice = None;
        // 先摘掉覆盖层：若切换因未保存的变更被拒绝，也不能把用户留在旧页面上。
        self.leave_overlays();
        if !self.park_workbench(cx) {
            return;
        }

        self.workspace = Workspace::Sql;
        self.query_page.update(cx, |page, cx| page.add_tab(cx));
        cx.notify();
    }

    pub(super) fn new_connection_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.notice = None;
        self.leave_overlays();
        // 表单在查询页里渲染；先收起对象预览、建表草稿和表数据页，否则弹层会被盖住。
        if !self.park_workbench(cx) {
            return;
        }
        self.workspace = Workspace::Sql;
        self.query_page
            .update(cx, |page, cx| page.open_connection_form(window, cx));
        cx.notify();
    }

    pub(super) fn open_groups_action(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.leave_overlays();
        self.open_groups(cx);
    }

    pub(super) fn history_action(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.notice = None;
        self.leave_overlays();
        self.workspace = Workspace::Sql;
        self.query_page
            .update(cx, |page, cx| page.toggle_history(cx));
        cx.notify();
    }

    pub(super) fn open_settings(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.notice = None;
        self.leave_overlays();
        self.settings_open = true;
        self.settings_section = settings_view::Section::for_workspace(self.workspace);
        let task = cx
            .background_executor()
            .spawn(async { superlink_app::transfer::diagnostics() });
        cx.spawn(async move |this, cx| {
            let rows = task.await;
            let _ = this.update(cx, |this, cx| {
                this.diagnostics = rows;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
