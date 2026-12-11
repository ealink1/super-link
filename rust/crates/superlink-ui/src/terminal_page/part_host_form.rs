use super::*;

mod controls;
mod feedback;

impl TerminalPage {
    pub(super) fn host_form(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        div()
            .flex()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .p_6()
            .items_center()
            .justify_center()
            .bg(theme.canvas)
            .text_size(crate::ui_typography::size(13.))
            .text_color(theme.text)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .max_w(px(740.))
                    .max_h(relative(1.))
                    .min_h(px(0.))
                    .rounded_xl()
                    .shadow_lg()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .overflow_hidden()
                    .child(self.host_form_header(cx))
                    .child(
                        div()
                            .id("host-form-scroll")
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .p_5()
                            .gap_4()
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .flex_shrink_0()
                                    .gap_5()
                                    .child(self.host_connection_fields(cx))
                                    .child(self.host_organization_fields(cx)),
                            ),
                    )
                    // Probe feedback must remain visible even when the fields scroll.
                    .children(self.host_form_feedback(cx).map(|feedback| {
                        div()
                            .id("host-form-feedback-scroll")
                            .flex_shrink_0()
                            .min_h(px(0.))
                            .max_h(px(200.))
                            .overflow_y_scroll()
                            .px_5()
                            .pb_3()
                            .child(feedback)
                    }))
                    .child(self.host_form_footer(cx)),
            )
    }

    fn host_form_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_3()
            .px_5()
            .py_4()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(38.))
                    .rounded_lg()
                    .bg(theme.accent_soft)
                    .child(icons::icon("shell/server.svg", 20., theme.accent)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap_1()
                    .child(
                        div()
                            .text_size(crate::ui_typography::size(17.))
                            .font_weight(crate::ui_typography::weight(FontWeight::BOLD))
                            .child(if self.editing_host.is_some() {
                                "编辑主机"
                            } else {
                                "新建主机"
                            }),
                    )
                    .child(
                        div()
                            .text_size(crate::ui_typography::size(12.))
                            .text_color(theme.muted)
                            .child("配置 SSH 连接，安全访问远程服务器"),
                    ),
            )
            .child(
                self.host_form_button("close-host-form", "", false, false)
                    .w(px(32.))
                    .px_0()
                    .child(icons::icon("shell/x.svg", 16., theme.muted))
                    .on_click(cx.listener(|this, _, _, cx| this.close_host_form(cx))),
            )
    }

    fn host_connection_fields(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(280.))
            .gap_4()
            .child(self.host_form_section("连接信息", "shell/network.svg"))
            .child(self.host_form_field("名称", &self.form_name))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(self.host_form_field("主机地址", &self.form_host).flex_1())
                    .child(
                        self.host_form_field("端口", &self.form_port)
                            .w(px(80.))
                            .flex_shrink_0(),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .pt_2()
                    .child(self.host_form_section("身份认证", "shell/shield.svg"))
                    .child(self.host_auth_selector(cx))
                    .child(self.host_form_field("用户名", &self.form_user))
                    .when(!self.form_key_mode, |form| {
                        form.child(self.host_secret_field("密码", false, cx))
                    })
                    .when(self.form_key_mode, |form| {
                        form.child(self.host_form_field_with_action(
                            "私钥文件",
                            &self.form_key_path,
                            cx,
                        ))
                        .child(self.host_secret_field(
                            "私钥口令 · 可选",
                            true,
                            cx,
                        ))
                    })
                    .children(self.editing_host.as_ref().map(|_| {
                        div()
                            .text_size(crate::ui_typography::size(11.))
                            .text_color(self.theme.muted)
                            .child(if self.form_credentials_loading {
                                "正在读取已保存的凭据…"
                            } else {
                                "输入新值可修改凭据，留空则保留原值"
                            })
                    }))
                    .child(self.host_remember_control(cx)),
            )
    }

    fn host_organization_fields(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        div()
            .flex()
            .flex_col()
            .w(px(216.))
            .min_w(px(180.))
            .flex_grow()
            .p_4()
            .gap_4()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .bg(theme.canvas)
            .child(self.host_form_section("管理信息", "shell/folder.svg"))
            .child(self.host_system_selector(cx))
            .child(self.host_form_field("分组", &self.form_group))
            .child(self.host_form_field("标签", &self.form_tags))
            .child(self.host_form_field("备注", &self.form_notes))
    }
}
