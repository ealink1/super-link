use super::*;
impl SchemaDesigner {
    pub(super) fn button(
        &self,
        id: &'static str,
        label: &'static str,
        enabled: bool,
        handler: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        div()
            .id(id)
            .flex_shrink_0()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .text_color(if enabled { theme.text } else { theme.muted })
            .bg(if enabled && matches!(id, "schema-save" | "schema-apply") {
                theme.accent
            } else {
                theme.surface
            })
            .when(
                enabled && matches!(id, "schema-save" | "schema-apply"),
                |s| s.text_color(theme.surface),
            )
            .when(enabled, |s| {
                s.cursor_pointer()
                    .hover(move |s| s.border_color(theme.accent))
            })
            .whitespace_nowrap()
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                if enabled {
                    handler(this, cx);
                }
            }))
            .into_any_element()
    }
    pub(super) fn panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let editable = self.editable();
        let selected = !self.selected.is_empty();
        let mut panel = div()
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _, _| {
                if event.pressed_button.is_none() {
                    this.dragging = None;
                }
            }))
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .bg(theme.surface)
            .text_size(crate::ui_typography::size(12.))
            .text_color(theme.text);
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .h(px(38.))
                .flex_shrink_0()
                .child(self.tool_row(cx)),
        );
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .h(px(34.))
                .flex_shrink_0()
                .border_t_1()
                .border_b_1()
                .border_color(theme.border)
                .child(self.section_tabs(cx)),
        );
        if let Some(name) = &self.create_name {
            panel = panel.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .flex_shrink_0()
                    .child("表名")
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .w(px(260.))
                            .h(px(30.))
                            .px_2()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .child(name.clone()),
                    ),
            );
        }
        if self.comment_open && self.section != TableSection::Comment {
            panel = panel.child(
                div()
                    .flex()
                    .items_center()
                    .h(px(34.))
                    .flex_shrink_0()
                    .gap_2()
                    .px_3()
                    .child("表备注")
                    .child(div().flex_1().child(self.table_comment.clone())),
            );
        }
        if self.copy_open {
            panel = panel.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .flex_shrink_0()
                    .child(self.button(
                        "schema-copy-existing",
                        if self.copy_new {
                            "○ 已有表"
                        } else {
                            "● 已有表"
                        },
                        editable,
                        |this, cx| {
                            this.copy_new = false;
                            this.plan = None;
                            cx.notify();
                        },
                        cx,
                    ))
                    .child(self.button(
                        "schema-copy-new",
                        if self.copy_new {
                            "● 新建表"
                        } else {
                            "○ 新建表"
                        },
                        editable,
                        |this, cx| {
                            this.copy_new = true;
                            this.plan = None;
                            cx.notify();
                        },
                        cx,
                    ))
                    .child(
                        div()
                            .w(px(200.))
                            .h(px(30.))
                            .border_1()
                            .border_color(theme.border)
                            .px_2()
                            .child(self.target.clone()),
                    )
                    .child(self.button(
                        "schema-copy-preview",
                        "预览目标表变更",
                        editable && selected,
                        |this, cx| this.prepare_copy(cx),
                        cx,
                    ))
                    .child(div().text_color(theme.muted).child(if self.copy_new {
                        "将所选字段复制到新表"
                    } else {
                        "已有表只追加字段，不复制主键/自增约束"
                    })),
            );
        }
        if let Some(note) = &self.note {
            panel = panel.child(
                div()
                    .px_3()
                    .py_1()
                    .flex_shrink_0()
                    .text_color(theme.muted)
                    .child(note.clone()),
            );
        }
        if self.discard_confirm {
            panel = panel.child(
                div()
                    .px_3()
                    .flex()
                    .gap_2()
                    .flex_shrink_0()
                    .child(self.button(
                        "schema-discard-refresh",
                        "放弃草稿并刷新",
                        !self.busy,
                        |this, cx| this.reload(cx),
                        cx,
                    ))
                    .child(self.button(
                        "schema-keep-draft",
                        "保留草稿",
                        true,
                        |this, cx| {
                            this.discard_confirm = false;
                            cx.notify();
                        },
                        cx,
                    )),
            );
        }
        if self.busy {
            panel = panel.child(
                div()
                    .px_3()
                    .py_1()
                    .flex_shrink_0()
                    .text_color(theme.muted)
                    .child("正在处理结构…"),
            );
        }
        panel = panel.child(match self.section {
            TableSection::Indexes => self.index_grid(cx),
            TableSection::Checks => self.check_grid(cx),
            TableSection::Options => self.option_page(cx),
            TableSection::Comment => self.comment_page(),
            TableSection::SqlPreview => self.sql_preview_page(cx),
            TableSection::ForeignKeys if self.is_creating() => self.foreign_key_grid(cx),
            TableSection::ForeignKeys => self.foreign_key_page(cx),
            TableSection::Triggers => self.trigger_page(cx),
            TableSection::Columns => self.grid(cx),
        });
        if let Some(plan) = &self.plan {
            panel = panel.child(
                div()
                    .flex()
                    .flex_col()
                    .h(px(200.))
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .py_1()
                            .child(if self.profile.environment == "prod" {
                                format!(
                                    "【生产】{} / {} · SQL 预览",
                                    self.profile.name, self.database
                                )
                            } else {
                                "SQL 预览".to_owned()
                            })
                            .child(self.button(
                                "schema-apply",
                                if self.profile.environment == "prod" {
                                    "确认在生产执行"
                                } else {
                                    "确认执行"
                                },
                                editable,
                                |this, cx| this.apply(cx),
                                cx,
                            ))
                            .child(self.button(
                                "schema-cancel-preview",
                                "取消",
                                !self.busy,
                                |this, cx| {
                                    this.plan = None;
                                    cx.notify();
                                },
                                cx,
                            )),
                    )
                    .child(
                        div()
                            .id("schema-sql-preview")
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .px_3()
                            .text_size(crate::ui_typography::size(11.))
                            .child(plan.statements.join(";\n")),
                    ),
            );
        }
        panel.child(self.index_picker_panel(cx)).into_any_element()
    }

    /// 药丸式居中标签条；选中项为绿色实心。
    fn section_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let accent = theme.accent;
        div()
            .flex()
            .items_center()
            .gap_1()
            .children(TableSection::ALL.into_iter().map(|section| {
                let current = section == self.section;
                div()
                    .id(SharedString::from(format!("designer-section-{section:?}")))
                    .flex_shrink_0()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .whitespace_nowrap()
                    .text_color(if current { gpui::white() } else { theme.muted })
                    .bg(if current {
                        accent
                    } else {
                        gpui::transparent_black()
                    })
                    .when(!current, |s| {
                        s.hover(move |s| s.bg(theme.border.opacity(0.25)))
                    })
                    .child(section.label())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.busy && this.section != section {
                            this.set_section(section, cx);
                            cx.emit(DesignEvent::SelectSection(section));
                        }
                    }))
            }))
            .into_any_element()
    }
}
