use super::*;

impl ShellWorkspace {
    pub(super) fn tab_row(
        &mut self,
        _rail_width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = self.theme;
        let visible = self.active.is_some() || self.home;
        div()
            .when(visible, |row| {
                row.flex()
                    .items_center()
                    .gap_1()
                    .h(px(34.0))
                    .text_size(crate::ui_typography::size(12.))
                    .px_2()
            })
            .when(!visible, |row| row.h(px(0.)).overflow_hidden())
            .when(visible, |row| {
                row.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .flex_1()
                        .h_full()
                        .min_w(px(0.))
                        .border_b_1()
                        .border_color(theme.border)
                        .child(
                            div()
                                .id("shell-tabs-scroll")
                                .flex()
                                .items_center()
                                .flex_1()
                                .h_full()
                                .min_w(px(0.))
                                .overflow_x_scroll()
                                .children(self.tabs.iter().enumerate().map(|(index, tab)| {
                                    let active = self.active == Some(index);
                                    let status = tab.page.read(cx).indicator_color();
                                    div()
                                        .id(SharedString::from(tab.id.clone()))
                                        .group("shell-tab")
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .px_3()
                                        .mr_2()
                                        .h(px(30.))
                                        .max_w(px(180.))
                                        .flex_shrink_0()
                                        .border_b_2()
                                        .bg(if active {
                                            theme.accent_soft
                                        } else {
                                            theme.canvas
                                        })
                                        .border_color(if active {
                                            theme.accent
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .text_size(crate::ui_typography::size(12.0))
                                        .text_color(if active { theme.text } else { theme.muted })
                                        .cursor_pointer()
                                        .hover(move |style| {
                                            style.bg(if active {
                                                theme.accent_soft
                                            } else {
                                                theme.button
                                            })
                                        })
                                        .on_click(cx.listener(move |this, _event: &gpui::ClickEvent, _, cx| {
                                            this.activate(index, cx);
                                        }))
                                        .on_mouse_down(
                                            gpui::MouseButton::Right,
                                            cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                                                this.menu_left = px(f32::from(event.position.x).clamp(64., f32::from(window.viewport_size().width) - 200.));
                                                this.show_tab_menu(index, cx);
                                            }),
                                        )
                                        .child(crate::icons::icon(
                                            "shell/terminal.svg",
                                            12.,
                                            if active { theme.accent } else { theme.muted },
                                        ))
                                        .child(div().size(px(5.)).flex_shrink_0().rounded_full().bg(status))
                                        .child(div().min_w(px(0.)).truncate().child(SharedString::from(tab.title.clone())))
                                        .child(
                                            div()
                                                .id(SharedString::from(format!("close-{}", tab.id)))
                                                .ml_1()
                                                .opacity(if active { 1.0 } else { 0.0 })
                                                .group_hover("shell-tab", |style| style.opacity(1.0))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.close(index, cx);
                                                }))
                                                .child(crate::icons::icon(
                                                    "shell/x.svg",
                                                    10.,
                                                    theme.muted,
                                                )),
                                        )
                                })),
                        )
                        .child(
                            div()
                                .id("shell-new-local")
                                .cursor_pointer()
                                .px_3()
                                .text_color(theme.text)
                                .child("+")
                                .on_click(cx.listener(|this, _, _, cx| this.open(None, cx))),
                        )
                        .child(
                            div()
                                .id("shell-host-list")
                                .cursor_pointer()
                                .px_3()
                                .py_1()
                                .text_color(theme.text)
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(crate::icons::icon("shell/server.svg", 16., theme.muted))
                                .child("主机")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.manage_hosts(cx);
                                })),
                        ),
                )
            })
    }
}
