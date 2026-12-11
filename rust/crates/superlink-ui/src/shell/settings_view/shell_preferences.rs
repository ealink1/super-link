use super::*;
use superlink_app::settings::{MAX_SHELL_FONT_SIZE, MIN_SHELL_FONT_SIZE};

impl SuperLinkApp {
    pub(super) fn shell_preferences(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let size = self.settings.shell_font_size();
        let reconnect = self.settings.shell_reconnect_enabled();
        let current_program = self.settings.shell_default_program();
        let programs = if cfg!(windows) {
            [
                ("settings-shell-system", "系统默认", ""),
                ("settings-shell-program-a", "PowerShell", "powershell.exe"),
                ("settings-shell-program-b", "CMD", "cmd.exe"),
            ]
        } else {
            [
                ("settings-shell-system", "系统默认", ""),
                ("settings-shell-program-a", "Zsh", "/bin/zsh"),
                ("settings-shell-program-b", "Bash", "/bin/bash"),
            ]
        };
        let mut choices = div().flex().flex_wrap().gap_2();
        for (id, label, program) in programs {
            let selected = current_program.as_deref().unwrap_or("") == program;
            choices = choices.child(self.preference_button(
                id,
                label,
                selected,
                true,
                move |this, cx| {
                    this.settings
                        .set("shell.defaultProgram", serde_json::json!(program));
                    cx.notify();
                },
                cx,
            ));
        }
        div()
            .w_full()
            .max_w(px(880.))
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_4()
            .tab_group()
            .child(
                self.settings_panel(
                    "终端显示",
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(self.settings_label("调整终端正文的字号，与通用界面字体分别设置。"))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .flex_wrap()
                                .gap_3()
                                .child(
                                    div()
                                        .flex_1()
                                        .text_size(crate::ui_typography::size(13.))
                                        .text_color(theme.text)
                                        .child("终端字号"),
                                )
                                .child(self.preference_button(
                                    "settings-shell-font-minus",
                                    "−",
                                    false,
                                    size > MIN_SHELL_FONT_SIZE as u32,
                                    |this, cx| this.adjust_settings_shell_font(-1, cx),
                                    cx,
                                ))
                                .child(
                                    div()
                                        .w(px(40.))
                                        .text_center()
                                        .text_size(crate::ui_typography::size(13.))
                                        .text_color(theme.text)
                                        .child(size.to_string()),
                                )
                                .child(self.preference_button(
                                    "settings-shell-font-plus",
                                    "+",
                                    false,
                                    size < MAX_SHELL_FONT_SIZE as u32,
                                    |this, cx| this.adjust_settings_shell_font(1, cx),
                                    cx,
                                )),
                        )
                        .child(
                            div()
                                .p_4()
                                .rounded_md()
                                .bg(theme.canvas)
                                .font_family(if cfg!(windows) {
                                    "Consolas"
                                } else if cfg!(target_os = "macos") {
                                    "Menlo"
                                } else {
                                    "monospace"
                                })
                                .text_size(px(size as f32))
                                .text_color(theme.text)
                                .child("$ ssh user@host"),
                        )
                        .into_any_element(),
                ),
            )
            .child(
                self.settings_panel(
                    "本地终端",
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(self.settings_label(
                            "默认 Shell 用于新建的本地终端，已打开的会话继续运行。",
                        ))
                        .child(choices)
                        .into_any_element(),
                ),
            )
            .child(
                self.settings_panel(
                    "SSH 连接",
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .flex_wrap()
                                .gap_3()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(180.))
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_size(crate::ui_typography::size(13.))
                                                .text_color(theme.text)
                                                .child("断线自动重连"),
                                        )
                                        .child(
                                            self.settings_label("连接意外中断时尝试重新建立会话。"),
                                        ),
                                )
                                .child(self.preference_button(
                                    "settings-shell-reconnect",
                                    if reconnect { "已开启" } else { "已关闭" },
                                    reconnect,
                                    true,
                                    |this, cx| {
                                        this.settings.set(
                                            "shell.autoReconnect",
                                            serde_json::json!(
                                                !this.settings.shell_reconnect_enabled()
                                            ),
                                        );
                                        this.terminal_page
                                            .update(cx, |page, cx| page.refresh_preferences(cx));
                                        cx.notify();
                                    },
                                    cx,
                                )),
                        )
                        .child(div().h(px(1.)).bg(theme.border.opacity(0.5)))
                        .child(self.settings_shortcut(
                            "shell/server.svg",
                            "主机管理",
                            "管理 SSH 主机、身份认证、分组与标签。",
                            self.settings_action(
                                "settings-shell-hosts",
                                "管理主机",
                                false,
                                |this, _, cx| {
                                    if !this.park_workbench(cx) {
                                        return;
                                    }
                                    this.settings_open = false;
                                    this.workspace = Workspace::Shell;
                                    this.terminal_page
                                        .update(cx, |page, cx| page.manage_hosts(cx));
                                    cx.notify();
                                },
                                cx,
                            ),
                        ))
                        .into_any_element(),
                ),
            )
            .into_any_element()
    }

    fn adjust_settings_shell_font(&mut self, delta: i64, cx: &mut Context<Self>) {
        let size = (self.settings.shell_font_size() as i64 + delta)
            .clamp(MIN_SHELL_FONT_SIZE as i64, MAX_SHELL_FONT_SIZE as i64);
        self.settings.set("shell.fontSize", serde_json::json!(size));
        self.terminal_page
            .update(cx, |page, cx| page.refresh_preferences(cx));
        cx.notify();
    }
}
