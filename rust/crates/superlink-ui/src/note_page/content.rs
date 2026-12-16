use super::*;

impl NotePage {
    pub(super) fn content(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let Some(note) = self.current() else {
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .bg(theme.sidebar)
                .child(
                    div()
                        .size(px(72.))
                        .rounded_xl()
                        .border_1()
                        .border_color(theme.accent.opacity(0.14))
                        .bg(theme.accent_soft)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon("shell/notebook-pen.svg", 30., theme.accent)),
                )
                .child(
                    div()
                        .text_size(crate::ui_typography::size(17.))
                        .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                        .text_color(theme.text)
                        .child("留一个空间，记录你的想法"),
                )
                .child(
                    div()
                        .text_size(crate::ui_typography::size(12.5))
                        .text_color(theme.muted)
                        .child("选择左侧笔记，或新建一篇开始记录。"),
                )
                .into_any_element();
        };
        let preview = div()
            .id("note-preview")
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .overflow_y_scroll()
            .px_6()
            .py_6()
            .text_size(crate::ui_typography::size(14.))
            .line_height(gpui::relative(1.65))
            .text_color(theme.text)
            .children(markdown_blocks(&trimmed(&note.body), theme))
            .into_any_element();
        let words = note.body.chars().filter(|c| !c.is_whitespace()).count();
        let editor = div()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .px_6()
            .py_6()
            .text_size(crate::ui_typography::size(14.))
            .line_height(gpui::relative(1.65))
            .child(self.body_editor.clone());
        let body = match self.editor_mode {
            EditorMode::Preview => preview,
            EditorMode::Split => div()
                .flex()
                .flex_1()
                .min_w(px(0.))
                .min_h(px(0.))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(0.))
                        .min_h(px(0.))
                        .border_r_1()
                        .border_color(theme.border)
                        .child(editor),
                )
                .child(preview)
                .into_any_element(),
            _ => editor.into_any_element(),
        };
        let paper = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .w_full()
            .when(self.editor_mode != EditorMode::Split, |s| {
                s.max_w(px(1040.))
            })
            .rounded_xl()
            .border_1()
            .border_color(theme.border.opacity(0.8))
            .bg(theme.surface)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .px_6()
                    .pt_6()
                    .pb_5()
                    .flex_shrink_0()
                    .child(
                        div()
                            .text_size(crate::ui_typography::size(26.))
                            .line_height(gpui::relative(1.35))
                            .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                            .text_color(theme.text)
                            .child(self.title_editor.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .h(px(24.))
                                    .px_2()
                                    .rounded_full()
                                    .bg(theme.accent_soft)
                                    .text_size(crate::ui_typography::size(11.5))
                                    .text_color(theme.accent)
                                    .child(icons::icon("shell/folder.svg", 12., theme.accent))
                                    .child(
                                        div()
                                            .max_w(px(160.))
                                            .truncate()
                                            .child(self.group_name(&note.group_id)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .flex_1()
                                    .min_w(px(160.))
                                    .child(
                                        div()
                                            .text_size(crate::ui_typography::size(11.5))
                                            .text_color(theme.muted)
                                            .child("标签"),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.))
                                            .text_size(crate::ui_typography::size(12.5))
                                            .text_color(theme.text)
                                            .child(self.tags_editor.clone()),
                                    ),
                            ),
                    ),
            )
            .child(self.toolbar(cx))
            .children(note.deleted.then(|| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .mx_6()
                    .mt_3()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.warning_border.opacity(0.45))
                    .bg(theme.warning_bg)
                    .text_color(theme.warning_text)
                    .text_size(crate::ui_typography::size(12.))
                    .child("此笔记在回收站中")
                    .child(self.action(
                        "note-restore",
                        "恢复",
                        |this, cx| this.set_deleted(false, cx),
                        cx,
                    ))
            }))
            .child(body)
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .px_6()
                    .py_3()
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(theme.border.opacity(0.6))
                    .text_size(crate::ui_typography::size(11.))
                    .text_color(theme.muted)
                    .child(format!("{words} 字"))
                    .child(div().text_color(theme.border).child("·"))
                    .child(format!("更新于 {}", stamp(note)))
                    .child(div().flex_1())
                    .child(
                        div()
                            .h(px(20.))
                            .px_2()
                            .flex()
                            .items_center()
                            .rounded_full()
                            .bg(if self.dirty {
                                theme.warning_bg
                            } else {
                                theme.button
                            })
                            .text_color(if self.dirty {
                                theme.warning_text
                            } else {
                                theme.muted
                            })
                            .child(if self.dirty {
                                "修改后自动保存"
                            } else {
                                "Markdown"
                            }),
                    ),
            );
        div()
            .flex()
            .justify_center()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .p_4()
            .bg(theme.sidebar)
            .child(paper)
            .into_any_element()
    }
}
