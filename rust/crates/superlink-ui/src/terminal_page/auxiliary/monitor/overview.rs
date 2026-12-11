use super::*;
use widgets::{bytes, chart, ratio};

impl TerminalPage {
    pub(super) fn monitor_overview(&self, metrics: &Metrics, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let state = &self.auxiliary.monitor;
        let cpu = cpu_total(&state.rates);
        let (down, up) = host_totals(&state.rates);
        let root = metrics.details.partitions.iter().find(|p| p.mount == "/");
        let disk = root.map(partition_percent);
        let cards = [
            compact_card(
                "CPU",
                if state.rates.ready {
                    format!("{cpu:.1}%")
                } else {
                    "采样中".into()
                },
                cpu_caption(metrics, &state.rates),
                state.rates.ready.then_some(cpu / 100.),
                theme,
            ),
            compact_card(
                "内存",
                format!(
                    "{:.0}%",
                    ratio(metrics.memory_used, metrics.memory_total) * 100.
                ),
                format!(
                    "{} / {}",
                    bytes(metrics.memory_used),
                    bytes(metrics.memory_total)
                ),
                Some(ratio(metrics.memory_used, metrics.memory_total)),
                theme,
            ),
            compact_card(
                "磁盘",
                disk.map(|percent| format!("{percent:.0}%"))
                    .unwrap_or_else(|| "—".into()),
                root.map(|p| format!("{} / {}", bytes(p.used), bytes(p.total)))
                    .unwrap_or_else(|| "未采集根分区".into()),
                disk.map(|percent| percent / 100.),
                theme,
            ),
            compact_card(
                "网络",
                if state.rates.ready {
                    format!("↓ {}/s", bytes(down as u64))
                } else {
                    "↓ 采样中".into()
                },
                if state.rates.ready {
                    format!("↑ {}/s", bytes(up as u64))
                } else {
                    "↑ 采样中".into()
                },
                None,
                theme,
            ),
        ];
        div()
            .flex()
            .flex_col()
            .w_full()
            .min_w(px(0.))
            .flex_shrink_0()
            .gap_3()
            .child(self.monitor_host_summary(metrics))
            .child(
                div()
                    .grid()
                    .grid_cols(2)
                    .gap_2()
                    .children(cards.into_iter().enumerate().map(|(index, card)| {
                        div()
                            .id(("monitor-overview-card", index))
                            .min_w(px(0.))
                            .cursor_pointer()
                            .child(card)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.auxiliary.monitor.view = [1, 3, 4, 5][index];
                                cx.notify();
                            }))
                    })),
            )
            .child(chart(&state.history, false, theme))
            .child(self.monitor_partitions(metrics))
            .child(self.monitor_interfaces(metrics))
            .into_any_element()
    }
}

fn compact_card(
    title: &str,
    value: String,
    caption: String,
    progress: Option<f64>,
    theme: Theme,
) -> AnyElement {
    let tint = match progress {
        Some(value) if value >= 0.9 => theme.danger,
        Some(value) if value >= 0.8 => theme.warning_text,
        _ => theme.accent,
    };
    let header = div()
        .flex()
        .items_center()
        .gap_1()
        .text_size(crate::ui_typography::size(11.))
        .text_color(theme.muted)
        .child(icons::icon(
            match title {
                "CPU" => "shell/monitor-cpu.svg",
                "内存" => "shell/monitor-mem.svg",
                "磁盘" => "shell/monitor-disk.svg",
                _ => "shell/monitor-net.svg",
            },
            13.,
            theme.muted,
        ))
        .child(title.to_owned());
    let card = div()
        .flex()
        .flex_col()
        .justify_between()
        .w_full()
        .min_w(px(0.))
        .flex_shrink_0()
        .h(px(88.))
        .p_3()
        .line_height(px(16.))
        .rounded_lg()
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface)
        .overflow_hidden();
    if title == "网络" {
        return card
            .child(header)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .font_family("monospace")
                    .text_size(crate::ui_typography::size(12.))
                    .text_color(theme.text)
                    .child(div().min_w(px(0.)).truncate().child(value))
                    .child(div().min_w(px(0.)).truncate().child(caption)),
            )
            .into_any_element();
    }
    card.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_1()
            .min_w(px(0.))
            .child(header.flex_shrink_0())
            .child(
                div()
                    .min_w(px(0.))
                    .truncate()
                    .font_family("monospace")
                    .text_size(crate::ui_typography::size(18.))
                    .line_height(px(24.))
                    .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                    .text_color(if progress.is_some_and(|value| value >= 0.9) {
                        theme.danger
                    } else {
                        theme.text
                    })
                    .child(value),
            ),
    )
    .child(
        div()
            .h(px(3.))
            .flex_shrink_0()
            .w_full()
            .rounded_full()
            .bg(theme.button)
            .children(progress.map(|value| {
                div()
                    .h_full()
                    .w(relative(value.clamp(0., 1.) as f32))
                    .bg(tint)
            })),
    )
    .child(
        div()
            .flex()
            .justify_between()
            .gap_1()
            .min_w(px(0.))
            .text_size(crate::ui_typography::size(11.))
            .text_color(theme.muted)
            .children(
                caption
                    .splitn(2, " / ")
                    .map(|part| div().min_w(px(0.)).truncate().child(part.to_owned())),
            ),
    )
    .into_any_element()
}
