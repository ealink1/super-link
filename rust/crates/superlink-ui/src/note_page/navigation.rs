use super::*;

pub(super) const GROUP_ROW_HEIGHT: f32 = 30.;
pub(super) const GROUP_ROW_GAP: f32 = 4.;

impl NotePage {
    pub(super) fn note_group_filters(&self, height: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let mut groups = div()
            .id("note-group-navigation")
            .flex()
            .flex_col()
            .gap(px(GROUP_ROW_GAP))
            .h(px(height))
            .pr(px(10.))
            .overflow_y_scroll()
            .track_scroll(&self.groups_scroll.handle)
            .child(self.note_group_link(None, "全部笔记".into(), cx));
        for (id, name) in self.group_list() {
            groups = groups.child(self.note_group_link(Some(id), name, cx));
        }
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_1()
            .px_3()
            .pt_2()
            .pb_2()
            .border_t_1()
            .border_color(theme.border.opacity(0.6))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl_2()
                    .pb_1()
                    .child(
                        div()
                            .flex_1()
                            .text_size(crate::ui_typography::size(11.))
                            .text_color(theme.muted)
                            .child("分组"),
                    )
                    .child(self.action("note-folder", "管理分组", Self::open_group_manager, cx)),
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
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .px_3()
            .py_2()
            .flex_shrink_0()
            .border_t_1()
            .border_color(self.theme.border.opacity(0.6))
            .child(self.action(
                "note-trash",
                if self.view == NoteView::Trash {
                    "返回笔记"
                } else {
                    "回收站"
                },
                |this, cx| this.toggle_trash(cx),
                cx,
            ))
            .child(self.action(
                "note-import",
                "导入",
                |this, cx| this.import_markdown(cx),
                cx,
            ))
            .into_any_element()
    }

    fn note_group_link(
        &self,
        group: Option<String>,
        name: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let active = self.group_filter == group;
        let count = self.counted(group.as_deref());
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
            .rounded_md()
            .bg(if active {
                theme.accent_soft
            } else {
                gpui::transparent_black()
            })
            .cursor_pointer()
            .hover(move |s| s.bg(theme.accent_soft))
            .child(icons::icon(
                icon,
                15.,
                if active { theme.accent } else { theme.muted },
            ))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(crate::ui_typography::size(12.))
                    .text_color(if active { theme.accent } else { theme.text })
                    .child(name),
            )
            .child(
                div()
                    .text_size(crate::ui_typography::size(11.))
                    .text_color(theme.muted)
                    .child(count.to_string()),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.select_group(group.clone(), cx)))
            .into_any_element()
    }
}
