use super::*;

pub(super) fn theme_preview(mode: ThemeMode) -> AnyElement {
    let mut preview = div()
        .flex()
        .w_full()
        .h(px(112.))
        .flex_shrink_0()
        .overflow_hidden()
        .rounded_md();
    match mode {
        ThemeMode::System => {
            preview = preview
                .child(mini_workspace(Theme::light()))
                .child(mini_workspace(Theme::dark()));
        }
        ThemeMode::Light => {
            preview = preview.child(mini_workspace(Theme::light()));
        }
        ThemeMode::Dark => {
            preview = preview.child(mini_workspace(Theme::dark()));
        }
    }
    preview.into_any_element()
}

fn mini_workspace(palette: Theme) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.))
        .h_full()
        .bg(palette.canvas)
        .border_1()
        .border_color(palette.border)
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .h(px(16.))
                .flex_shrink_0()
                .px_2()
                .bg(palette.surface)
                .border_b_1()
                .border_color(palette.border)
                .children((0..3).map(|_| {
                    div()
                        .size(px(3.))
                        .rounded_full()
                        .bg(palette.muted.opacity(0.6))
                })),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .min_h(px(0.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .w(gpui::relative(0.24))
                        .min_w(px(16.))
                        .gap_2()
                        .p_1p5()
                        .bg(palette.sidebar)
                        .border_r_1()
                        .border_color(palette.border)
                        .child(
                            div()
                                .h(px(4.))
                                .w_full()
                                .rounded_sm()
                                .bg(palette.muted.opacity(0.3)),
                        )
                        .child(
                            div()
                                .h(px(6.))
                                .w_full()
                                .rounded_sm()
                                .bg(palette.accent_soft),
                        )
                        .child(
                            div()
                                .h(px(4.))
                                .w(gpui::relative(0.7))
                                .rounded_sm()
                                .bg(palette.muted.opacity(0.3)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.))
                        .p_2()
                        .gap_2()
                        .child(
                            div()
                                .h(px(4.))
                                .w(gpui::relative(0.55))
                                .rounded_sm()
                                .bg(palette.accent.opacity(0.7)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .rounded_sm()
                                .overflow_hidden()
                                .border_1()
                                .border_color(palette.border)
                                .bg(palette.surface)
                                .child(div().h(px(10.)).flex_shrink_0().bg(palette.button))
                                .children((0..3).map(|row| {
                                    div()
                                        .flex()
                                        .flex_1()
                                        .items_center()
                                        .px_1()
                                        .gap_1()
                                        .border_t_1()
                                        .border_color(palette.border)
                                        .bg(if row == 1 {
                                            palette.accent_soft
                                        } else {
                                            palette.surface
                                        })
                                        .children((0..3).map(|_| {
                                            div()
                                                .flex_1()
                                                .h(px(2.))
                                                .rounded_sm()
                                                .bg(palette.muted.opacity(0.35))
                                        }))
                                })),
                        ),
                ),
        )
        .into_any_element()
}
