use super::*;
use gpui::{Div, Stateful};

impl TerminalPage {
    pub(super) fn host_form_section(&self, title: &str, icon: &'static str) -> Div {
        div()
            .flex()
            .items_center()
            .gap_2()
            .text_size(crate::ui_typography::size(12.))
            .font_weight(crate::ui_typography::weight(FontWeight::BOLD))
            .child(icons::icon(icon, 14., self.theme.muted))
            .child(title.to_owned())
    }

    pub(super) fn host_form_field(&self, label: &str, editor: &Entity<SqlEditor>) -> Div {
        div()
            .flex()
            .flex_col()
            .min_w(px(0.))
            .gap_2()
            .child(
                div()
                    .text_size(crate::ui_typography::size(12.))
                    .text_color(self.theme.muted)
                    .child(label.to_owned()),
            )
            .child(self.host_form_input(editor))
    }

    fn host_form_input(&self, editor: &Entity<SqlEditor>) -> Div {
        let theme = self.theme;
        div()
            .flex()
            .items_center()
            .min_w(px(0.))
            .h(px(34.))
            .px_3()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .text_color(theme.text)
            .child(editor.clone())
    }

    pub(super) fn host_form_field_with_action(
        &self,
        label: &str,
        editor: &Entity<SqlEditor>,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(crate::ui_typography::size(12.))
                    .text_color(self.theme.muted)
                    .child(label.to_owned()),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(self.host_form_input(editor).flex_1())
                    .child(
                        self.host_form_button("host-pick-key", "选择文件", false, false)
                            .on_click(cx.listener(|this, _, _, cx| this.pick_private_key(cx))),
                    ),
            )
    }

    pub(super) fn host_auth_selector(&self, cx: &mut Context<Self>) -> Div {
        let theme = self.theme;
        div()
            .flex()
            .p_1()
            .gap_1()
            .rounded_lg()
            .bg(theme.button)
            .children([(false, "密码认证"), (true, "密钥认证")].into_iter().map(
                |(key_mode, label)| {
                    let selected = self.form_key_mode == key_mode;
                    div()
                        .id(("host-auth-mode", key_mode as usize))
                        .flex()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .h(px(30.))
                        .rounded_md()
                        .cursor_pointer()
                        .border_1()
                        .border_color(if selected {
                            theme.border
                        } else {
                            gpui::transparent_black()
                        })
                        .bg(if selected {
                            theme.surface
                        } else {
                            theme.button
                        })
                        .text_color(if selected { theme.accent } else { theme.muted })
                        .font_weight(crate::ui_typography::weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        }))
                        .hover(move |style| {
                            style.bg(if selected { theme.surface } else { theme.hover })
                        })
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.form_key_mode = key_mode;
                            cx.notify();
                        }))
                },
            ))
    }

    pub(super) fn host_system_selector(&self, cx: &mut Context<Self>) -> Div {
        let theme = self.theme;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(crate::ui_typography::size(12.))
                    .text_color(theme.muted)
                    .child("操作系统"),
            )
            .child(
                div().flex().flex_wrap().gap_2().children(
                    ["Linux", "macOS", "Windows", "其他"]
                        .into_iter()
                        .map(|system| {
                            let selected = self.form_system == system;
                            div()
                                .id(SharedString::from(format!("host-system-{system}")))
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(relative(0.46))
                                .flex_grow()
                                .h(px(30.))
                                .rounded_md()
                                .border_1()
                                .border_color(if selected { theme.accent } else { theme.border })
                                .bg(if selected {
                                    theme.accent_soft
                                } else {
                                    theme.surface
                                })
                                .text_color(if selected { theme.accent } else { theme.muted })
                                .text_size(crate::ui_typography::size(12.))
                                .cursor_pointer()
                                .hover(move |style| style.bg(theme.accent_soft))
                                .child(system)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.form_system = system.into();
                                    cx.notify();
                                }))
                        }),
                ),
            )
    }

    pub(super) fn host_remember_control(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let selected = self.form_remember;
        div()
            .id("host-remember")
            .flex()
            .items_start()
            .gap_2()
            .py_1()
            .cursor_pointer()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(16.))
                    .flex_shrink_0()
                    .rounded_sm()
                    .border_1()
                    .border_color(if selected { theme.accent } else { theme.border })
                    .bg(if selected {
                        theme.accent
                    } else {
                        theme.surface
                    })
                    .children(selected.then(|| icons::icon("shell/check.svg", 12., theme.surface))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .text_size(crate::ui_typography::size(12.))
                    .child("记住密码和私钥口令")
                    .child(
                        div()
                            .text_size(crate::ui_typography::size(11.))
                            .text_color(theme.muted)
                            .child(if selected {
                                "凭据将加密保存在本机"
                            } else {
                                "未勾选时，凭据仅本次运行可用"
                            }),
                    ),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.form_remember = !this.form_remember;
                cx.notify();
            }))
    }

    pub(super) fn host_form_button(
        &self,
        id: &'static str,
        label: &str,
        primary: bool,
        disabled: bool,
    ) -> Stateful<Div> {
        let theme = self.theme;
        div()
            .id(id)
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .h(px(34.))
            .px_3()
            .rounded_md()
            .border_1()
            .border_color(if primary { theme.accent } else { theme.border })
            .bg(if primary { theme.accent } else { theme.surface })
            .text_color(if primary { theme.surface } else { theme.text })
            .text_size(crate::ui_typography::size(12.))
            .when(disabled, |style| {
                style.opacity(0.5).cursor(CursorStyle::OperationNotAllowed)
            })
            .when(!disabled, |style| {
                style.cursor_pointer().hover(move |s| {
                    if primary {
                        s.opacity(0.88)
                    } else {
                        s.bg(theme.button)
                    }
                })
            })
            .child(label.to_owned())
    }
}
