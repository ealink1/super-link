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
                        .child(if !self.loaded && self.error.is_some() {
                            "无法读取本地笔记"
                        } else if !self.loaded {
                            "正在读取本地笔记…"
                        } else if !self.query.is_empty() {
                            "没有匹配的笔记"
                        } else if self.view == NoteView::Trash {
                            "回收站是空的"
                        } else {
                            "留一个空间，记录你的想法"
                        }),
                )
                .child(
                    div()
                        .text_size(crate::ui_typography::size(12.5))
                        .text_color(theme.muted)
                        .child(if !self.loaded {
                            ""
                        } else if !self.query.is_empty() {
                            "换个关键词，或在搜索框按 Esc 清除筛选。"
                        } else if self.view == NoteView::Trash {
                            "删除的笔记会显示在这里。"
                        } else {
                            "选择左侧笔记，或新建一篇开始记录。"
                        }),
                )
                .into_any_element();
        };
        if note.deferred.is_some() {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.muted)
                .child(if self.error.is_some() {
                    "正文尚未载入"
                } else {
                    "正在解密正文…"
                })
                .children(
                    self.error
                        .is_some()
                        .then(|| self.action("retry-read", "重试", |p, cx| p.fetch(cx), cx)),
                )
                .into_any_element();
        }
        let page = cx.entity().downgrade();
        let preview = |cx: &mut Context<Self>| {
            let (i, count) = self.preview_position();
            if count > 1 {
                return self.virtual_preview(note, i, count, cx);
            }
            div()
                .id("note-preview")
                .track_scroll(&self.desk.scroll)
                .on_scroll_wheel(cx.listener(|p, _, _, cx| {
                    p.sync_scroll(true, cx);
                    p.schedule_view(cx)
                }))
                .flex_1()
                .min_w(px(0.))
                .min_h(px(0.))
                .overflow_y_scroll()
                .px_6()
                .py_3()
                .text_size(crate::ui_typography::size(14.))
                .line_height(gpui::relative(1.65))
                .text_color(theme.text)
                .children(self.preview.elements(
                    &note.body,
                    i,
                    theme,
                    page.clone(),
                    &self.body_editor,
                    &note.id,
                ))
                .into_any_element()
        };
        let words = self.preview.words(&note.body);
        let editor = div()
            .on_scroll_wheel(cx.listener(|p, _, _, cx| p.sync_scroll(false, cx)))
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .px_6()
            .py_3()
            .text_size(crate::ui_typography::size(14.))
            .line_height(gpui::relative(1.65))
            .child(self.body_editor.clone());
        let body = match self.editor_mode {
            EditorMode::Preview => preview(cx),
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
                .child(preview(cx))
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
                    .pt_4()
                    .pb_3()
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
            .children((!self.desk.focus).then(|| self.toolbar(cx)))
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
                    .children(
                        (note.body.len() > 256 << 10 && self.editor_mode != EditorMode::Preview)
                            .then_some("大文档 · 等宽源码排版"),
                    )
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
