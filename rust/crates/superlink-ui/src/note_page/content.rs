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
                .bg(theme.canvas)
                .child(
                    div()
                        .size(px(64.))
                        .rounded_lg()
                        .bg(theme.surface)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon("shell/notebook-pen.svg", 28., theme.accent)),
                )
                .child(
                    div()
                        .text_size(crate::ui_typography::size(18.))
                        .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                        .text_color(theme.text)
                        .child("留一个空间，记录你的想法"),
                )
                .child(
                    div()
                        .text_size(crate::ui_typography::size(13.))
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
            .py_5()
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
            .py_5()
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
            .rounded_lg()
            .border_1()
            .border_color(theme.border.opacity(0.65))
            .bg(theme.surface)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .px_6()
                    .pt_6()
                    .pb_4()
                    .flex_shrink_0()
                    .child(
                        div()
                            .text_size(crate::ui_typography::size(25.))
                            .line_height(gpui::relative(1.3))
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
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .bg(theme.button)
                                    .text_size(crate::ui_typography::size(12.))
                                    .text_color(theme.muted)
                                    .child(icons::icon("shell/folder.svg", 13., theme.muted))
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
                                            .text_size(crate::ui_typography::size(12.))
                                            .text_color(theme.muted)
                                            .child("标签"),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.))
                                            .text_size(crate::ui_typography::size(12.))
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
                    .rounded_md()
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
                    .gap_3()
                    .px_6()
                    .py_3()
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(theme.border.opacity(0.6))
                    .text_size(crate::ui_typography::size(11.))
                    .text_color(theme.muted)
                    .child(format!("{words} 字"))
                    .child(format!("更新于 {}", stamp(note)))
                    .child(div().flex_1())
                    .child(if self.dirty {
                        "修改后自动保存"
                    } else {
                        "Markdown"
                    }),
            );
        div()
            .flex()
            .justify_center()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .p_4()
            .bg(theme.canvas)
            .child(paper)
            .into_any_element()
    }
}
