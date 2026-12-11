use super::*;
use gpui::{Bounds, Hsla, PathBuilder, Pixels, canvas, point, size};
use widgets::bytes;

const PLOT_HEIGHT: f32 = 80.;

pub(super) fn chart(history: &VecDeque<Sample>, network: bool, theme: Theme) -> AnyElement {
    let plot = super::trend_model::prepare(history, network, Instant::now());
    let samples = plot.down.len();
    let scale = plot.scale;
    let peak = plot.peak;
    let axis_width = if network { 56. } else { 30. };
    let status = match plot.down.last() {
        None if history.is_empty() => "采样中".into(),
        None => "暂无最近数据".into(),
        Some((_, value)) if network => format!("↓ {}/s", bytes(*value as u64)),
        Some((_, value)) => format!("{value:.1}%"),
    };
    let empty_message = if samples == 0 {
        "等待监控采样"
    } else {
        "等待下一次采样"
    };
    let ticks = [scale, scale / 2., 0.].map(|value| {
        if network {
            format!("{}/s", bytes(value as u64))
        } else {
            format!("{value:.0}%")
        }
    });
    let main_color = if network { theme.success } else { theme.accent };
    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .w_full()
        .min_w(px(0.))
        .gap_2()
        .p_3()
        .rounded_lg()
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface)
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(icons::icon("shell/monitor-trend.svg", 13., theme.muted))
                .child(
                    div()
                        .flex_1()
                        .text_size(crate::ui_typography::size(12.))
                        .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                        .child(if network {
                            "网络流量 · 60 秒"
                        } else {
                            "CPU 使用率 · 60 秒"
                        }),
                )
                .child(
                    div()
                        .font_family("monospace")
                        .text_size(crate::ui_typography::size(12.))
                        .text_color(theme.text)
                        .child(status),
                ),
        )
        .child(
            div()
                .flex()
                .flex_shrink_0()
                .w_full()
                .min_w(px(0.))
                .h(px(PLOT_HEIGHT))
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .justify_between()
                        .flex_shrink_0()
                        .w(px(axis_width))
                        .h_full()
                        .text_right()
                        .text_size(crate::ui_typography::size(10.))
                        .line_height(px(14.))
                        .text_color(theme.muted)
                        .children(ticks.map(|label| div().child(label))),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w(px(0.))
                        .h(px(PLOT_HEIGHT))
                        .child(
                            canvas(
                                move |_, _, _| {},
                                move |bounds, _, window, _| {
                                    // Inset the plot so zero values and the endpoint marker are visible.
                                    let bounds = Bounds::new(
                                        bounds.origin + point(px(2.), px(2.)),
                                        size(
                                            (bounds.size.width - px(4.)).max(px(0.)),
                                            (bounds.size.height - px(4.)).max(px(0.)),
                                        ),
                                    );
                                    if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
                                        return;
                                    }
                                    let mut grid = PathBuilder::stroke(px(0.5));
                                    for fraction in [0., 0.5, 1.] {
                                        let y = bounds.top() + bounds.size.height * fraction;
                                        grid.move_to(point(bounds.left(), y));
                                        grid.line_to(point(bounds.right(), y));
                                    }
                                    if let Ok(grid) = grid.build() {
                                        window.paint_path(grid, theme.border);
                                    }
                                    draw_series(&plot.down, scale, main_color, bounds, window);
                                    if network {
                                        draw_series(&plot.up, scale, theme.accent, bounds, window);
                                    }
                                },
                            )
                            .w_full()
                            .h(px(PLOT_HEIGHT))
                            .min_h(px(PLOT_HEIGHT))
                            .flex_shrink_0(),
                        )
                        .children((samples < 2).then(|| {
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(crate::ui_typography::size(11.))
                                .text_color(theme.muted)
                                .child(empty_message)
                        })),
                ),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .pl(px(axis_width + 8.))
                .text_size(crate::ui_typography::size(10.))
                .text_color(theme.muted)
                .children(["60 秒前", "30 秒前", "现在"].map(|label| div().child(label))),
        )
        .when(network, |chart| {
            chart.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .text_size(crate::ui_typography::size(11.))
                    .child(div().text_color(theme.success).child("↓ 下载"))
                    .child(div().text_color(theme.accent).child("↑ 上传"))
                    .child(div().text_color(theme.muted).child(if samples == 0 {
                        "等待采样".into()
                    } else {
                        format!("峰值 {}/s", bytes(peak as u64))
                    })),
            )
        })
        .into_any_element()
}

fn draw_series(
    values: &[(f32, f64)],
    scale: f64,
    color: Hsla,
    bounds: Bounds<Pixels>,
    window: &mut Window,
) {
    let position = |x: f32, value: f64| {
        point(
            bounds.left() + bounds.size.width * x,
            bounds.bottom() - bounds.size.height * (value / scale).clamp(0., 1.) as f32,
        )
    };
    let Some(&(last_x, last_value)) = values.last() else {
        return;
    };
    if values.len() >= 2 {
        let mut area = PathBuilder::fill();
        area.move_to(point(position(values[0].0, 0.).x, bounds.bottom()));
        for &(x, value) in values {
            area.line_to(position(x, value));
        }
        area.line_to(point(position(last_x, 0.).x, bounds.bottom()));
        area.close();
        if let Ok(area) = area.build() {
            window.paint_path(area, color.opacity(0.08));
        }
        let mut line = PathBuilder::stroke(px(1.5));
        for (index, &(x, value)) in values.iter().enumerate() {
            if index == 0 {
                line.move_to(position(x, value));
            } else {
                line.line_to(position(x, value));
            }
        }
        if let Ok(line) = line.build() {
            window.paint_path(line, color);
        }
    }
    let endpoint = position(last_x, last_value);
    window.paint_quad(gpui::fill(
        Bounds::new(endpoint - point(px(2.), px(2.)), size(px(4.), px(4.))),
        color,
    ));
}
