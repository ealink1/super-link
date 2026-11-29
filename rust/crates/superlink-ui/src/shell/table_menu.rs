use super::*;

/// 对象右键菜单：树和对象页的行共用，记录目标表与弹出位置。
pub(super) struct TableMenu {
    conn: usize,
    database: String,
    table: String,
    position: gpui::Point<gpui::Pixels>,
}

/// 「复制建表语句」用到的列，来自已缓存的结构快照。
fn create_statements(
    structure: &superlink_drivers::TableStructure,
) -> Vec<superlink_sql::ColumnDefinition> {
    structure
        .columns
        .iter()
        .take(1024)
        .map(|column| superlink_sql::ColumnDefinition {
            name: column.name.clone(),
            data_type: column.data_type.clone(),
            nullable: if column.nullable { "YES" } else { "NO" }.into(),
            key: if column.primary_key { "PRI" } else { "" }.into(),
            default: column.default_value.clone(),
            has_default: column.default_value.is_some(),
            extra: column.extra.clone(),
            ..Default::default()
        })
        .collect()
}

impl SuperLinkApp {
    pub(super) fn show_table_menu(
        &mut self,
        conn: usize,
        database: String,
        table: String,
        position: gpui::Point<gpui::Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let bounds = window.viewport_size();
        self.table_menu = Some(TableMenu {
            conn,
            database,
            table,
            position: gpui::point(
                position.x.min((bounds.width - px(196.)).max(px(0.))),
                position.y.min((bounds.height - px(300.)).max(px(0.))),
            ),
        });
        cx.notify();
    }

    pub(super) fn table_menu_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.table_menu.as_ref()?;
        let theme = self.theme;
        let conn = menu.conn;
        let database = menu.database.clone();
        let table = menu.table.clone();
        let mut panel = div()
            .id("table-action-menu")
            .absolute()
            .left(menu.position.x)
            .top(menu.position.y)
            .w(px(194.))
            .p_1()
            .rounded_md()
            .shadow_md()
            .occlude()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .text_size(px(12.))
            .text_color(theme.text)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.table_menu = None;
                cx.notify();
            }));
        for (index, (id, label)) in [
            ("data", "打开数据"),
            ("design", "设计表"),
            ("ddl", "DDL"),
            ("query", "新建查询"),
            ("copy-name", "复制名称"),
            ("copy-ddl", "复制建表语句"),
            ("clear", "清空表"),
            ("drop", "删除表"),
            ("refresh", "刷新统计"),
        ]
        .into_iter()
        .enumerate()
        {
            let danger = id == "drop";
            let color = if danger { theme.danger } else { theme.text };
            let database = database.clone();
            let table = table.clone();
            panel = panel.child(
                div()
                    .id(("table-menu-action", index))
                    .h(px(28.))
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded_sm()
                    .cursor_pointer()
                    .text_color(color)
                    .hover(move |style| style.bg(theme.accent_soft))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.table_menu = None;
                        this.run_table_action(id, conn, database.clone(), table.clone(), cx);
                    })),
            );
        }
        Some(panel.into_any_element())
    }

    fn run_table_action(
        &mut self,
        action: &str,
        conn: usize,
        database: String,
        table: String,
        cx: &mut Context<Self>,
    ) {
        self.notice = None;
        self.error = None;
        match action {
            "data" => self.open_workbench(conn, database, table, cx),
            "design" => self.open_table_section(
                conn,
                database,
                table,
                crate::workbench::TableSection::Columns,
                cx,
            ),
            "ddl" => {
                self.open_workbench_mode(conn, database.clone(), table.clone(), true, cx);
                let switched = self.workbench.as_ref().is_some_and(|bench| {
                    bench.conn == conn && bench.database == database && bench.table == table
                });
                if !switched {
                    return;
                }
                if let Some(bench) = self.workbench.as_mut() {
                    bench.tab = crate::workbench::WorkbenchTab::Ddl;
                    bench.ddl_source = None;
                }
                self.fetch_workbench_ddl(cx);
            }
            "query" => {
                self.new_query_action_detached(cx);
            }
            "copy-name" => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(table.clone()));
                self.notice = Some(format!("已复制表名 {table}").into());
            }
            "copy-ddl" => self.copy_table_ddl(conn, &database, &table, cx),
            "clear" => self.preview_table_mutation(conn, &database, &table, "clear", cx),
            "drop" => self.preview_table_mutation(conn, &database, &table, "drop", cx),
            "refresh" => {
                self.table_counts
                    .retain(|(index, db, _), _| *index != conn || db != &database);
                self.fetch_table_counts(conn, database, cx);
                self.notice = Some("正在刷新表统计".into());
            }
            _ => {}
        }
        cx.notify();
    }

    fn new_query_action_detached(&mut self, cx: &mut Context<Self>) {
        if !self.park_workbench(cx) {
            return;
        }
        if self
            .structure_edit
            .as_ref()
            .is_some_and(|e| !e.pending.is_empty())
        {
            self.error = Some("请先完成结构变更".into());
            return;
        }
        self.structure_edit = None;
        self.workspace = Workspace::Sql;
        self.query_page.update(cx, |page, cx| page.add_tab(cx));
    }

    fn copy_table_ddl(&mut self, conn: usize, database: &str, table: &str, cx: &mut Context<Self>) {
        let Some(profile) = self.profiles.get(conn).cloned() else {
            return;
        };
        let dialect = profile.sql_dialect().to_owned();
        let object = superlink_sql::Object {
            name: table.to_owned(),
            scope: database.to_owned(),
            kind: "table".into(),
            schema: String::new(),
        };
        let cached = self
            .table_structures
            .get(&(conn, database.to_owned(), table.to_owned()))
            .cloned();
        if let Some(structure) = cached {
            self.apply_copied_ddl(&dialect, &object, &structure, cx);
            return;
        }
        // 结构还没缓存：临时取一次，回来后直接复制，不必先进结构页。
        let queries = self.queries.clone();
        let profiles = self.service.clone();
        let database = database.to_owned();
        let table = table.to_owned();
        let task = cx.background_executor().spawn(async move {
            let credentials = read_credentials(&profiles, &profile)?;
            queries.structure(&profile, &credentials, &database, &table)
        });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            this.update(cx, |this, cx| {
                match outcome {
                    Ok(structure) => this.apply_copied_ddl(&dialect, &object, &structure, cx),
                    Err(error) => this.error = Some(error.to_string().into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn apply_copied_ddl(
        &mut self,
        dialect: &str,
        object: &superlink_sql::Object,
        structure: &superlink_drivers::TableStructure,
        cx: &mut Context<Self>,
    ) {
        let columns = create_statements(structure);
        match superlink_sql::build_create_table(dialect, object, &columns) {
            Ok(sql) => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(sql));
                self.notice = Some("已复制建表语句".into());
            }
            Err(error) => self.error = Some(error.to_string().into()),
        }
    }

    fn preview_table_mutation(
        &mut self,
        conn: usize,
        database: &str,
        table: &str,
        action: &str,
        cx: &mut Context<Self>,
    ) {
        if self.workbench.as_ref().is_some_and(|b| !b.edits.is_empty()) {
            self.error = Some("请先提交或撤销当前数据编辑".into());
            return;
        }
        let Some(profile) = self.profiles.get(conn).cloned() else {
            return;
        };
        let object = superlink_sql::Object {
            name: table.to_owned(),
            scope: database.to_owned(),
            kind: "table".into(),
            schema: String::new(),
        };
        match superlink_sql::table_mutation_sql(profile.sql_dialect(), &object, action) {
            Ok(sql) => {
                if !self.park_workbench(cx) {
                    return;
                }
                self.workspace = Workspace::Sql;
                self.query_page.update(cx, |page, cx| {
                    page.load_table_query(profile, database.to_owned(), sql, cx)
                });
            }
            Err(error) => self.error = Some(error.to_string().into()),
        }
    }
}
