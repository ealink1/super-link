use super::*;
use widgets::bytes;

fn section_header(title: &'static str, icon: &'static str, theme: Theme) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_2()
        .text_size(crate::ui_typography::size(12.))
        .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
        .child(icons::icon(icon, 13., theme.muted))
        .child(title)
        .into_any_element()
}

fn container(theme: Theme) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .min_w(px(0.))
        .p_3()
        .gap_2()
        .rounded_lg()
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface)
}

impl TerminalPage {
    pub(super) fn monitor_partitions(&self, metrics: &Metrics) -> AnyElement {
        let theme = self.theme;
        container(theme)
            .child(section_header("磁盘分区", "shell/monitor-disk.svg", theme))
            .when(metrics.details.partitions.is_empty(), |body| {
                body.child(
                    div()
                        .text_size(crate::ui_typography::size(11.))
                        .text_color(theme.muted)
                        .child("未采集磁盘分区"),
                )
            })
            .children(metrics.details.partitions.iter().take(100).enumerate().map(
                |(index, partition)| {
                    let percent = partition_percent(partition);
                    let tint = if percent >= 90. {
                        theme.danger
                    } else if percent >= 80. {
                        theme.warning_text
                    } else {
                        theme.accent
                    };
                    div()
                        .flex()
                        .flex_col()
                        .flex_shrink_0()
                        .min_w(px(0.))
                        .gap_2()
                        .py_1()
                        .when(index > 0, |row| {
                            row.pt_2().border_t_1().border_color(theme.border)
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_size(crate::ui_typography::size(11.))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .truncate()
                                        .child(partition.mount.clone()),
                                )
                                .child(div().flex_shrink_0().text_color(theme.muted).child(
                                    format!(
                                        "{} / {}",
                                        bytes(partition.used),
                                        bytes(partition.total)
                                    ),
                                ))
                                .child(
                                    div()
                                        .w(px(32.))
                                        .flex_shrink_0()
                                        .text_right()
                                        .font_family("monospace")
                                        .text_color(if percent >= 90. {
                                            theme.danger
                                        } else {
                                            theme.text
                                        })
                                        .child(format!("{percent:.0}%")),
                                ),
                        )
                        .child(
                            div().h(px(3.)).rounded_full().bg(theme.button).child(
                                div().h_full().w(relative((percent / 100.) as f32)).bg(tint),
                            ),
                        )
                },
            ))
            .into_any_element()
    }

    pub(super) fn monitor_interfaces(&self, metrics: &Metrics) -> AnyElement {
        let theme = self.theme;
        container(theme)
            .child(section_header("网络接口", "shell/monitor-net.svg", theme))
            .when(metrics.details.networks.is_empty(), |body| {
                body.child(
                    div()
                        .text_size(crate::ui_typography::size(11.))
                        .text_color(theme.muted)
                        .child("未采集网络接口"),
                )
            })
            .children(metrics.details.networks.iter().take(100).enumerate().map(
                |(index, network)| {
                    let rate = self
                        .auxiliary
                        .monitor
                        .rates
                        .networks
                        .iter()
                        .find(|rate| rate.name == network.name);
                    let speeds = rate
                        .map(|rate| {
                            format!(
                                "↓ {}/s   ↑ {}/s",
                                bytes(rate.received as u64),
                                bytes(rate.sent as u64)
                            )
                        })
                        .unwrap_or_else(|| "正在采样…".into());
                    div()
                        .flex()
                        .flex_col()
                        .flex_shrink_0()
                        .min_w(px(0.))
                        .gap_1()
                        .py_1()
                        .when(index > 0, |row| {
                            row.pt_2().border_t_1().border_color(theme.border)
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_size(crate::ui_typography::size(11.))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .truncate()
                                        .child(network.name.clone()),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .font_family("monospace")
                                        .text_color(theme.muted)
                                        .child(speeds),
                                ),
                        )
                        .children(metrics.details.addresses.get(&network.name).map(|address| {
                            div()
                                .truncate()
                                .text_size(crate::ui_typography::size(11.))
                                .text_color(theme.muted)
                                .child(address.clone())
                        }))
                },
            ))
            .into_any_element()
    }
}
