use super::*;

const MENU_WIDTH: f32 = 204.;
const MENU_MAX_HEIGHT: f32 = 420.;

/// 对象右键菜单：树和对象页的行共用，记录目标表与弹出位置。
pub(super) struct TableMenu {
    conn: usize,
    database: String,
    entry: superlink_drivers::TableEntry,
    position: gpui::Point<gpui::Pixels>,
    max_height: gpui::Pixels,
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
        entry: superlink_drivers::TableEntry,
        position: gpui::Point<gpui::Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let bounds = window.viewport_size();
        let max_height = px(MENU_MAX_HEIGHT).min(bounds.height);
        self.table_menu = Some(TableMenu {
            max_height,
            conn,
            database,
            entry,
            position: gpui::point(
                position.x.min((bounds.width - px(MENU_WIDTH)).max(px(0.))),
                position.y.min((bounds.height - max_height).max(px(0.))),
            ),
        });
        cx.notify();
    }

    pub(super) fn table_menu_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.table_menu.as_ref()?;
        let theme = self.theme;
        let conn = menu.conn;
        let database = menu.database.clone();
        let table = menu.entry.name.clone();
        let mut panel = div()
            .id("table-action-menu")
            .absolute()
            .left(menu.position.x)
            .top(menu.position.y)
            .w(px(MENU_WIDTH))
            .max_h(menu.max_height)
            .overflow_y_scroll()
            .p_1()
            .rounded_md()
            .shadow_md()
            .occlude()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .text_size(crate::ui_typography::size(12.))
            .text_color(theme.text)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.table_menu = None;
                cx.notify();
            }));
        let can_export = self
            .profiles
            .get(conn)
            .is_some_and(superlink_app::database_export::supported);
        let can_truncate = matches!(menu.entry.kind.as_str(), "" | "table")
            && self.profiles.get(conn).is_some_and(|profile| {
                let dialect = profile.sql_dialect();
                dialect != "sqlite" && superlink_sql::can_mutate_table(dialect)
            });
        for (group, actions) in [
            (
                "查看与查询",
                &[
                    ("data", "打开数据", "superlink/table.svg"),
                    ("design", "设计表", "superlink/table-design.svg"),
                    ("ddl", "查看 DDL", "shell/code.svg"),
                    ("query", "新建查询", "superlink/new-query.svg"),
                ][..],
            ),
            (
                "复制与导出",
                &[
                    ("copy-name", "复制名称", "shell/copy.svg"),
                    ("copy-ddl", "复制建表语句", "shell/copy.svg"),
                    ("export-table", "导出表…", "shell/upload.svg"),
                    ("export-structure", "导出表结构…", "shell/file-code.svg"),
                ][..],
            ),
            (
                "维护",
                &[
                    ("refresh", "刷新统计", "shell/refresh-cw.svg"),
                    ("clear", "清空表", "shell/trash-2.svg"),
                    ("truncate", "截断表", "shell/trash-2.svg"),
                    ("drop", "删除表", "shell/trash-2.svg"),
                ][..],
            ),
        ] {
            panel = panel.child(
                div()
                    .h(px(23.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .px_3()
                    .when(group != "查看与查询", |heading| {
                        heading
                            .border_t_1()
                            .border_color(theme.border.opacity(0.65))
                    })
                    .text_size(crate::ui_typography::size(11.))
                    .text_color(theme.muted)
                    .child(group),
            );
            for &(id, label, icon) in actions {
                if (id.starts_with("export-") && !can_export) || (id == "truncate" && !can_truncate)
                {
                    continue;
                }
                let danger = matches!(id, "clear" | "truncate" | "drop");
                let color = if danger { theme.danger } else { theme.text };
                let database = database.clone();
                let table = table.clone();
                panel = panel.child(
                    div()
                        .id(id)
                        .h(px(28.))
                        .flex_shrink_0()
                        .gap_2()
                        .px_3()
                        .flex()
                        .items_center()
                        .rounded_sm()
                        .cursor_pointer()
                        .text_color(color)
                        .hover(move |style| {
                            style.bg(if danger {
                                theme.danger.opacity(0.10)
                            } else {
                                theme.accent_soft
                            })
                        })
                        .child(icons::icon(
                            icon,
                            14.,
                            if danger { theme.danger } else { theme.muted },
                        ))
                        .child(label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.table_menu = None;
                            this.run_table_action(
                                id,
                                conn,
                                database.clone(),
                                table.clone(),
                                window,
                                cx,
                            );
                        })),
                );
            }
        }
        Some(panel.into_any_element())
    }

    fn run_table_action(
        &mut self,
        action: &str,
        conn: usize,
        database: String,
        table: String,
        window: &mut Window,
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
            "query" => self.new_query_for_table(conn, database, &table, window, cx),
            "copy-name" => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(table.clone()));
                self.notice = Some(format!("已复制表名 {table}").into());
            }
            "copy-ddl" => self.copy_table_ddl(conn, &database, &table, cx),
            "export-table" | "export-structure" => {
                let mode = if action == "export-structure" {
                    superlink_app::database_export::Mode::Structure
                } else {
                    superlink_app::database_export::Mode::StructureAndData
                };
                self.choose_table_export(conn, database, table, mode, window, cx);
            }
            "clear" | "truncate" | "drop" => {
                self.preview_table_mutation(conn, &database, &table, action, cx)
            }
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

    fn new_query_for_table(
        &mut self,
        conn: usize,
        database: String,
        table: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(profile) = self.profiles.get(conn) else {
            return;
        };
        if superlink_domain::resolve(&profile.config.kind)
            .is_ok_and(|driver| driver.family != superlink_domain::Family::Sql)
        {
            self.new_query_action(window, cx);
            return;
        }
        let dialect = profile.sql_dialect();
        let object = superlink_app::table_design::design_object(dialect, &database, table);
        let target = match superlink_sql::object_name(dialect, &object) {
            Ok(target) => target,
            Err(error) => {
                self.error = Some(error.to_string().into());
                return;
            }
        };
        if !self.park_workbench(cx) {
            return;
        }
        self.selected = conn;
        self.sync_selection(cx);
        self.workspace = Workspace::Sql;
        self.query_page.update(cx, |page, cx| {
            page.add_tab(cx);
            page.load_sql(format!("SELECT * FROM {target};"), cx);
            page.set_scope_override(database, cx);
        });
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
