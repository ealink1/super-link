use super::*;
use superlink_app::settings::{
    MAX_UI_FONT_SIZE, MAX_UI_FONT_WEIGHT, MIN_UI_FONT_SIZE, MIN_UI_FONT_WEIGHT,
};

#[derive(Clone, Copy)]
enum Setting {
    Size,
    Weight,
}

impl Setting {
    fn label(self) -> &'static str {
        match self {
            Self::Size => "字号",
            Self::Weight => "字重",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Size => "size",
            Self::Weight => "weight",
        }
    }
    fn range(self) -> (u32, u32, i32) {
        match self {
            Self::Size => (MIN_UI_FONT_SIZE, MAX_UI_FONT_SIZE, 1),
            Self::Weight => (MIN_UI_FONT_WEIGHT, MAX_UI_FONT_WEIGHT, 100),
        }
    }
}

impl SuperLinkApp {
    pub(super) fn font_preferences(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        self.settings_panel(
            "界面字体",
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .flex_wrap()
                        .child("SQL 列表与表格行高")
                        .children([(-1, "紧凑"), (0, "标准"), (1, "舒适")].into_iter().map(
                            |(value, label)| {
                                let chosen = self
                                    .settings
                                    .get("sql.density")
                                    .and_then(|v| v.as_i64())
                                    .unwrap_or(0)
                                    == value;
                                div()
                                    .id(label)
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .cursor_pointer()
                                    .bg(if chosen {
                                        theme.accent_soft
                                    } else {
                                        theme.button
                                    })
                                    .text_color(if chosen { theme.accent } else { theme.text })
                                    .hover(move |s| s.bg(theme.accent.opacity(0.16)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.settings.set("sql.density", serde_json::json!(value));
                                        crate::ui_typography::set_density(value);
                                        cx.refresh_windows();
                                        cx.notify();
                                    }))
                                    .child(label)
                            },
                        )),
                )
                .child(self.settings_label("调整界面基础字号与字重，立即生效并自动保存。"))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .px_3()
                        .rounded_lg()
                        .bg(theme.canvas)
                        .child(self.font_stepper(
                            Setting::Size,
                            self.settings.ui_font_size(),
                            3,
                            cx,
                        ))
                        .child(div().h(px(1.)).bg(theme.border.opacity(0.6)))
                        .child(self.font_stepper(
                            Setting::Weight,
                            self.settings.ui_font_weight(),
                            5,
                            cx,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_3()
                        .rounded_md()
                        .bg(theme.button)
                        .child(
                            div()
                                .text_size(crate::ui_typography::size(13.))
                                .text_color(theme.text)
                                .child("SuperLink · 数据库、SSH 与笔记"),
                        )
                        .child(self.settings_label("Aa Bb Cc · 0123456789 · 字体效果预览")),
                )
                .into_any_element(),
        )
    }

    fn font_stepper(
        &self,
        setting: Setting,
        value: u32,
        tab: isize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let (min, max, step) = setting.range();
        div()
            .flex()
            .items_center()
            .h(px(48.))
            .gap_3()
            .text_size(crate::ui_typography::size(13.))
            .text_color(theme.text)
            .child(div().flex_1().child(setting.label()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(self.font_step_button(setting, -step, value > min, tab, cx))
                    .child(div().min_w(px(48.)).text_center().child(value.to_string()))
                    .child(self.font_step_button(setting, step, value < max, tab + 1, cx)),
            )
            .into_any_element()
    }

    fn font_step_button(
        &self,
        setting: Setting,
        delta: i32,
        enabled: bool,
        tab: isize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let mut button = div()
            .id(SharedString::from(format!(
                "ui-font-{}-{}",
                setting.key(),
                if delta > 0 { "plus" } else { "minus" }
            )))
            .flex()
            .items_center()
            .justify_center()
            .size(px(32.))
            .rounded_md()
            .text_size(crate::ui_typography::size(18.))
            .text_color(if enabled {
                theme.text
            } else {
                theme.placeholder
            })
            .child(if delta > 0 { "+" } else { "−" });
        if enabled {
            button =
                button
                    .tab_index(tab)
                    .cursor_pointer()
                    .hover(move |style| style.bg(theme.accent_soft).text_color(theme.accent))
                    .focus(move |style| style.bg(theme.accent_soft))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.adjust_interface_font(setting, delta, cx)
                    }))
                    .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                        let modifiers = event.keystroke.modifiers;
                        if matches!(event.keystroke.key.as_str(), "enter" | "space")
                            && !modifiers.control
                            && !modifiers.alt
                            && !modifiers.platform
                        {
                            this.adjust_interface_font(setting, delta, cx);
                            cx.stop_propagation();
                        }
                    }));
        }
        button.into_any_element()
    }

    fn adjust_interface_font(&mut self, setting: Setting, delta: i32, cx: &mut Context<Self>) {
        let (min, max, _) = setting.range();
        let value = match setting {
            Setting::Size => self.settings.ui_font_size(),
            Setting::Weight => self.settings.ui_font_weight(),
        };
        let value = (value as i32 + delta).clamp(min as i32, max as i32) as u32;
        match setting {
            Setting::Size => self.settings.set_ui_font_size(value),
            Setting::Weight => self.settings.set_ui_font_weight(value),
        }
        crate::ui_typography::set_preferences(
            self.settings.ui_font_size(),
            self.settings.ui_font_weight(),
        );
        for bench in self
            .workbench
            .iter_mut()
            .chain(self.parked_workbenches.iter_mut())
        {
            bench.refresh_auto_columns();
        }
        cx.refresh_windows();
        cx.notify();
    }
}
