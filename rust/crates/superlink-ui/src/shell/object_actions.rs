use super::*;

pub(super) struct Designer {
    pub(super) profile: Profile,
    pub(super) scope: Entity<SqlEditor>,
    pub(super) name: Entity<SqlEditor>,
    pub(super) error: Option<SharedString>,
    /// 新建库弹窗的「常规 / SQL 预览」标签与字符集下拉状态。
    pub(super) tab: DbDesignerTab,
    pub(super) charset: String,
    pub(super) collation: String,
    pub(super) charsets: Vec<String>,
    pub(super) collations: Vec<String>,
    pub(super) charset_menu: Option<DbDropdown>,
}
#[derive(Clone, Copy, PartialEq)]
pub(super) enum DbDesignerTab {
    General,
    Sql,
}
/// 字符集 / 排序规则下拉的展开状态。
pub(super) struct DbDropdown {
    pub kind: DbDropdownKind,
    pub anchor: gpui::Point<gpui::Pixels>,
}
#[derive(Clone, Copy, PartialEq)]
pub(super) enum DbDropdownKind {
    Charset,
    Collation,
}
impl SuperLinkApp {
    fn open_database_designer(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.profiles.get(self.selected).cloned() else {
            return;
        };
        let editor = |value: &str, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut editor = SqlEditor::new(cx);
                editor.set_text(value.to_string(), cx);
                editor.set_placeholder("数据库名称", cx);
                editor
            })
        };
        self.designer = Some(Designer {
            scope: editor(&profile.config.database, cx),
            profile,
            name: editor("", cx),
            error: None,
            tab: DbDesignerTab::General,
            charset: String::new(),
            collation: String::new(),
            charsets: Vec::new(),
            collations: Vec::new(),
            charset_menu: None,
        });
        self.load_db_charset_options(cx);
        self.connection_actions = None;
        self.connection_menu_position = None;
        cx.notify();
    }

    /// 新建库弹窗当前应显示的 SQL：常规标签实时生成，SQL 预览标签只读展示。
    pub(super) fn designer_database_sql(
        &self,
        cx: &Context<Self>,
    ) -> superlink_sql::SqlResult<String> {
        let Some(form) = self.designer.as_ref() else {
            return Ok(String::new());
        };
        let name = form.name.read(cx).text().trim();
        superlink_sql::create_database_with_options_sql(
            form.profile.sql_dialect(),
            name,
            form.charset.trim(),
            form.collation.trim(),
        )
    }

    pub(super) fn preview_designer(&mut self, cx: &mut Context<Self>) {
        let result = self.designer_database_sql(cx);
        let Some(form) = self.designer.as_mut() else {
            return;
        };
        let scope = form.scope.read(cx).text().trim().to_string();
        match result {
            Ok(sql) => {
                let profile = form.profile.clone();
                self.designer = None;
                self.workspace = Workspace::Sql;
                self.query_page.update(cx, |page, cx| {
                    page.load_table_query(profile, scope, sql, cx)
                });
            }
            Err(error) => form.error = Some(error.to_string().into()),
        }
        cx.notify();
    }
    /// 连接右键菜单：浮层显示在右键位置，动作作用在 `connection_actions` 记录的连接上。
    pub(super) fn connection_actions_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let index = self.connection_actions?;
        let position = self.connection_menu_position?;
        let theme = self.theme;
        let mut panel = div()
            .id("connection-action-menu")
            .absolute()
            .left(position.x)
            .top(position.y)
            .w(px(148.))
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
                this.connection_actions = None;
                this.connection_menu_position = None;
                cx.notify();
            }));
        for (id, label) in [
            ("refresh", "刷新"),
            ("edit", "编辑连接"),
            ("copy", "复制连接"),
            ("database", "新建库"),
            ("disconnect", "断开连接"),
            ("delete", "删除连接"),
        ] {
            let danger = id == "delete";
            let confirm_delete = danger && self.connection_delete_confirm;
            panel = panel.child(
                div()
                    .id(SharedString::from(format!("connection-{index}-{id}")))
                    .h(px(28.))
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded_sm()
                    .cursor_pointer()
                    .text_color(if danger { theme.danger } else { theme.text })
                    .hover(move |style| style.bg(theme.accent_soft))
                    .child(if confirm_delete {
                        "确认删除连接"
                    } else {
                        label
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.selected = index;
                        // 删除是两段确认：第一段只把菜单项换成「确认删除连接」，菜单保持打开。
                        if id == "delete" && !this.connection_delete_confirm {
                            this.connection_delete_confirm = true;
                            cx.notify();
                            return;
                        }
                        this.connection_actions = None;
                        this.connection_menu_position = None;
                        match id {
                            "refresh" => this.reload_connection(index, cx),
                            "disconnect" => this.disconnect_connection(index, cx),
                            "edit" => {
                                this.sync_selection(cx);
                                if this.park_workbench(cx) {
                                    this.query_page.update(cx, |page, cx| {
                                        page.open_edit_connection(window, cx)
                                    });
                                }
                            }
                            "database" => this.open_database_designer(cx),
                            "copy" => this.copy_connection(index, cx),
                            "delete" => this.delete_connection(index, cx),
                            _ => {}
                        }
                        cx.notify();
                    })),
            );
        }
        Some(panel.into_any_element())
    }
    fn copy_connection(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(mut profile) = self.profiles.get(index).cloned() else {
            return;
        };
        let service = self.service.clone();
        let task = cx.background_executor().spawn(async move {
            let credentials = service.credentials(&profile)?.unwrap_or_default();
            profile.id = uuid::Uuid::new_v4().to_string();
            profile.revision = 0;
            profile.secret_ref.clear();
            profile.name = format!("{} 副本", profile.name);
            service.save_with_remember(profile, &credentials, true)?;
            service.list()
        });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |this, cx| {
                match outcome {
                    Ok(profiles) => {
                        this.replace_profiles(profiles, cx);
                        this.connection_actions = None;
                        this.connection_menu_position = None;
                    }
                    Err(error) => this.error = Some(error.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn delete_connection(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.workbench.as_ref().is_some_and(|b| !b.edits.is_empty()) {
            self.error = Some("请先提交或撤销当前变更，再删除连接".into());
            cx.notify();
            return;
        }
        if !self.connection_delete_confirm {
            self.connection_delete_confirm = true;
            cx.notify();
            return;
        }
        let Some(profile) = self.profiles.get(index).cloned() else {
            return;
        };
        let service = self.service.clone();
        let id = profile.id.clone();
        let task = cx.background_executor().spawn(async move {
            service.delete(&profile.id, profile.revision)?;
            service.list()
        });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |this, cx| {
                match outcome {
                    Ok(profiles) => {
                        this.query_page
                            .update(cx, |page, cx| page.forget_profile(&id, cx));
                        this.replace_profiles(profiles, cx);
                        if let Some(cancel) =
                            this.workbench.as_mut().and_then(|b| b.operation.take())
                        {
                            cx.background_executor()
                                .spawn(async move {
                                    cancel.cancel();
                                })
                                .detach();
                        }
                        this.workbench = None;
                        this.table_tab_order
                            .retain(|id| this.parked_workbenches.iter().any(|b| &b.id == id));
                        this.selected = 0;
                        this.connection_actions = None;
                        this.connection_menu_position = None;
                        this.connection_delete_confirm = false;
                        this.expanded_conns.clear();
                        this.expanded_dbs.clear();
                        this.expanded_tables.clear();
                        this.conn_dbs.clear();
                        this.db_tables.clear();
                        this.table_structures.clear();
                        this.column_errors.clear();
                        this.sync_selection(cx);
                    }
                    Err(error) => this.error = Some(error.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn preview_table_operation(&mut self, action: &str, cx: &mut Context<Self>) {
        let Some(bench) = self.workbench.as_ref() else {
            return;
        };
        if !bench.edits.is_empty() {
            return;
        }
        let Some(profile) = self.profiles.get(bench.conn).cloned() else {
            return;
        };
        match superlink_sql::table_mutation_sql(profile.sql_dialect(), &bench.object(), action) {
            Ok(sql) => {
                let scope = bench.database.clone();
                if !self.park_workbench(cx) {
                    return;
                }
                self.query_page.update(cx, |page, cx| {
                    page.load_table_query(profile, scope, sql, cx)
                });
            }
            Err(error) => {
                if let Some(bench) = self.workbench.as_mut() {
                    bench.error = Some(error.to_string().into());
                }
            }
        }
        cx.notify();
    }
}
