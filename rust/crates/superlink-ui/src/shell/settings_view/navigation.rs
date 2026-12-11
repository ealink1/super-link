use super::*;

impl SuperLinkApp {
    pub(super) fn settings_navigation(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let mut entries = div().flex().flex_col().gap_1();
        let mut scope = None;
        for section in Section::ALL {
            if scope != Some(section.scope()) {
                scope = Some(section.scope());
                entries = entries.child(
                    div()
                        .px_3()
                        .pt_4()
                        .pb_2()
                        .text_size(crate::ui_typography::size(11.))
                        .text_color(theme.muted)
                        .child(section.scope().label()),
                );
            }
            let active = self.settings_section == section;
            entries = entries.child(
                div()
                    .id(SharedString::from(format!(
                        "settings-nav-{}",
                        section.key()
                    )))
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .h(px(40.))
                    .px_3()
                    .gap_3()
                    .rounded_md()
                    .cursor_pointer()
                    .text_size(crate::ui_typography::size(13.))
                    .font_weight(crate::ui_typography::weight(if active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    }))
                    .text_color(if active { theme.accent } else { theme.text })
                    .bg(if active {
                        theme.accent_soft
                    } else {
                        gpui::transparent_black()
                    })
                    .hover(move |style| style.bg(theme.accent_soft))
                    .focus(move |style| style.bg(theme.button))
                    .child(icons::icon(
                        section.icon(),
                        16.,
                        if active { theme.accent } else { theme.muted },
                    ))
                    .child(div().flex_1().child(section.title()))
                    .when(active, |row| {
                        row.child(icons::icon("shell/chevron-right.svg", 13., theme.accent))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_section = section;
                        cx.notify();
                    }))
                    .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            this.settings_section = section;
                            cx.stop_propagation();
                            cx.notify();
                        }
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .w(px(216.))
            .h_full()
            .min_h(px(0.))
            .p_3()
            .flex_shrink_0()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(44.))
                    .px_2()
                    .child(icons::icon("superlink/settings.svg", 18., theme.text))
                    .child(
                        div()
                            .flex_1()
                            .text_size(crate::ui_typography::size(16.))
                            .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                            .text_color(theme.text)
                            .child("设置"),
                    )
                    .child(
                        div()
                            .id("close-settings")
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(28.))
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |style| style.bg(theme.accent_soft))
                            .child(icons::icon("shell/x.svg", 14., theme.muted))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.settings_open = false;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .id("settings-navigation-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .child(entries),
            )
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .m_2()
                    .pt_4()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(icons::icon("shell/shield.svg", 14., theme.muted))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .text_size(crate::ui_typography::size(11.))
                            .text_color(theme.muted)
                            .child("本机工作区")
                            .child("偏好设置仅保存在当前设备"),
                    ),
            )
            .into_any_element()
    }
}
