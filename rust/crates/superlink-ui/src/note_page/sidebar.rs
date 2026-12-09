use super::*;
impl NotePage {
    pub(super) fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let total = self.notebook.notes.iter().filter(|n| !n.deleted).count();
        let visible = self.visible_notes();
        let mut list = div()
            .id("note-list")
            .flex()
            .flex_col()
            .gap_1()
            .px_1()
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll();

        // 「全部笔记」不参与分组过滤，用来回到不筛选的视图。
        let all_active = self.group_filter.is_none();
        list = list.child(
            div()
                .id("note-group-all")
                .flex()
                .items_center()
                .gap_2()
                .h(px(32.0))
                .px_2()
                .rounded_md()
                .cursor_pointer()
                .bg(if all_active {
                    theme.accent_soft
                } else {
                    theme.sidebar
                })
                .hover(move |style| style.bg(theme.accent_soft))
                .on_click(cx.listener(|this, _event, _window, cx| {
                    this.select_group(None, cx);
                }))
                .child(icons::icon("shell/layout-grid.svg", 14.0, theme.muted))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .text_size(px(crate::theme::TEXT_SIZE))
                        .text_color(if all_active { theme.accent } else { theme.text })
                        .child("全部笔记"),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.0))
                        .text_color(theme.muted)
                        .child(format!("{}", self.counted(None))),
                ),
        );

        for (group_id, name) in self.group_list() {
            let key = if group_id.is_empty() {
                "default".to_string()
            } else {
                group_id.clone()
            };
            let collapsed = self.collapsed.contains(&key);
            let active = self.group_filter.as_deref() == Some(group_id.as_str());
            let filter_id = group_id.clone();
            let toggle_key = key.clone();
            list = list.child(
                div()
                    .id(SharedString::from(format!("note-group-{key}")))
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(32.0))
                    .pl_1()
                    .pr_2()
                    .rounded_md()
                    .cursor_pointer()
                    .bg(if active {
                        theme.accent_soft
                    } else {
                        theme.sidebar
                    })
                    .hover(move |style| style.bg(theme.accent_soft))
                    // 整行点击 = 筛选该分组；箭头单独负责折叠，互不干扰。
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.select_group(Some(filter_id.clone()), cx);
                    }))
                    .child(
                        div()
                            .id(SharedString::from(format!("note-group-toggle-{key}")))
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(18.0))
                            .h(px(20.0))
                            .rounded_sm()
                            .cursor_pointer()
                            .hover(move |style| style.bg(theme.hover))
                            .on_click(cx.listener(move |this, _event, _window, cx| {
                                cx.stop_propagation();
                                if !this.collapsed.remove(&toggle_key) {
                                    this.collapsed.insert(toggle_key.clone());
                                }
                                cx.notify();
                            }))
                            .child(icons::icon(
                                if collapsed {
                                    "shell/chevron-right.svg"
                                } else {
                                    "shell/chevron-down.svg"
                                },
                                12.0,
                                theme.muted,
                            )),
                    )
                    .child(icons::icon("shell/folder.svg", 14.0, theme.text))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate()
                            .text_size(px(crate::theme::TEXT_SIZE))
                            .text_color(if active { theme.accent } else { theme.text })
                            .child(SharedString::from(name)),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(11.0))
                            .text_color(theme.muted)
                            .child(format!("{}", self.counted(Some(&group_id)))),
                    ),
            );
            if collapsed {
                continue;
            }
            for note in visible.iter().filter(|note| note.group_id == group_id) {
                list = list.child(self.note_row(note, cx));
            }
        }

        if visible.is_empty() {
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .py_6()
                    .text_size(px(12.0))
                    .text_color(theme.muted)
                    .child(if self.query.is_empty() {
                        if self.view == NoteView::Trash {
                            "回收站是空的"
                        } else {
                            "还没有笔记"
                        }
                    } else {
                        "没有匹配的笔记"
                    }),
            );
        }

        div()
            .flex()
            .flex_col()
            .w(gpui::relative(0.28))
            .min_w(px(232.0))
            .max_w(px(280.0))
            .flex_shrink_0()
            .h_full()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.border)
            .child(
                div()
                    .px_3()
                    .pt_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .h(px(34.0))
                            .px_2()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.surface)
                            .child(icons::icon("shell/search.svg", 14.0, theme.muted))
                            .child(div().flex_1().min_w(px(0.0)).child(self.search.clone())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .mt_3()
                            .child(
                                div()
                                    .id("note-new")
                                    .flex()
                                    .flex_1()
                                    .items_center()
                                    .justify_center()
                                    .h(px(36.0))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .bg(theme.accent)
                                    .text_size(px(crate::theme::TEXT_SIZE))
                                    .text_color(theme.surface)
                                    .hover(move |style| style.opacity(0.9))
                                    .on_click(cx.listener(|this, _event, window, cx| {
                                        this.new_note(window, cx)
                                    }))
                                    .child("新建笔记"),
                            )
                            .child(
                                div()
                                    .id("note-folder")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(36.0))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(theme.surface)
                                    .hover(move |style| style.bg(theme.accent_soft))
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.groups_open = !this.groups_open;
                                        cx.notify();
                                    }))
                                    .child(icons::icon("shell/folder.svg", 15.0, theme.muted)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .h(px(36.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.muted)
                                    .child("笔记分组"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(theme.muted)
                                    .child(format!("{total} 篇")),
                            ),
                    ),
            )
            .child(list)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(44.0))
                    .px_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .id("note-trash")
                            .flex()
                            .items_center()
                            .gap_1()
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .text_color(if self.view == NoteView::Trash {
                                theme.accent
                            } else {
                                theme.muted
                            })
                            .on_click(
                                cx.listener(|this, _event, _window, cx| this.toggle_trash(cx)),
                            )
                            .child(icons::icon("shell/trash-2.svg", 14.0, theme.muted))
                            .child("回收站"),
                    )
                    .child(
                        div()
                            .id("note-import")
                            .flex()
                            .items_center()
                            .gap_1()
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .text_color(theme.muted)
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.import_markdown(cx);
                            }))
                            .child(icons::icon("shell/upload.svg", 14.0, theme.muted))
                            .child("导入"),
                    ),
            )
    }

    pub(super) fn group_list(&self) -> Vec<(String, String)> {
        let mut groups = vec![(String::new(), "默认分组".to_string())];
        for group in &self.notebook.groups {
            groups.push((group.id.clone(), group.name.clone()));
        }
        groups
    }

    pub(super) fn note_row(&self, note: &Note, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme;
        let active = self.selected.as_ref().map(|id| id.as_str()) == Some(note.id.as_str());
        let id = note.id.clone();
        let title = if note.title.trim().is_empty() {
            "未命名笔记".to_string()
        } else {
            note.title.clone()
        };
        let preview = {
            let snippet = snippet(&note.body, 60);
            if snippet.is_empty() {
                "空白笔记".to_string()
            } else {
                snippet
            }
        };
        div()
            .id(SharedString::from(format!("note-{}", note.id)))
            .flex()
            .flex_col()
            .gap_1()
            .px_2()
            .py_2()
            .rounded_md()
            .cursor_pointer()
            .bg(if active {
                theme.accent_soft
            } else {
                theme.sidebar
            })
            .hover(move |style| style.bg(theme.accent_soft))
            .on_click(cx.listener(move |this, _event, _window, cx| this.select(&id, cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate()
                            .text_size(px(crate::theme::TEXT_SIZE))
                            .text_color(if note.deleted {
                                theme.muted
                            } else {
                                theme.text
                            })
                            .child(SharedString::from(title)),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(10.0))
                            .text_color(theme.muted)
                            .child(SharedString::from(stamp(note))),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .truncate()
                    .text_size(px(12.0))
                    .text_color(theme.muted)
                    .child(SharedString::from(preview)),
            )
    }
}
