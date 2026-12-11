use super::*;

impl TerminalPage {
    pub(super) fn group_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        div()
            .flex()
            .flex_col()
            .w(px(196.))
            .flex_shrink_0()
            .min_h(px(0.))
            .px_3()
            .py_4()
            .gap_3()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .child(
                div()
                    .px_2()
                    .text_size(crate::ui_typography::size(11.))
                    .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                    .text_color(theme.muted)
                    .child("主机分组"),
            )
            .child(
                div()
                    .id("host-group-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .gap_1()
                    .child(self.host_group_row(
                        "group-all".into(),
                        "全部主机".into(),
                        String::new(),
                        self.host_list.len(),
                        "shell/layout-grid.svg",
                        cx,
                    ))
                    .children(self.group_counts().into_iter().map(|(name, count)| {
                        self.host_group_row(
                            SharedString::from(format!("group-{name}")),
                            name.clone(),
                            name,
                            count,
                            "shell/folder.svg",
                            cx,
                        )
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .flex_col()
                    .gap_3()
                    .pt_4()
                    .max_h(relative(0.35))
                    .min_h(px(0.))
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .px_2()
                            .text_size(crate::ui_typography::size(11.))
                            .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                            .text_color(theme.muted)
                            .child("标签筛选"),
                    )
                    .child(
                        div()
                            .id("host-tags-scroll")
                            .flex()
                            .flex_wrap()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .gap_2()
                            .child(self.host_tag_chip(String::new(), cx))
                            .children(
                                self.host_tags()
                                    .into_iter()
                                    .map(|tag| self.host_tag_chip(tag, cx)),
                            ),
                    ),
            )
    }

    fn host_group_row(
        &self,
        id: SharedString,
        label: String,
        value: String,
        count: usize,
        icon: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = self.theme;
        let selected = self.group == value;
        div()
            .id(id)
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .h(px(36.))
            .px_2()
            .rounded_md()
            .cursor_pointer()
            .bg(if selected {
                theme.accent_soft
            } else {
                theme.sidebar
            })
            .text_color(if selected { theme.accent } else { theme.muted })
            .hover(move |s| s.bg(theme.accent_soft))
            .child(icons::icon(
                icon,
                14.,
                if selected { theme.accent } else { theme.muted },
            ))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(crate::ui_typography::size(12.))
                    .font_weight(crate::ui_typography::weight(if selected {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    }))
                    .child(label),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(6.))
                    .py(px(2.))
                    .rounded_md()
                    .bg(if selected {
                        theme.surface
                    } else {
                        theme.button
                    })
                    .text_size(crate::ui_typography::size(10.5))
                    .child(count.to_string()),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.group = value.clone();
                cx.notify();
            }))
    }

    fn host_tag_chip(&self, tag: String, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme;
        let selected = self.tag == tag;
        div()
            .id(SharedString::from(format!("host-tag-{tag}")))
            .px_2()
            .py_1()
            .max_w_full()
            .truncate()
            .rounded_md()
            .border_1()
            .border_color(if selected {
                theme.accent.opacity(0.45)
            } else {
                theme.border
            })
            .bg(if selected {
                theme.accent_soft
            } else {
                theme.surface
            })
            .text_color(if selected { theme.accent } else { theme.muted })
            .text_size(crate::ui_typography::size(11.))
            .cursor_pointer()
            .hover(move |s| s.bg(theme.accent_soft))
            .child(if tag.is_empty() {
                "全部标签".to_owned()
            } else {
                tag.clone()
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.tag = tag.clone();
                cx.notify();
            }))
    }
}
