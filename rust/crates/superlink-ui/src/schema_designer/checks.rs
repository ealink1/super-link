use super::*;

const CHECK_WIDTHS: [f32; 2] = [240., 620.];
const CHECK_HEADERS: [&str; 2] = ["约束名", "检查表达式"];

impl SchemaDesigner {
    /// 检查页：约束名与表达式内联编辑，MySQL/PostgreSQL 可增删。
    pub(super) fn check_grid(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let editable = self.editable() && self.checks_editable();
        let mut panel = div().flex().flex_col().flex_1().min_h(px(0.)).min_w(px(0.));
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .py_1()
                .flex_shrink_0()
                .child(
                    div()
                        .id("schema-add-check")
                        .flex_shrink_0()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .border_1()
                        .border_color(theme.border)
                        .text_color(if editable { theme.text } else { theme.muted })
                        .cursor_pointer()
                        .whitespace_nowrap()
                        .child("＋ 添加检查")
                        .on_click(cx.listener(|this, _, _, cx| this.add_check(cx))),
                )
                .child(
                    div()
                        .text_color(theme.muted)
                        .child(format!("{} 个检查约束", self.checks.len())),
                )
                .child(
                    div()
                        .text_color(theme.muted)
                        .child(if self.checks_editable() {
                            "表达式直接写条件，例如 qty > 0"
                        } else {
                            "该数据源只读展示检查约束"
                        }),
                ),
        );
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
            let delete_id = row.id.clone();
            div()
                .id(SharedString::from(format!("schema-check-row-{}", row.id)))
                .flex()
                .h(px(36.))
                .flex_shrink_0()
                .border_b_1()
                .border_color(theme.border)
                .bg(if i % 2 == 0 {
                    theme.surface
                } else {
                    theme.canvas
                })
                .child(cell(&row.name, CHECK_WIDTHS[0]))
                .child(cell(&row.expression, CHECK_WIDTHS[1]))
                .child(
                    div()
                        .id(SharedString::from(format!("schema-check-drop-{}", row.id)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(28.))
                        .h_full()
                        .flex_shrink_0()
                        .cursor_pointer()
                        .text_color(theme.muted)
                        .hover(move |s| s.text_color(theme.danger))
                        .child("✕")
                        .on_click(cx.listener({
                            let row_id = delete_id.clone();
                            move |this, _, _, cx| this.drop_check(&row_id, cx)
                        })),
                )
        });
        panel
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
    fn checks_editable(&self) -> bool {
        matches!(
            superlink_sql::structure_dialect(self.profile.sql_dialect()),
            "mysql" | "postgres"
        )
    }

    fn add_check(&mut self, cx: &mut Context<Self>) {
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

    fn drop_check(&mut self, row_id: &str, cx: &mut Context<Self>) {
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
