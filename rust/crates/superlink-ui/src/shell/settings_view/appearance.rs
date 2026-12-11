use super::appearance_preview::theme_preview;
use super::*;

impl SuperLinkApp {
    pub(super) fn appearance_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let modes = [
            (
                ThemeMode::System,
                "跟随系统",
                "随系统外观自动切换",
                "shell/monitor.svg",
            ),
            (
                ThemeMode::Light,
                "浅色模式",
                "明亮背景，清晰简洁",
                "superlink/sun.svg",
            ),
            (
                ThemeMode::Dark,
                "深色模式",
                "深色背景，柔和对比",
                "superlink/moon.svg",
            ),
        ];
        let choices = div()
            .flex()
            .flex_wrap()
            .gap_3()
            .children(modes.into_iter().enumerate().map(
                |(index, (mode, label, description, icon))| {
                    self.theme_choice(mode, index as isize, label, description, icon, cx)
                },
            ));
        div()
            .id("appearance-preferences")
            .w_full()
            .max_w(px(880.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_4()
            .tab_group()
            .on_key_down(cx.listener(|_, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "tab"
                    && !event.keystroke.modifiers.control
                    && !event.keystroke.modifiers.platform
                {
                    if event.keystroke.modifiers.shift {
                        window.focus_prev();
                    } else {
                        window.focus_next();
                    }
                    cx.stop_propagation();
                }
            }))
            .child(
                self.settings_panel(
                    "工作区主题",
                    div()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child(self.settings_label("应用于 SQL、Shell 和 Note，更改后立即生效。"))
                        .child(choices)
                        .into_any_element(),
                ),
            )
            .child(self.font_preferences(cx))
            .into_any_element()
    }

    fn theme_choice(
        &self,
        mode: ThemeMode,
        tab_index: isize,
        label: &'static str,
        description: &'static str,
        icon: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let active = self.mode == mode;
        div()
            .id(SharedString::from(format!("theme-mode-{}", mode.as_key())))
            .tab_index(tab_index)
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(180.))
            .p_3()
            .gap_3()
            .rounded_lg()
            .border_2()
            .border_color(if active {
                theme.accent
            } else {
                theme.border.opacity(0.65)
            })
            .bg(if active {
                theme.accent_soft
            } else {
                theme.surface
            })
            .cursor_pointer()
            .hover(move |style| style.border_color(theme.accent.opacity(0.65)))
            .focus(move |style| style.border_color(theme.accent).bg(theme.button))
            .child(theme_preview(mode))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icons::icon(icon, 15., theme.muted))
                    .child(
                        div()
                            .flex_1()
                            .text_size(crate::ui_typography::size(13.))
                            .font_weight(crate::ui_typography::weight(FontWeight::MEDIUM))
                            .text_color(theme.text)
                            .child(label),
                    )
                    .child(selection_mark(active, theme)),
            )
            .child(
                div()
                    .text_size(crate::ui_typography::size(12.))
                    .text_color(theme.muted)
                    .child(description),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.set_mode(mode, window, cx)))
            .on_key_down(
                cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        this.set_mode(mode, window, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .into_any_element()
    }
}

pub(super) fn selection_mark(active: bool, theme: Theme) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(18.))
        .flex_shrink_0()
        .rounded_full()
        .border_1()
        .border_color(if active { theme.accent } else { theme.border })
        .bg(if active { theme.accent } else { theme.surface })
        .when(active, |mark| {
            mark.child(icons::icon("shell/check.svg", 12., theme.surface))
        })
        .into_any_element()
}
