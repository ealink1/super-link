use super::*;

impl SuperLinkApp {
    pub(super) fn about_section(&self, _cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        self.settings_surface(
            div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap_4()
                .child(
                    gpui::img("branding/superlink.png")
                        .size(px(64.))
                        .flex_shrink_0(),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(180.))
                        .gap_1()
                        .child(
                            div()
                                .text_size(crate::ui_typography::size(24.))
                                .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                                .text_color(theme.text)
                                .child("SuperLink"),
                        )
                        .child(self.settings_label("数据库、SSH 与笔记，一个专注的工作区。")),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .gap_1()
                        .child(
                            div()
                                .text_size(crate::ui_typography::size(11.))
                                .text_color(theme.muted)
                                .child("当前版本"),
                        )
                        .child(
                            div()
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .bg(theme.accent_soft)
                                .text_size(crate::ui_typography::size(13.))
                                .font_weight(crate::ui_typography::weight(FontWeight::MEDIUM))
                                .text_color(theme.accent)
                                .child(format!("v{}", superlink_app::updates::current_version())),
                        ),
                )
                .into_any_element(),
        )
    }

    pub(super) fn storage_section(&self, cx: &mut Context<Self>) -> AnyElement {
        self.settings_panel(
            "本机数据",
            div()
                .flex()
                .flex_col()
                .min_w(px(0.))
                .child(self.settings_copy_row(
                    "工作区目录",
                    superlink_app::data_root().display().to_string(),
                    cx,
                ))
                .child(self.settings_info_row(
                    "工作区数据",
                    "SQL 连接、Shell 主机与 Note 笔记保存在当前设备",
                ))
                .child(self.settings_info_row("凭据存储", "本机加密保存，不明文写入磁盘"))
                .into_any_element(),
        )
    }

    pub(super) fn diagnostics_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let expanded = self.settings_diagnostics_expanded;
        self.settings_surface(
            div()
                .flex()
                .flex_col()
                .min_w(px(0.))
                .child(
                    div()
                        .id("settings-diagnostics-toggle")
                        .flex()
                        .items_center()
                        .gap_3()
                        .cursor_pointer()
                        .rounded_md()
                        .hover(move |style| style.bg(theme.canvas))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(36.))
                                .flex_shrink_0()
                                .bg(theme.button)
                                .rounded_md()
                                .child(icons::icon("shell/server.svg", 17., theme.muted)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(crate::ui_typography::size(14.))
                                        .font_weight(crate::ui_typography::weight(
                                            FontWeight::SEMIBOLD,
                                        ))
                                        .text_color(theme.text)
                                        .child("运行诊断"),
                                )
                                .child(
                                    self.settings_label("查看数据路径和驱动状态，排查连接问题。"),
                                ),
                        )
                        .child(
                            div()
                                .text_size(crate::ui_typography::size(12.))
                                .text_color(theme.muted)
                                .child(if expanded { "收起" } else { "展开" }),
                        )
                        .child(icons::icon(
                            if expanded {
                                "shell/chevron-up.svg"
                            } else {
                                "shell/chevron-down.svg"
                            },
                            14.,
                            theme.muted,
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings_diagnostics_expanded =
                                !this.settings_diagnostics_expanded;
                            cx.notify();
                        })),
                )
                .when(expanded, |body| {
                    body.child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w(px(0.))
                            .mt_4()
                            .pt_2()
                            .border_t_1()
                            .border_color(theme.border)
                            .when(self.diagnostics.is_empty(), |body| {
                                body.child(self.settings_label("正在读取诊断信息…"))
                            })
                            .children(self.diagnostics.iter().map(|(label, value)| {
                                self.settings_info_row(label.clone(), value.clone())
                            })),
                    )
                })
                .into_any_element(),
        )
    }

    pub(super) fn update_section(&self, cx: &mut Context<Self>) -> AnyElement {
        self.settings_panel("软件更新", self.update_panel(cx))
    }
}
