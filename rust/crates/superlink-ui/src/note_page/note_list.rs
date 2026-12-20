use super::*;

impl NotePage {
    pub(super) fn note_list(&self, group_height: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let visible = self.visible_rows();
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
            .filter(|&&i| self.checked.contains(&self.notebook.notes[i].id))
            .count();
        let all_checked = !visible.is_empty() && checked_count == visible.len();
        let some_checked = checked_count > 0;
        let mut list = div()
            .flex()
            .flex_col()
            .px_2()
            .flex_1()
            .min_h(px(0.))
            .overflow_hidden();
        let count = visible.len();
        let ids = visible;
        if !ids.is_empty() {
            let handle = gpui::UniformListScrollHandle::new();
            handle.0.borrow_mut().base_handle = self.notes_scroll.handle.clone();
            list = list.child(
                gpui::uniform_list(
                    "note-list",
                    ids.len(),
                    cx.processor(move |p, r: std::ops::Range<usize>, _, cx| {
                        r.filter_map(|i| p.notebook.notes.get(ids[i]).map(|n| p.note_row(n, cx)))
                            .collect()
                    }),
                )
                .track_scroll(handle)
                .size_full(),
            );
        }
        if count == 0 {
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
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .pb_2()
                    .text_size(px(12.))
                    .text_color(theme.muted)
                    .child(
                        div()
                            .id("favorites")
                            .cursor_pointer()
                            .text_color(if self.desk.favorites {
                                theme.accent
                            } else {
                                theme.muted
                            })
                            .child(if self.desk.favorites {
                                "★ 已收藏"
                            } else {
                                "☆ 收藏"
                            })
                            .on_click(cx.listener(|p, _, _, cx| {
                                p.desk.favorites = !p.desk.favorites;
                                p.refresh_filter(cx)
                            })),
                    )
                    .child(
                        div()
                            .id("filter-tag")
                            .flex_1()
                            .truncate()
                            .cursor_pointer()
                            .child(
                                self.desk
                                    .tag
                                    .as_ref()
                                    .map_or_else(|| "标签筛选".to_owned(), |s| format!("#{s} ×")),
                            )
                            .on_click(cx.listener(|p, _, _, cx| {
                                if p.desk.tag.take().is_some() {
                                    p.refresh_filter(cx)
                                } else {
                                    p.desk.panel = Some(Panel::Tags);
                                    cx.notify()
                                }
                            })),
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
                            .child(count.to_string()),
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
                            .id("note-sort")
                            .cursor_pointer()
                            .hover(move |s| s.text_color(theme.accent))
                            .on_click(cx.listener(|p, _, _, cx| {
                                p.desk.sort = (p.desk.sort + 1) % 4;
                                p.notes_scroll.handle.set_offset(Default::default());
                                cx.notify();
                            }))
                            .child(
                                ["最近更新", "标题排序", "最近访问", "最早更新"][self.desk.sort],
                            ),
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
        let title = format!(
            "{}{}{}",
            if note.pinned { "↑ " } else { "" },
            if note.starred { "★ " } else { "" },
            title
        );
        let body = note
            .deferred
            .as_ref()
            .map_or(note.body.as_str(), |d| &d.summary);
        let summary = self
            .query
            .snippets
            .get(&note.id)
            .cloned()
            .unwrap_or_else(|| snippet(body, &self.query.needle));
        let date = stamp(note);
        let checked = self.checked.contains(&note.id);
        div()
            .id(SharedString::from(format!("note-{}", note.id)))
            .on_drag(Moving(note.id.clone()), move |_, _, _, cx| {
                cx.new(|_| DragLabel(theme))
            })
            .h(px(72.))
            .overflow_hidden()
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
                                    .child(mark(&title, &self.query.needle, theme)),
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
                            .truncate()
                            .text_size(px(11.5))
                            .text_color(theme.muted)
                            .child(mark(&summary, &self.query.needle, theme)),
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
                            )
                            .children((!note.tags.is_empty()).then(|| {
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(theme.accent)
                                    .child(mark(
                                        &format!("#{}", note.tags),
                                        &self.query.needle,
                                        theme,
                                    ))
                            })),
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

pub(super) struct Moving(pub String);
struct DragLabel(Theme);
impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded_md()
            .p_2()
            .bg(self.0.surface)
            .text_color(self.0.accent)
            .child("移到分组")
    }
}

fn hit(text: &str, needle: &str) -> Option<std::ops::Range<usize>> {
    if needle.is_empty() {
        return None;
    }
    let start = text.to_lowercase().find(needle)?;
    let mut consumed = 0;
    let mut from = None;
    for (i, c) in text.char_indices() {
        let len = c.to_lowercase().map(char::len_utf8).sum::<usize>();
        if consumed <= start && consumed + len > start {
            from = Some(i);
        }
        consumed += len;
        if consumed >= start + needle.len() {
            return Some(from?..i + c.len_utf8());
        }
    }
    None
}
pub(super) fn snippet(text: &str, needle: &str) -> String {
    let start = hit(text, needle).map_or(0, |r| {
        text[..r.start]
            .char_indices()
            .rev()
            .nth(10)
            .map_or(0, |(i, _)| i)
    });
    text[start..]
        .trim_start()
        .chars()
        .take(84)
        .collect::<String>()
        .replace(['\r', '\n', '\t'], " ")
}
fn mark(text: &str, needle: &str, theme: Theme) -> gpui::StyledText {
    gpui::StyledText::new(text.to_owned()).with_highlights(hit(text, needle).map(|r| {
        (
            r,
            gpui::HighlightStyle {
                color: Some(theme.accent),
                background_color: Some(theme.accent_soft),
                font_weight: Some(FontWeight::BOLD),
                ..Default::default()
            },
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matching_snippets_use_valid_source_boundaries() {
        let body = format!("{}İnput🙂简报", "长文".repeat(140));
        let excerpt = snippet(&body, "🙂简");
        let range = hit(&excerpt, "🙂简").unwrap();
        assert_eq!(&excerpt[range], "🙂简");
        assert!(excerpt.len() < 100);
    }
}
