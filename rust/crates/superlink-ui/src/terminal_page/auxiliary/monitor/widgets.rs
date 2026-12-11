use super::*;
pub(super) fn bytes(value: u64) -> String {
    for (size, unit) in [
        (1u64 << 40, "TiB"),
        (1 << 30, "GiB"),
        (1 << 20, "MiB"),
        (1 << 10, "KiB"),
    ] {
        if value >= size {
            return format!("{:.1} {unit}", value as f64 / size as f64);
        }
    }
    format!("{value} B")
}
pub(super) fn ratio(used: u64, total: u64) -> f64 {
    if total == 0 {
        0.
    } else {
        (used as f64 / total as f64).clamp(0., 1.)
    }
}
pub(super) fn card(
    title: &str,
    value: String,
    caption: String,
    progress: Option<f64>,
    theme: Theme,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        // Flex wrapping uses this minimum before distributing the row's space.
        // A zero minimum squeezes every CPU core into the same narrow row.
        .min_w(px(160.))
        .gap_2()
        .p_2()
        .rounded_lg()
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface)
        .child(
            div()
                .text_size(crate::ui_typography::size(12.))
                .text_color(theme.muted)
                .child(title.to_string()),
        )
        .child(
            div()
                .text_size(crate::ui_typography::size(14.))
                .whitespace_nowrap()
                .font_weight(crate::ui_typography::weight(gpui::FontWeight::BOLD))
                .child(value),
        )
        .child(
            div()
                .text_size(crate::ui_typography::size(11.))
                .text_color(theme.muted)
                .child(caption),
        )
        .children(progress.map(|progress| {
            div()
                .w_full()
                .h(px(5.))
                .rounded_full()
                .bg(theme.button)
                .child(
                    div()
                        .h_full()
                        .w(gpui::relative(progress.clamp(0., 1.) as f32))
                        .rounded_full()
                        .bg(theme.accent),
                )
        }))
        .into_any_element()
}
pub(super) fn section(
    title: &str,
    children: impl IntoIterator<Item = AnyElement>,
    theme: Theme,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .w_full()
        .min_w(px(0.))
        .flex_shrink_0()
        .gap_2()
        .child(
            div()
                .font_weight(crate::ui_typography::weight(gpui::FontWeight::BOLD))
                .text_color(theme.muted)
                .child(title.to_string()),
        )
        .child(div().flex().flex_wrap().gap_3().children(children))
        .into_any_element()
}
pub(super) fn chart(history: &VecDeque<Sample>, network: bool, theme: Theme) -> AnyElement {
    super::trend::chart(history, network, theme)
}
