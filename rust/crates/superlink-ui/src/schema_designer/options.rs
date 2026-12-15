use super::*;

impl SchemaDesigner {
    /// 选项页：引擎/字符集/排序规则，仅 MySQL 可改，其它方言只读展示。
    pub(super) fn option_page(&self, _cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let mysql = superlink_sql::structure_dialect(self.profile.sql_dialect()) == "mysql";
        let fields: [(&'static str, &str, &Entity<SqlEditor>); 3] = [
            ("引擎", "如 InnoDB", &self.engine),
            ("字符集", "如 utf8mb4", &self.charset),
            ("排序规则", "如 utf8mb4_general_ci", &self.collation),
        ];
        let mut page = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .px_3()
            .py_2()
            .gap_2()
            .text_size(crate::ui_typography::size(12.))
            .child(
                div()
                    .text_color(theme.muted)
                    .child(if mysql && self.is_creating() {
                        "表级选项；留空使用数据库默认值"
                    } else if mysql {
                        "表级选项；修改后会在保存时生成 ALTER TABLE 语句"
                    } else {
                        "该数据源不支持在线修改表选项，仅展示"
                    }),
            );
        for (label, placeholder, editor) in fields {
            page = page.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(80.))
                            .flex_shrink_0()
                            .text_color(theme.muted)
                            .child(label),
                    )
                    .child(
                        div()
                            .w(px(260.))
                            .h(px(30.))
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .px_2()
                            .child(editor.clone()),
                    )
                    .child(div().text_color(theme.muted).child(placeholder)),
            );
        }
        page.into_any_element()
    }

    /// 注释页：整张表的备注。
    pub(super) fn comment_page(&self) -> AnyElement {
        let theme = self.theme;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .px_3()
            .py_2()
            .gap_2()
            .text_size(crate::ui_typography::size(12.))
            .child(
                div()
                    .text_color(theme.muted)
                    .child("表备注（MySQL / PostgreSQL）"),
            )
            .child(
                div()
                    .w(px(560.))
                    .h(px(34.))
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .px_2()
                    .child(self.table_comment.clone()),
            )
            .into_any_element()
    }

    /// SQL 预览页：实时展示当前草稿会执行的语句。
    pub(super) fn sql_preview_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let (text, color) = match self.preview_statements(cx) {
            Ok(statements) if statements.is_empty() => {
                ("当前草稿没有结构变更".to_string(), theme.muted)
            }
            Ok(statements) => (statements.join(";\n"), theme.text),
            Err(error) => (error, theme.danger),
        };
        div()
            .id("schema-sql-preview-page")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .px_3()
            .py_2()
            .text_size(crate::ui_typography::size(11.))
            .text_color(color)
            .child(text)
            .into_any_element()
    }
}
