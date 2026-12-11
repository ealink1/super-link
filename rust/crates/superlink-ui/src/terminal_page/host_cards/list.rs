use super::*;
use gpui::{Div, Stateful};

const GROUP_WIDTH: f32 = 136.;
const LATENCY_WIDTH: f32 = 100.;
const ACTIONS_WIDTH: f32 = 100.;

impl TerminalPage {
    pub(super) fn host_list_view(
        &self,
        hosts: Vec<(usize, &ShellHost)>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = self.theme;
        let count = hosts.len();
        div()
            .id("host-cards")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .p_5()
            .child(
                div()
                    .id("host-list-horizontal")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .overflow_x_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w_full()
                            .min_w(px(640.))
                            .h_full()
                            .child(list_header(theme))
                            .child(
                                div()
                                    .relative()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_h(px(0.))
                                    .child(
                                        div()
                                            .id("host-list-rows")
                                            .flex()
                                            .flex_col()
                                            .flex_1()
                                            .min_h(px(0.))
                                            .overflow_y_scroll()
                                            .track_scroll(&self.host_rows_scroll.handle)
                                            .children(hosts.into_iter().enumerate().map(
                                                |(position, (index, host))| {
                                                    self.host_list_row(
                                                        index,
                                                        host,
                                                        position + 1 < count,
                                                        cx,
                                                    )
                                                },
                                            )),
                                    )
                                    .child(
                                        self.host_rows_scroll
                                            .render("shell-host-list-scrollbar", theme),
                                    ),
                            ),
                    ),
            )
    }

    fn host_list_row(
        &self,
        index: usize,
        host: &ShellHost,
        separator: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = self.theme;
        let address = if self.privacy {
            "••••@••••••".into()
        } else {
            format!("{}@{}:{}", host.user, host.host, host.port)
        };
        let notes = host.notes.lines().next().unwrap_or_default().trim();
        div()
            .id(("host-card", index))
            .relative()
            .flex()
            .items_center()
            .flex_shrink_0()
            .w_full()
            .h(px(72.))
            .px_4()
            .gap_4()
            .text_size(crate::ui_typography::size(12.))
            .line_height(px(18.))
            .when(separator, |row| {
                row.border_b_1().border_color(theme.border.opacity(0.55))
            })
            .when(self.host_menu == Some(index), |row| {
                row.bg(theme.accent_soft)
            })
            .hover(move |row| row.bg(theme.accent_soft.opacity(0.45)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_1()
                    .min_w(px(0.))
                    .gap_3()
                    .child(self.host_identity_icon())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.))
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .min_w(px(0.))
                                    .gap_2()
                                    .child(
                                        div()
                                            .min_w(px(0.))
                                            .truncate()
                                            .text_size(crate::ui_typography::size(13.))
                                            .font_weight(crate::ui_typography::weight(
                                                FontWeight::SEMIBOLD,
                                            ))
                                            .text_color(theme.text)
                                            .child(host.name.clone()),
                                    )
                                    .child(div().flex_shrink_0().child(protocol_badge(theme))),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .min_w(px(0.))
                                    .gap_2()
                                    .text_color(theme.muted)
                                    .child(
                                        div()
                                            .min_w(px(0.))
                                            .truncate()
                                            .font_family("monospace")
                                            .text_size(crate::ui_typography::size(11.5))
                                            .child(address),
                                    )
                                    .when(!notes.is_empty(), |line| {
                                        line.child(
                                            div()
                                                .min_w(px(0.))
                                                .max_w(relative(0.4))
                                                .truncate()
                                                .pl_2()
                                                .border_l_1()
                                                .border_color(theme.border)
                                                .child(notes.to_owned()),
                                        )
                                    }),
                            ),
                    ),
            )
            .child(
                column(GROUP_WIDTH)
                    .flex_col()
                    .items_start()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .w_full()
                            .gap_2()
                            .text_color(theme.muted)
                            .child(icons::icon("shell/folder.svg", 13., theme.muted))
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .truncate()
                                    .child(group_label(&host.group)),
                            ),
                    )
                    .when(
                        !super::super::host_actions::tags(&host.tags).is_empty(),
                        |cell| cell.child(self.host_metadata(host)),
                    ),
            )
            .child(
                column(LATENCY_WIDTH)
                    .children(self.latency_badge(host))
                    .when(!self.host_latency.contains_key(&host.id), |cell| {
                        cell.text_color(theme.muted).child("待测速")
                    }),
            )
            .child(
                column(ACTIONS_WIDTH)
                    .justify_end()
                    .gap_2()
                    .child(self.host_menu_button(index, cx))
                    .child(self.host_connect_button(index, cx)),
            )
            .children(
                (self.host_menu == Some(index))
                    .then(|| gpui::deferred(self.host_actions_menu(index, cx)).with_priority(2)),
            )
    }
}

fn column(width: f32) -> Div {
    div()
        .flex()
        .items_center()
        .w(px(width))
        .flex_shrink_0()
        .min_w(px(0.))
}

fn list_header(theme: Theme) -> Div {
    div()
        .flex()
        .items_center()
        .flex_shrink_0()
        .h(px(38.))
        .px_4()
        .gap_4()
        .rounded_t_lg()
        .bg(theme.button)
        .border_b_1()
        .border_color(theme.border)
        .text_size(crate::ui_typography::size(11.))
        .font_weight(crate::ui_typography::weight(FontWeight::MEDIUM))
        .text_color(theme.muted)
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .pl(px(48.))
                .child("主机 / 地址"),
        )
        .child(column(GROUP_WIDTH).child("分组 / 标签"))
        .child(column(LATENCY_WIDTH).child("SSH 延迟"))
        .child(column(ACTIONS_WIDTH).justify_end().child("操作"))
}
