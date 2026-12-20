use super::*;

pub(super) const GROUP_ROW_HEIGHT: f32 = 32.;
pub(super) const GROUP_ROW_GAP: f32 = 4.;

impl NotePage {
    pub(super) fn note_group_filters(&self, height: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let (total, counts) = self.query.counts(
            self.notebook.notes.iter().filter(|n| self.smart_match(n)),
            self.view == NoteView::Trash,
        );
        let mut groups = div()
            .id("note-group-navigation")
            .flex()
            .flex_col()
            .gap(px(GROUP_ROW_GAP))
            .h(px(height))
            .pr(px(10.))
            .overflow_y_scroll()
            .track_scroll(&self.groups_scroll.handle)
            .child(self.note_group_link(None, "全部笔记".into(), total, cx));
        let mut descendants = std::collections::HashMap::<&str, usize>::new();
        for g in &self.notebook.groups {
            if let Some(&n) = counts.get(g.id.as_str()) {
                for (i, _) in g.name.match_indices('/') {
                    *descendants.entry(&g.name[..i]).or_default() += n;
                }
            }
        }
        for (id, name) in self.group_list() {
            let count = counts.get(id.as_str()).copied().unwrap_or(0)
                + descendants.get(name.as_str()).copied().unwrap_or(0);
            groups = groups.child(self.note_group_link(Some(id), name, count, cx));
        }
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_2()
            .px_4()
            .py_3()
            .border_t_1()
            .border_color(theme.border.opacity(0.6))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_size(crate::ui_typography::size(11.))
                            .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                            .text_color(theme.muted)
                            .child("分组"),
                    )
                    .child(
                        div()
                            .id("note-folder")
                            .h(px(24.))
                            .px_2()
                            .flex()
                            .items_center()
                            .gap_1()
                            .rounded_md()
                            .cursor_pointer()
                            .text_size(crate::ui_typography::size(11.))
                            .text_color(theme.muted)
                            .hover(move |s| s.bg(theme.hover).text_color(theme.text))
                            .child(icons::icon("shell/folder-open.svg", 12., theme.muted))
                            .child("管理分组")
                            .on_click(cx.listener(|this, _, _, cx| this.open_group_manager(cx))),
                    ),
            )
            .child(
                div()
                    .relative()
                    .child(groups)
                    .child(self.groups_scroll.render("note-groups-scrollbar", theme)),
            )
            .into_any_element()
    }

    pub(super) fn note_sidebar_actions(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let in_trash = self.view == NoteView::Trash;
        div()
            .flex()
            .gap_2()
            .px_4()
            .py_3()
            .flex_shrink_0()
            .border_t_1()
            .border_color(theme.border.opacity(0.6))
            .child(self.sidebar_action(
                "note-trash",
                if in_trash {
                    "shell/undo-2.svg"
                } else {
                    "shell/trash-2.svg"
                },
                if in_trash {
                    "返回笔记"
                } else {
                    "回收站"
                },
                in_trash,
                cx,
                |this, cx| this.toggle_trash(cx),
            ))
            .child(self.sidebar_action(
                "note-import",
                "superlink/import.svg",
                "导入",
                false,
                cx,
                |this, cx| this.import_markdown(cx),
            ))
            .into_any_element()
    }

    fn sidebar_action(
        &self,
        id: &'static str,
        icon: &'static str,
        label: &'static str,
        active: bool,
        cx: &mut Context<Self>,
        handler: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let theme = self.theme;
        let foreground = if active { theme.accent } else { theme.text };
        div()
            .id(id)
            .flex_1()
            .h(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .gap_1()
            .rounded_lg()
            .border_1()
            .border_color(if active {
                theme.accent.opacity(0.25)
            } else {
                theme.border.opacity(0.65)
            })
            .bg(if active {
                theme.accent_soft
            } else {
                theme.surface
            })
            .cursor_pointer()
            .text_size(crate::ui_typography::size(12.))
            .text_color(foreground)
            .hover(move |s| s.bg(theme.accent_soft))
            .on_click(cx.listener(move |this, _, _, cx| handler(this, cx)))
            .child(icons::icon(
                icon,
                13.,
                if active { theme.accent } else { theme.muted },
            ))
            .child(label)
            .into_any_element()
    }

    fn note_group_link(
        &self,
        group: Option<String>,
        name: String,
        count: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let active = self.group_filter == group;

        let target = group.clone();
        let depth = name.matches('/').count().min(6);
        let name = name
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(&name)
            .to_owned();
        let icon = if group.is_none() {
            "shell/layout-grid.svg"
        } else {
            "shell/folder.svg"
        };
        div()
            .id(SharedString::from(format!(
                "note-filter-{}",
                group.as_deref().unwrap_or("all")
            )))
            .flex()
            .items_center()
            .gap_2()
            .h(px(GROUP_ROW_HEIGHT))
            .flex_shrink_0()
            .px_2()
            .rounded_lg()
            .border_1()
            .border_color(if active {
                theme.accent.opacity(0.20)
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
            .child(icons::icon(
                icon,
                14.,
                if active { theme.accent } else { theme.muted },
            ))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(crate::ui_typography::size(12.))
                    .font_weight(crate::ui_typography::weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    }))
                    .text_color(if active { theme.accent } else { theme.text })
                    .child(name),
            )
            .child(
                div()
                    .h(px(20.))
                    .min_w(px(22.))
                    .px_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(if active {
                        theme.accent.opacity(0.14)
                    } else {
                        theme.button
                    })
                    .text_size(crate::ui_typography::size(10.5))
                    .font_weight(crate::ui_typography::weight(FontWeight::MEDIUM))
                    .text_color(if active { theme.accent } else { theme.muted })
                    .child(count.to_string()),
            )
            .ml(px(depth as f32 * 10.))
            .when_some(target, |el, target| {
                el.drag_over::<super::note_list::Moving>(move |s, _, _, _| s.bg(theme.accent_soft))
                    .on_drop(cx.listener(move |p, m: &super::note_list::Moving, _, cx| {
                        if !p.notebook.notes.iter().any(|n| n.id == m.0) {
                            return;
                        }
                        let ids = if p.checked.contains(&m.0) {
                            p.checked_visible_ids()
                        } else {
                            vec![m.0.clone()]
                        };
                        if ids.is_empty() {
                            return;
                        }
                        p.move_confirm = Some(PendingMove {
                            ids,
                            group_id: target.clone(),
                            group_name: p.group_name(&target),
                        });
                        cx.notify()
                    }))
            })
            .on_click(cx.listener(move |this, _, _, cx| this.select_group(group.clone(), cx)))
            .into_any_element()
    }
}

pub(super) fn is_child(parent: &str, path: &str) -> bool {
    path.strip_prefix(parent)
        .is_some_and(|suffix| suffix.starts_with('/'))
}
