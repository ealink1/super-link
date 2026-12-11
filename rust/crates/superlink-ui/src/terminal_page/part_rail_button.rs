use super::*;

mod controls;
mod sidebar;
use gpui::{Div, Stateful};

impl TerminalPage {
    pub(super) fn hosts_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .h_full()
            .text_color(theme.text)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .child(self.group_sidebar(cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h(px(0.))
                            .min_w(px(0.))
                            .child(self.hosts_toolbar(cx))
                            .child(self.host_cards(cx)),
                    ),
            )
    }

    pub(super) fn hosts_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let count = self
            .host_list
            .iter()
            .filter(|host| self.host_matches(host))
            .count();
        div()
            .flex()
            .flex_shrink_0()
            .flex_wrap()
            .items_center()
            .gap_3()
            .px_5()
            .py_3()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w(px(100.))
                    .max_w(px(200.))
                    .child(
                        div()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(crate::ui_typography::size(13.))
                            .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                            .child(if self.group.is_empty() {
                                "全部主机".to_owned()
                            } else {
                                self.group.clone()
                            }),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .px(px(6.))
                            .py(px(2.))
                            .rounded_md()
                            .bg(theme.button)
                            .text_size(crate::ui_typography::size(11.))
                            .text_color(theme.muted)
                            .child(count.to_string()),
                    ),
            )
            .when(!self.tag.is_empty(), |row| {
                row.child(
                    div()
                        .id("clear-host-tag")
                        .flex()
                        .items_center()
                        .gap_1()
                        .max_w(px(120.))
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(theme.accent_soft)
                        .text_color(theme.accent)
                        .text_size(crate::ui_typography::size(11.))
                        .cursor_pointer()
                        .child(div().min_w(px(0.)).truncate().child(self.tag.clone()))
                        .child(icons::icon("shell/x.svg", 11., theme.accent))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.tag.clear();
                            cx.notify();
                        })),
                )
            })
            .children(self.notice.as_ref().map(|notice| {
                div()
                    .max_w(px(180.))
                    .min_w(px(0.))
                    .truncate()
                    .text_size(crate::ui_typography::size(12.))
                    .text_color(theme.muted)
                    .child(notice.clone())
            }))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w(px(260.))
                    .min_w(px(160.))
                    .h(px(34.))
                    .px_3()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .child(icons::icon("shell/search.svg", 14., theme.muted))
                    .child(div().flex_1().min_w(px(0.)).child(self.search.clone())),
            )
            .child(
                self.host_page_control("reload-hosts", false)
                    .w(px(34.))
                    .child(icons::icon("shell/refresh-cw.svg", 14., theme.muted))
                    .on_click(cx.listener(|this, _, _, cx| this.reload_hosts(cx))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .p_1()
                    .rounded_lg()
                    .bg(theme.button)
                    .children(
                        [
                            (false, "hosts-grid", "shell/layout-grid.svg", "卡片"),
                            (true, "hosts-list", "shell/list.svg", "列表"),
                        ]
                        .into_iter()
                        .map(|(list, id, icon, label)| {
                            let selected = self.list_mode == list;
                            self.host_page_control(id, selected)
                                .h(px(28.))
                                .px_2()
                                .gap_1()
                                .border_color(if selected {
                                    theme.accent.opacity(0.3)
                                } else {
                                    gpui::transparent_black()
                                })
                                .bg(if selected {
                                    theme.accent_soft
                                } else {
                                    theme.button
                                })
                                .child(icons::icon(
                                    icon,
                                    14.,
                                    if selected { theme.accent } else { theme.muted },
                                ))
                                .child(label)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.list_mode = list;
                                    this.settings.set("shell.listMode", serde_json::json!(list));
                                    cx.notify();
                                }))
                        }),
                    ),
            )
            .child(
                self.host_page_control("privacy", self.privacy)
                    .px_3()
                    .gap_2()
                    .child(icons::icon(
                        if self.privacy {
                            "shell/eye-off.svg"
                        } else {
                            "shell/eye.svg"
                        },
                        14.,
                        theme.muted,
                    ))
                    .child(if self.privacy {
                        "隐私已开启"
                    } else {
                        "隐私模式"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.privacy = !this.privacy;
                        this.settings
                            .set("shell.privacy", serde_json::json!(this.privacy));
                        cx.notify();
                    })),
            )
            .child(
                controls::new_host_control(theme)
                    .on_click(cx.listener(|this, _, _, cx| this.open_host_form(cx))),
            )
    }

    pub(super) fn host_page_control(&self, id: &'static str, selected: bool) -> Stateful<Div> {
        controls::host_page_control(self.theme, id, selected)
    }

    pub(super) fn group_counts(&self) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        counts.insert("默认分组".into(), 0);
        for host in &self.host_list {
            *counts.entry(group_label(&host.group)).or_insert(0) += 1;
        }
        counts.into_iter().collect()
    }
}
