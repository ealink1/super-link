use super::*;

impl TerminalPage {
    pub(super) fn host_form_feedback(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let theme = self.theme;
        if let Some((_, _, _, fingerprint)) = &self.probe_pending {
            return Some(
                div()
                    .flex()
                    .flex_col()
                    .min_w(px(0.))
                    .p_3()
                    .gap_2()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.warning_border)
                    .bg(theme.warning_bg)
                    .text_color(theme.warning_text)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                            .child(icons::icon("shell/shield.svg", 15., theme.warning_text))
                            .child("首次连接 · 核对主机指纹"),
                    )
                    .child(
                        div()
                            .text_size(crate::ui_typography::size(12.))
                            .child("请通过可信渠道核对以下指纹，确认后继续测试。"),
                    )
                    .child(
                        div()
                            .id("host-fingerprint-scroll")
                            .overflow_x_scroll()
                            .w_full()
                            .min_w(px(0.))
                            .py_2()
                            .px_3()
                            .rounded_md()
                            .bg(theme.surface)
                            .font_family("monospace")
                            .text_size(crate::ui_typography::size(12.))
                            .text_color(theme.text)
                            .whitespace_nowrap()
                            .child(fingerprint.clone()),
                    )
                    .child(
                        div().flex().justify_end().child(
                            self.host_form_button(
                                "confirm-probe-fingerprint",
                                "已核对，仅本次信任并测试",
                                false,
                                self.form_busy,
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.test_host(true, cx))),
                        ),
                    )
                    .into_any_element(),
            );
        }
        self.form_error.as_ref().map(|message| {
            let color = if message.starts_with("测试成功") {
                theme.success
            } else if self.form_busy || message.starts_with("正在") {
                theme.muted
            } else {
                theme.danger
            };
            div()
                .flex()
                .items_start()
                .gap_2()
                .p_3()
                .rounded_lg()
                .border_1()
                .border_color(theme.border)
                .bg(theme.canvas)
                .text_size(crate::ui_typography::size(12.))
                .text_color(color)
                .child(icons::icon("shell/circle-help.svg", 15., color))
                .child(div().flex_1().min_w(px(0.)).child(message.clone()))
                .into_any_element()
        })
    }

    pub(super) fn host_form_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .flex_wrap()
            .justify_between()
            .gap_3()
            .px_5()
            .py_4()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.canvas)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        self.host_form_button(
                            "test-host",
                            if self.form_busy {
                                "处理中…"
                            } else {
                                "测试连接"
                            },
                            false,
                            self.form_busy || self.form_credentials_loading,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.test_host(false, cx))),
                    )
                    .children(self.editing_host.as_ref().map(|_| {
                        div()
                            .id("delete-edited-host")
                            .flex()
                            .items_center()
                            .gap_1()
                            .h(px(34.))
                            .px_2()
                            .rounded_md()
                            .text_size(crate::ui_typography::size(12.))
                            .text_color(theme.danger)
                            .cursor_pointer()
                            .hover(move |s| s.bg(theme.button))
                            .child(icons::icon("shell/trash-2.svg", 14., theme.danger))
                            .child(if self.confirm_host_delete {
                                "确认删除"
                            } else {
                                "删除主机"
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.delete_edited_host(cx)))
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        self.host_form_button("cancel-host", "取消", false, false)
                            .on_click(cx.listener(|this, _, _, cx| this.close_host_form(cx))),
                    )
                    .child(
                        self.host_form_button(
                            "save-host",
                            "保存主机",
                            true,
                            self.form_busy || self.form_credentials_loading,
                        )
                        .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                        .on_click(cx.listener(|this, _, _, cx| this.save_host(cx))),
                    ),
            )
    }
}
