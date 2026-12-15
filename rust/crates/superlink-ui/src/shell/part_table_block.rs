use super::*;

impl SuperLinkApp {
    pub(super) fn table_block(
        &self,
        index: usize,
        database: String,
        entry: &superlink_drivers::TableEntry,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let object_indent = tree_style::object_indent(&database);
        let table_indent = object_indent + tree_style::INDENT;
        let name = entry.name.clone();
        let is_view = entry.kind == "view";
        let selection = (index, database.clone(), name.clone());
        let active = self.selected_table.as_ref() == Some(&selection);
        let expanded = self
            .expanded_tables
            .contains(&(index, database.clone(), name.clone()));
        let toggle_name = entry.name.clone();
        let edit_database = database.clone();
        let open_name = entry.name.clone();
        let open_database = database.clone();
        let menu_database = database.clone();
        let menu_entry = entry.clone();
        let mut block = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .min_w(px(0.))
            .overflow_hidden();
        block = block.child(
            div()
                .id(SharedString::from(format!("table-{index}-{}", entry.name)))
                .flex()
                .items_center()
                .gap(px(tree_style::GAP))
                .pl(px(table_indent))
                .pr_2()
                .h(px(tree_style::ROW))
                .flex_shrink_0()
                .bg(if active {
                    theme.success.opacity(0.18)
                } else {
                    gpui::transparent_black()
                })
                .rounded_md()
                .hover(move |style| {
                    style.bg(if active {
                        theme.success.opacity(0.18)
                    } else {
                        theme.hover
                    })
                })
                .child(
                    div()
                        .id(SharedString::from(format!("fold-{index}-{}", entry.name)))
                        .w(px(12.0))
                        .flex_shrink_0()
                        .flex()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            this.toggle_table(index, edit_database.clone(), toggle_name.clone(), cx)
                        }))
                        .child(icons::icon(
                            if expanded {
                                "shell/chevron-down.svg"
                            } else {
                                "shell/chevron-right.svg"
                            },
                            12.,
                            theme.muted,
                        )),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("open-{index}-{}", entry.name)))
                        .flex()
                        .flex_1()
                        .items_center()
                        .gap(px(tree_style::GAP))
                        .min_w(px(0.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .cursor_pointer()
                        .on_click(cx.listener(
                            move |this, event: &gpui::ClickEvent, _window, cx| {
                                this.selected_table = Some(selection.clone());
                                if event.click_count() == 2 {
                                    this.open_workbench(
                                        index,
                                        open_database.clone(),
                                        open_name.clone(),
                                        cx,
                                    );
                                }
                                cx.notify();
                            },
                        ))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.show_table_menu(
                                    index,
                                    menu_database.clone(),
                                    menu_entry.clone(),
                                    event.position,
                                    window,
                                    cx,
                                );
                            }),
                        )
                        .child(icons::icon(
                            if is_view {
                                "superlink/view.svg"
                            } else {
                                "superlink/table.svg"
                            },
                            tree_style::ICON,
                            theme.muted,
                        ))
                        .child(
                            div()
                                .text_size(crate::ui_typography::size(tree_style::FONT))
                                .text_color(theme.text)
                                .child(SharedString::from(entry.name.clone())),
                        )
                        .children(self.table_row_label(index, &database, &entry.name).map(
                            |count| {
                                div()
                                    .text_size(crate::ui_typography::size(10.))
                                    .text_color(theme.muted)
                                    .child(count)
                            },
                        )),
                ),
        );

        if expanded {
            block =
                block.child(self.table_sections(index, &database, &entry.name, table_indent, cx));
        }
        block.into_any_element()
    }

    pub(super) fn conn_subtree(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let mut subtree = div().flex().flex_col().flex_shrink_0();
        match self.conn_dbs.get(&index) {
            None | Some(None) => {
                subtree = subtree.child(
                    div()
                        .pl(px(30.))
                        .text_size(crate::ui_typography::size(tree_style::FONT))
                        .text_color(theme.muted)
                        .child(
                            self.conn_db_note
                                .get(&index)
                                .cloned()
                                .unwrap_or_else(|| "加载中…".into()),
                        ),
                );
            }
            Some(Some(databases)) if databases.is_empty() => {
                if let Some(note) = self.conn_db_note.get(&index) {
                    subtree = subtree.child(
                        div()
                            .pl(px(30.))
                            .text_size(crate::ui_typography::size(tree_style::FONT))
                            .text_color(theme.muted)
                            .child(note.clone()),
                    );
                }
                match self.db_tables.get(&(index, String::new())) {
                    Some(Some(tables)) => {
                        if tables.is_empty() {
                            subtree = subtree.child(self.empty_table_list(index, "", 30.));
                        }
                        subtree = subtree.child(self.grouped_objects(index, "", tables, cx));
                    }
                    _ => {
                        subtree = subtree.child(
                            div()
                                .pl(px(30.))
                                .text_size(crate::ui_typography::size(tree_style::FONT))
                                .text_color(theme.muted)
                                .child("加载中…"),
                        )
                    }
                }
            }
            Some(Some(databases)) => {
                if let Some(note) = self.conn_db_note.get(&index) {
                    subtree = subtree.child(
                        div()
                            .pl(px(30.))
                            .text_size(crate::ui_typography::size(tree_style::FONT))
                            .text_color(theme.muted)
                            .child(note.clone()),
                    );
                }
                for database in databases.iter().take(100) {
                    let expanded = self.expanded_dbs.contains(&(index, database.clone()));
                    let toggle_db = database.clone();
                    let fold_db = database.clone();
                    let menu_db = database.clone();
                    subtree = subtree.child(
                        div()
                            .id(SharedString::from(format!("db-{index}-{database}")))
                            .flex()
                            .items_center()
                            .gap(px(tree_style::GAP))
                            .h(px(tree_style::ROW))
                            .flex_shrink_0()
                            .pl(px(tree_style::INSET + tree_style::INDENT * 2.))
                            .pr_2()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |style| style.bg(theme.hover))
                            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                                if event.click_count() == 2 {
                                    this.toggle_db(index, toggle_db.clone(), cx);
                                } else {
                                    this.open_object_preview(index, toggle_db.clone(), cx);
                                }
                            }))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(
                                    move |this, event: &gpui::MouseDownEvent, window, cx| {
                                        cx.stop_propagation();
                                        this.show_database_menu(
                                            index,
                                            menu_db.clone(),
                                            event.position,
                                            window,
                                            cx,
                                        );
                                    },
                                ),
                            )
                            .child(self.tree_fold_button(
                                SharedString::from(format!("fold-db-{index}-{database}")),
                                expanded,
                                move |this, cx| this.toggle_db(index, fold_db.clone(), cx),
                                cx,
                            ))
                            .child(icons::icon(
                                "superlink/database.svg",
                                tree_style::ICON,
                                gpui::Hsla::from(gpui::rgb(0x087ba3)),
                            ))
                            .child(
                                div()
                                    .text_size(crate::ui_typography::size(tree_style::FONT))
                                    .text_color(theme.text)
                                    .child(SharedString::from(database.clone())),
                            ),
                    );
                    if !expanded {
                        continue;
                    }
                    match self.db_tables.get(&(index, database.clone())) {
                        Some(Some(tables)) => {
                            if tables.is_empty() {
                                subtree =
                                    subtree.child(self.empty_table_list(index, database, 44.));
                            }
                            subtree =
                                subtree.child(self.grouped_objects(index, database, tables, cx));
                        }
                        _ => {
                            subtree = subtree.child(
                                div()
                                    .pl(px(44.))
                                    .text_size(crate::ui_typography::size(tree_style::FONT))
                                    .text_color(theme.muted)
                                    .child("加载中…"),
                            )
                        }
                    }
                }
            }
        }
        subtree.into_any_element()
    }

    fn empty_table_list(&self, index: usize, database: &str, indent: f32) -> impl IntoElement {
        let (message, color) = self
            .column_errors
            .get(&(index, database.to_owned(), String::new()))
            .map_or_else(
                || ("没有表".into(), self.theme.muted),
                |error| {
                    (
                        SharedString::from(format!("加载表失败：{error}")),
                        self.theme.danger,
                    )
                },
            );
        div()
            .pl(px(indent))
            .pr_2()
            .text_size(crate::ui_typography::size(tree_style::FONT))
            .text_color(color)
            .child(message)
    }

    pub(super) fn sidebar_icon_button(
        &self,
        id: &'static str,
        icon: &'static str,
        active: bool,
        cx: &mut Context<Self>,
        handler: fn(&mut Self, &mut Window, &mut Context<Self>),
    ) -> impl IntoElement + use<> {
        let theme = self.theme;
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .w(px(28.0))
            .h(px(28.0))
            .flex_shrink_0()
            .rounded_md()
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
                    theme.hover
                })
            })
            .on_click(cx.listener(move |this, _event, window, cx| handler(this, window, cx)))
            .child(icons::icon(
                icon,
                12.0,
                if active { theme.success } else { theme.muted },
            ))
    }

    pub(super) fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = !self.search_open;
        if self.search_open {
            use gpui::Focusable as _;
            let handle = self.sql_search.read(cx).focus_handle(cx);
            window.focus(&handle);
        } else {
            self.sql_search
                .update(cx, |editor, cx| editor.set_text("", cx));
        }
        cx.notify();
    }

    pub(super) fn locate_connection(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let index = self.selected;
        self.expanded_conns.insert(index);
        if !self.conn_dbs.contains_key(&index) {
            self.fetch_databases(index, cx);
        }
        self.workspace = Workspace::Sql;
        self.sync_selection(cx);
        cx.notify();
    }

    pub(super) fn refresh_connections(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_profiles(None, cx);
    }

    /// 丢弃元数据缓存并按当前展开的节点重新加载连接、库与表。
    /// 断开连接：Rust 侧连接按需建立、没有持久会话，断开即丢弃该连接的
    /// 元数据缓存与状态灯，折叠节点并取消进行中的取数（对应 Go 的
    /// `disconnectSelected` + `resetDisconnectedConnection`）。
    pub(super) fn disconnect_connection(&mut self, index: usize, cx: &mut Context<Self>) {
        let name = self
            .profiles
            .get(index)
            .map(|profile| profile.name.clone())
            .unwrap_or_default();
        let dbs: Vec<String> = self
            .expanded_dbs
            .iter()
            .filter(|(conn, _)| *conn == index)
            .map(|(_, database)| database.clone())
            .collect();
        self.conn_dbs.remove(&index);
        self.conn_db_note.remove(&index);
        self.db_tables.retain(|(conn, _), _| *conn != index);
        self.table_structures
            .retain(|(conn, _, _), _| *conn != index);
        self.table_counts.retain(|(conn, _, _), _| *conn != index);
        self.column_errors.retain(|(conn, _, _), _| *conn != index);
        self.prefetching.retain(|(conn, _)| *conn != index);
        // 折叠节点：再次展开时按需重新连接并加载。
        self.expanded_conns.remove(&index);
        for database in dbs {
            self.expanded_dbs.remove(&(index, database));
        }
        // 关闭该连接上正在执行的工作台查询。
        if self
            .workbench
            .as_ref()
            .is_some_and(|bench| bench.conn == index)
            && let Some(cancel) = self
                .workbench
                .as_mut()
                .and_then(|bench| bench.operation.take())
        {
            cx.background_executor()
                .spawn(async move {
                    cancel.cancel();
                })
                .detach();
        }
        self.sync_catalog(cx);
        self.notice = Some(format!("已断开：{name}").into());
        cx.notify();
    }

    pub(super) fn reload_connections(&mut self, cx: &mut Context<Self>) {
        let expanded: Vec<usize> = self.expanded_conns.iter().copied().collect();
        let expanded_dbs: Vec<(usize, String)> = self.expanded_dbs.iter().cloned().collect();
        self.conn_dbs.clear();
        self.conn_db_note.clear();
        self.db_tables.clear();
        self.table_structures.clear();
        self.table_counts.clear();
        self.column_errors.clear();
        self.prefetching.clear();
        self.sync_catalog(cx);
        for index in expanded {
            self.expanded_conns.insert(index);
            self.fetch_databases(index, cx);
        }
        for (index, database) in expanded_dbs {
            self.expanded_dbs.insert((index, database.clone()));
            self.fetch_tables(index, database, cx);
        }
        cx.notify();
    }

    pub(super) fn reload_connection(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(profile) = self.profiles.get(index) {
            self.refresh_profiles(Some((profile.id.clone(), false)), cx);
        }
    }

    /// 丢弃该连接的库和表缓存，按展开状态重新拉取。
    pub(super) fn reload_connection_metadata(&mut self, index: usize, cx: &mut Context<Self>) {
        let expanded_dbs: Vec<String> = self
            .expanded_dbs
            .iter()
            .filter(|(conn, _)| *conn == index)
            .map(|(_, database)| database.clone())
            .collect();
        self.conn_dbs.remove(&index);
        self.conn_db_note.remove(&index);
        self.db_tables.retain(|(conn, _), _| *conn != index);
        self.table_structures
            .retain(|(conn, _, _), _| *conn != index);
        self.table_counts.retain(|(conn, _, _), _| *conn != index);
        self.column_errors.retain(|(conn, _, _), _| *conn != index);
        self.prefetching.retain(|(conn, _)| *conn != index);
        self.sync_catalog(cx);
        if self.expanded_conns.contains(&index) {
            self.fetch_databases(index, cx);
        }
        for database in expanded_dbs {
            self.fetch_tables(index, database, cx);
        }
        self.notice = Some("已刷新连接元数据".into());
        cx.notify();
    }

    pub(super) fn open_connection_menu(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.open_groups(cx);
    }

    pub(super) fn filter_all(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.filter_kind.clear();
        cx.notify();
    }

    pub(super) fn filter_tables(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.filter_kind = "table".into();
        cx.notify();
    }

    pub(super) fn filter_views(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.filter_kind = "view".into();
        cx.notify();
    }

    pub(super) fn filter_functions(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.filter_kind = "function".into();
        cx.notify();
    }

    pub(super) fn saved_queries_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.park_workbench(cx) {
            return;
        }
        self.workspace = Workspace::Sql;
        self.query_page
            .update(cx, |page, cx| page.open_saved(window, cx));
        cx.notify();
    }

    pub(super) fn saved_open_indicator(&self, cx: &Context<Self>) -> bool {
        self.query_page.read(cx).saved_open()
    }
}
