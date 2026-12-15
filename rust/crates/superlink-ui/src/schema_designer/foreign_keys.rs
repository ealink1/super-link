use super::*;
use gpui::MouseButton;
use superlink_sql::create_table::{ForeignKeyDefinition, ReferentialAction};

const WIDTHS: [f32; 7] = [144., 148., 130., 144., 148., 120., 120.];

pub(super) struct ForeignKeyDraft([Entity<SqlEditor>; 7]);

fn text(editor: &Entity<SqlEditor>, cx: &gpui::App) -> String {
    editor.read(cx).text().trim().into()
}

impl ForeignKeyDraft {
    fn new(kind: &str, cx: &mut Context<SchemaDesigner>) -> Self {
        let scope = SchemaDesigner::input("", "留空使用当前命名空间", cx);
        if kind == "sqlite" {
            scope.update(cx, |editor, cx| {
                editor.set_placeholder("同一数据库", cx);
                editor.set_enabled(false, cx);
            });
        }
        Self([
            SchemaDesigner::input("", "例如 fk_customer", cx),
            SchemaDesigner::input("", "例如 customer_id", cx),
            scope,
            SchemaDesigner::input("", "例如 customers", cx),
            SchemaDesigner::input("", "例如 id", cx),
            SchemaDesigner::input("NO ACTION", "例如 CASCADE", cx),
            SchemaDesigner::input("NO ACTION", "例如 RESTRICT", cx),
        ])
    }

    pub(super) fn set_enabled(
        &self,
        enabled: bool,
        sqlite: bool,
        cx: &mut Context<SchemaDesigner>,
    ) {
        for (index, editor) in self.0.iter().enumerate() {
            editor.update(cx, |editor, cx| {
                editor.set_enabled(enabled && !(sqlite && index == 2), cx)
            });
        }
    }

    pub(super) fn definition(
        &self,
        cx: &gpui::App,
    ) -> superlink_sql::SqlResult<ForeignKeyDefinition> {
        let [
            name,
            columns,
            scope,
            table,
            references,
            on_delete,
            on_update,
        ] = &self.0;
        let name = text(name, cx);
        let action = |input| {
            ReferentialAction::parse(&text(input, cx))
                .map_err(|err| superlink_sql::SqlError::new(format!("外键 {name}：{err}")))
        };
        let list = |input| {
            text(input, cx)
                .split(',')
                .map(|part| part.trim().into())
                .collect()
        };
        Ok(ForeignKeyDefinition {
            on_delete: action(on_delete)?,
            on_update: action(on_update)?,
            name,
            columns: list(columns),
            reference_scope: text(scope, cx),
            reference_table: text(table, cx),
            reference_columns: list(references),
        })
    }
}

impl SchemaDesigner {
    pub(super) fn add_foreign_key(&mut self, cx: &mut Context<Self>) {
        if self.editable() && self.is_creating() && self.foreign_keys.len() < 256 {
            self.selected_foreign_key = Some(self.foreign_keys.len());
            self.foreign_keys.push(ForeignKeyDraft::new(
                superlink_sql::structure_dialect(self.profile.sql_dialect()),
                cx,
            ));
            self.changed(cx);
        }
    }

    pub(super) fn delete_foreign_key(&mut self, cx: &mut Context<Self>) {
        if self.editable()
            && self.is_creating()
            && let Some(index) = self.selected_foreign_key.take()
            && index < self.foreign_keys.len()
        {
            self.foreign_keys.remove(index);
            self.changed(cx);
        }
    }

    pub(super) fn foreign_key_grid(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let kind = superlink_sql::structure_dialect(self.profile.sql_dialect());
        let scope = if kind == "postgres" {
            "引用模式"
        } else {
            "引用数据库"
        };
        let header = div()
            .flex()
            .h(px(32.))
            .flex_shrink_0()
            .bg(theme.canvas)
            .border_b_1()
            .border_color(theme.border)
            .children(
                [
                    "约束名",
                    "本表字段",
                    scope,
                    "引用表",
                    "引用字段",
                    "删除时",
                    "更新时",
                ]
                .into_iter()
                .zip(WIDTHS)
                .map(|(label, width)| {
                    div()
                        .w(px(width))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .px_2()
                        .text_color(theme.muted)
                        .child(label)
                }),
            );
        div()
            .id("schema-foreign-draft")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .overflow_scroll()
            .child(
                div()
                    .w(px(WIDTHS.iter().sum()))
                    .flex()
                    .flex_col()
                    .child(header)
                    .children(self.foreign_keys.is_empty().then(|| {
                        div()
                            .px_3()
                            .py_2()
                            .text_color(theme.muted)
                            .child("使用工具栏的加号添加外键")
                    }))
                    .children(self.foreign_keys.iter().enumerate().map(|(index, row)| {
                        div()
                            .id(("schema-fk-row", index))
                            .flex()
                            .h(px(36.))
                            .flex_shrink_0()
                            .border_b_1()
                            .border_color(theme.border)
                            .bg(if self.selected_foreign_key == Some(index) {
                                theme.success_soft
                            } else if index % 2 == 0 {
                                theme.surface
                            } else {
                                theme.canvas
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    this.selected_foreign_key = Some(index);
                                    cx.notify();
                                }),
                            )
                            .children(
                                row.0
                                    .iter()
                                    .zip(WIDTHS)
                                    .map(|(editor, width)| self.editor_cell(editor, width)),
                            )
                    })),
            )
            .child(
                div()
                    .px_3()
                    .py_2()
                    .text_color(theme.muted)
                    .child("组合字段按顺序用逗号分隔；动作示例：CASCADE、RESTRICT、SET NULL。"),
            )
            .into_any_element()
    }
}
