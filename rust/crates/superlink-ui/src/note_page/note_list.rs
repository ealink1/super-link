use super::*;

impl NotePage {
    pub(super) fn note_list(&self, group_height: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let visible = self.visible_notes();
        let title = if self.view == NoteView::Trash {
            "回收站".to_string()
        } else {
            self.group_filter
                .as_deref()
                .map(|id| self.group_name(id))
                .unwrap_or_else(|| "全部笔记".into())
        };
        let checked_count = visible
            .iter()
            .filter(|note| self.checked.contains(&note.id))
            .count();
        let all_checked = !visible.is_empty() && checked_count == visible.len();
        let some_checked = checked_count > 0;
        let mut list = div()
            .id("note-list")
            .flex()
            .flex_col()
            .gap_1()
            .px_3()
            .py_3()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .track_scroll(&self.notes_scroll.handle);
        for note in &visible {
            list = list.child(self.note_row(note, cx));
        }
        if visible.is_empty() {
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .py_8()
                    .child(
                        div()
                            .size(px(48.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_lg()
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border.opacity(0.7))
                            .child(icons::icon("shell/file-code.svg", 20., theme.muted)),
                    )
                    .child(
                        div()
                            .text_size(crate::ui_typography::size(12.))
                            .text_color(theme.muted)
                            .child(if !self.query.is_empty() {
                                "没有匹配的笔记"
                            } else if self.view == NoteView::Trash {
                                "回收站是空的"
                            } else {
                                "还没有笔记"
                            }),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .px_4()
                    .pt_4()
                    .pb_3()
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .size(px(30.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_lg()
                                    .bg(theme.accent_soft)
                                    .child(icons::icon(
                                        "shell/notebook-pen.svg",
                                        16.,
                                        theme.accent,
                                    )),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .text_size(crate::ui_typography::size(15.))
                                    .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                                    .text_color(theme.text)
                                    .child("笔记"),
                            )
                            .child(
                                div()
                                    .id("note-new")
                                    .h(px(32.))
                                    .px_3()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap_1()
                                    .rounded_lg()
                                    .bg(theme.accent)
                                    .text_color(theme.surface)
                                    .text_size(crate::ui_typography::size(12.))
                                    .font_weight(crate::ui_typography::weight(FontWeight::MEDIUM))
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.9))
                                    .child(icons::icon("shell/plus.svg", 13., theme.surface))
                                    .child("新建笔记")
                                    .on_click(
                                        cx.listener(|this, _, window, cx| {
                                            this.new_note(window, cx)
                                        }),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .h(px(36.))
                            .px_3()
                            .flex()
                            .items_center()
                            .gap_2()
                            .rounded_lg()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.surface)
                            .child(icons::icon("shell/search.svg", 14., theme.muted))
                            .child(div().flex_1().min_w(px(0.)).child(self.search.clone())),
                    ),
            )
            .child(self.note_group_filters(group_height, cx))
            .child(self.group_resize_handle(group_height, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl(px(20.))
                    .pr(px(20.))
                    .pt_3()
                    .pb_2()
                    .flex_shrink_0()
                    .child(
                        div()
                            .id("note-check-all")
                            .size(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .rounded_sm()
                            .border_1()
                            .border_color(if all_checked || some_checked {
                                theme.accent
                            } else {
                                theme.border
                            })
                            .bg(if all_checked {
                                theme.accent
                            } else if some_checked {
                                theme.accent_soft
                            } else {
                                theme.surface
                            })
                            .cursor_pointer()
                            .hover(move |s| s.border_color(theme.accent))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_all_visible_checked(!all_checked, cx)
                            }))
                            .children(
                                all_checked
                                    .then(|| icons::icon("shell/check.svg", 11., theme.surface)),
                            )
                            .children((!all_checked && some_checked).then(|| {
                                div().w(px(8.)).h(px(2.)).rounded_full().bg(theme.accent)
                            })),
                    )
                    .child(
                        div()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(crate::ui_typography::size(12.))
                            .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                            .text_color(theme.text)
                            .child(title),
                    )
                    .child(
                        div()
                            .h(px(20.))
                            .px_2()
                            .flex()
                            .items_center()
                            .rounded_full()
                            .bg(theme.button)
                            .text_size(crate::ui_typography::size(10.5))
                            .font_weight(crate::ui_typography::weight(FontWeight::MEDIUM))
                            .text_color(theme.muted)
                            .child(format!("{}", visible.len())),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_size(crate::ui_typography::size(10.5))
                            .text_color(theme.muted)
                            .child(icons::icon("shell/clock.svg", 11., theme.muted))
                            .child("最近更新"),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .child(list)
                    .child(self.notes_scroll.render("note-list-scrollbar", theme)),
            )
            .child(self.note_sidebar_actions(cx))
            .into_any_element()
    }

    fn note_row(&self, note: &Note, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let active = self.selected.as_ref().map(|id| id.as_str()) == Some(note.id.as_str());
        let id = note.id.clone();
        let title = if note.title.trim().is_empty() {
            "未命名笔记".into()
        } else {
            note.title.clone()
        };
        let date = stamp(note);
        let checked = self.checked.contains(&note.id);
        div()
            .id(SharedString::from(format!("note-{}", note.id)))
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_2()
            .flex_shrink_0()
            .rounded_lg()
            .border_1()
            .border_color(if active {
                theme.accent.opacity(0.28)
            } else {
                gpui::transparent_black()
            })
            .bg(if active {
                theme.accent_soft
            } else {
                gpui::transparent_black()
            })
            .cursor_pointer()
            .hover(move |s| {
                s.bg(if active {
                    theme.accent_soft
                } else {
                    theme.hover
                })
            })
            .child(self.note_checkbox(&note.id, checked, cx))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_size(crate::ui_typography::size(13.))
                                    .font_weight(crate::ui_typography::weight(if active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    }))
                                    .text_color(theme.text)
                                    .child(title),
                            )
                            .children((!date.is_empty()).then(|| {
                                div()
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .text_size(crate::ui_typography::size(10.5))
                                    .text_color(theme.muted)
                                    .child(date)
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(icons::icon(
                                "shell/folder.svg",
                                11.,
                                if active { theme.accent } else { theme.muted },
                            ))
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_size(crate::ui_typography::size(11.))
                                    .text_color(if active { theme.accent } else { theme.muted })
                                    .child(self.group_name(&note.group_id)),
                            ),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.select(&id, cx)))
            .into_any_element()
    }

    fn note_checkbox(&self, id: &str, checked: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let id = id.to_string();
        div()
            .id(SharedString::from(format!("note-check-{id}")))
            .size(px(18.))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .rounded_sm()
            .border_1()
            .border_color(if checked { theme.accent } else { theme.border })
            .bg(if checked { theme.accent } else { theme.surface })
            .cursor_pointer()
            .hover(move |s| s.border_color(theme.accent))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_note_checked(&id, cx);
            }))
            .children(checked.then(|| icons::icon("shell/check.svg", 11., theme.surface)))
            .into_any_element()
    }
}
