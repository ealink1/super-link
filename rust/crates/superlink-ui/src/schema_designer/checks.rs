use super::*;
use gpui::MouseButton;

const CHECK_WIDTHS: [f32; 2] = [240., 620.];
const CHECK_HEADERS: [&str; 2] = ["约束名", "检查表达式"];

impl SchemaDesigner {
    /// 检查页：约束名与表达式内联编辑，MySQL/PostgreSQL 可增删。
    pub(super) fn check_grid(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let header = div()
            .flex()
            .h(px(32.))
            .flex_shrink_0()
            .bg(theme.canvas)
            .border_b_1()
            .border_color(theme.border)
            .children(CHECK_HEADERS.into_iter().enumerate().map(|(i, label)| {
                div()
                    .w(px(CHECK_WIDTHS[i]))
                    .h_full()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .px_2()
                    .border_r_1()
                    .border_color(theme.border.opacity(0.5))
                    .text_color(theme.muted)
                    .child(label)
            }));
        let rows = self.checks.iter().enumerate().map(|(i, row)| {
            let select_id = row.id.clone();
            let selected = self.selected_check.as_deref() == Some(row.id.as_str());
            div()
                .id(SharedString::from(format!("schema-check-row-{}", row.id)))
                .flex()
                .h(px(36.))
                .flex_shrink_0()
                .border_b_1()
                .border_color(theme.border)
                .cursor_pointer()
                .bg(if selected {
                    gpui::Hsla::from(gpui::rgb(0x17823b)).opacity(0.12)
                } else if i % 2 == 0 {
                    theme.surface
                } else {
                    theme.canvas
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.selected_check = Some(select_id.clone());
                        cx.notify();
                    }),
                )
                .child(cell(&row.name, CHECK_WIDTHS[0]))
                .child(cell(&row.expression, CHECK_WIDTHS[1]))
        });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .child(
                div()
                    .id("schema-check-horizontal")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_x_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w(px(CHECK_WIDTHS.iter().sum()))
                            .h_full()
                            .child(header)
                            .child(
                                div()
                                    .id("schema-check-vertical")
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_h(px(0.))
                                    .overflow_y_scroll()
                                    .children(rows),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// MySQL 与 PostgreSQL 支持在线增删检查约束，其它方言只读。
    pub(super) fn checks_editable(&self) -> bool {
        let kind = superlink_sql::structure_dialect(self.profile.sql_dialect());
        matches!(kind, "mysql" | "postgres") || (kind == "sqlite" && self.is_creating())
    }

    pub(super) fn add_check(&mut self, cx: &mut Context<Self>) {
        if !self.editable() || !self.checks_editable() || self.checks.len() >= 256 {
            return;
        }
        let mut n = 1;
        while self
            .checks
            .iter()
            .any(|row| row.name.read(cx).text().trim() == format!("ck_{n}"))
        {
            n += 1;
        }
        let row = Self::check_row(
            DesignCheck {
                original: None,
                name: format!("ck_{n}"),
                expression: String::new(),
            },
            cx,
        );
        self.checks.push(row);
        self.changed(cx);
    }

    pub(super) fn drop_check(&mut self, row_id: &str, cx: &mut Context<Self>) {
        if !self.editable() || !self.checks_editable() {
            return;
        }
        let before = self.checks.len();
        self.checks.retain(|row| row.id != row_id);
        if self.checks.len() != before {
            self.changed(cx);
        }
    }
}

fn cell(editor: &Entity<SqlEditor>, width: f32) -> AnyElement {
    div()
        .flex()
        .items_center()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .px_2()
        .child(div().flex_1().min_w(px(0.)).child(editor.clone()))
        .into_any_element()
}
