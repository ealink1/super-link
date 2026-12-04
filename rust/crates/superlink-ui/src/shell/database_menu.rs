//! 库节点右键菜单：与 Go 版本的 navigator_menu.go 保持同一组动作。

use super::object_actions::CreateKind;
use super::*;

impl SuperLinkApp {
    pub(super) fn show_database_menu(
        &mut self,
        conn: usize,
        database: String,
        position: gpui::Point<gpui::Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let bounds = window.viewport_size();
        self.database_menu = Some(DatabaseMenu {
            conn,
            database,
            position: gpui::point(
                position.x.min((bounds.width - px(196.)).max(px(0.))),
                position.y.min((bounds.height - px(300.)).max(px(0.))),
            ),
        });
        // 与其它浮层互斥，避免叠在一起。
        self.table_menu = None;
        self.connection_actions = None;
        self.connection_menu_position = None;
        cx.notify();
    }

    pub(super) fn database_menu_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.database_menu.as_ref()?;
        let theme = self.theme;
        let conn = menu.conn;
        let database = menu.database.clone();
        let mut panel = div()
            .id("database-action-menu")
            .absolute()
            .left(menu.position.x)
            .top(menu.position.y)
            .w(px(186.))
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
                this.database_menu = None;
                cx.notify();
            }));
        for (index, (id, label)) in [
            ("query", "新建查询"),
            ("create-table", "新建表"),
            ("refresh", "刷新"),
        ]
        .into_iter()
        .enumerate()
        {
            let database = database.clone();
            panel = panel.child(
                div()
                    .id(("database-menu-action", index))
                    .h(px(28.))
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded_sm()
                    .cursor_pointer()
                    .text_color(theme.text)
                    .hover(move |style| style.bg(theme.accent_soft))
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.database_menu = None;
                        this.run_database_action(id, conn, database.clone(), window, cx);
                    })),
            );
        }
        Some(panel.into_any_element())
    }

    fn run_database_action(
        &mut self,
        action: &str,
        conn: usize,
        database: String,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 动作作用到该库所在的连接，而不是侧栏当前选中的连接。
        self.selected = conn;
        match action {
            "query" => {
                self.sync_selection(cx);
                self.workspace = Workspace::Sql;
                self.query_page.update(cx, |page, cx| {
                    page.add_tab(cx);
                    page.set_scope_override(database, cx);
                });
            }
            "create-table" => {
                self.sync_selection(cx);
                self.open_designer(CreateKind::Table, cx);
                if let Some(form) = self.designer.as_mut() {
                    form.scope
                        .update(cx, |editor, cx| editor.set_text(database, cx));
                }
            }
            "refresh" => self.reload_connection(conn, cx),
            _ => {}
        }
        cx.notify();
    }
}
