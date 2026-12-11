use super::*;
use status::DriverStatus;

impl SuperLinkApp {
    pub(super) fn driver_picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let installed = self.queries.installed_drivers();
        let mut grid = div().flex().flex_wrap().gap_2();
        let descriptors: Vec<_> = superlink_domain::catalog()
            .iter()
            .filter(|d| status::matches(d, &self.drivers.filter))
            .collect();
        let count = descriptors.len();
        for descriptor in descriptors {
            let kind = descriptor.key.to_string();
            let selected = self.drivers.kind == kind;
            let state = DriverStatus::from_driver(installed.iter().find(|d| d.kind == kind));
            grid = grid.child(
                div()
                    .id(SharedString::from(format!("install-driver-{kind}")))
                    .w(gpui::relative(0.48))
                    .min_w(px(190.))
                    .flex_grow()
                    .flex_shrink_0()
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(if selected {
                        theme.accent
                    } else {
                        theme.border.opacity(0.65)
                    })
                    .bg(if selected {
                        theme.accent_soft
                    } else {
                        theme.surface
                    })
                    .flex()
                    .items_center()
                    .gap_3()
                    .cursor_pointer()
                    .hover(move |s| s.bg(theme.accent_soft))
                    .child(icons::icon(
                        icons::datasource_icon(descriptor.key),
                        22.,
                        if selected { theme.accent } else { theme.muted },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(crate::ui_typography::size(13.))
                                    .text_color(theme.text)
                                    .child(descriptor.name),
                            )
                            .child(
                                div()
                                    .text_size(crate::ui_typography::size(11.))
                                    .text_color(state.color(theme))
                                    .child(format!(
                                        "{} · {}",
                                        status::family(descriptor.family),
                                        state.label()
                                    )),
                            ),
                    )
                    .children(selected.then(|| icons::icon("shell/check.svg", 15., theme.accent)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.drivers.cancel.is_none() {
                            this.drivers.kind = kind.clone();
                            this.drivers.expanded = false;
                            cx.notify();
                        }
                    })),
            );
        }
        if count == 0 {
            grid = grid.child(
                div()
                    .w_full()
                    .p_5()
                    .child(self.settings_label("没有匹配的数据源，请换个关键词。")),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(36.))
                    .px_3()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.canvas)
                    .child(icons::icon("shell/search.svg", 15., theme.muted))
                    .child(div().flex_1().child(self.drivers.search.clone())),
            )
            .child(
                div()
                    .id("driver-type-list")
                    .h(px(240.))
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .child(grid),
            )
            .child(self.settings_label(format!("{} 个数据源 · 选择后查看驱动代理状态", count)))
            .into_any_element()
    }
}
