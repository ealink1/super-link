use super::*;
use gpui::Div;
use superlink_app::HostCredentials;

impl TerminalPage {
    pub(super) fn reset_host_secrets(&mut self, cx: &mut Context<Self>) {
        self.form_credentials_loading = false;
        self.form_show_password = false;
        self.form_show_passphrase = false;
        for editor in [&self.form_password, &self.form_passphrase] {
            editor.update(cx, |editor, cx| {
                editor.set_text("", cx);
                editor.set_enabled(true, cx);
                editor.set_masked(true, cx);
            });
        }
    }

    pub(super) fn load_host_secrets(&mut self, host: ShellHost, cx: &mut Context<Self>) {
        let generation = self.form_generation;
        self.form_credentials_loading = true;
        for editor in [&self.form_password, &self.form_passphrase] {
            editor.update(cx, |editor, cx| {
                editor.set_enabled(false, cx);
                editor.set_placeholder("正在读取…", cx);
            });
        }
        let hosts = self.hosts.clone();
        let task = cx
            .background_executor()
            .spawn(async move { hosts.credentials(&host) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if !this.form_open || this.form_generation != generation {
                    return;
                }
                this.form_credentials_loading = false;
                let credentials = match result {
                    Ok(value) => value.unwrap_or_default(),
                    Err(_) => {
                        this.form_error =
                            Some("无法读取已保存的主机凭据，请关闭后重新打开重试".into());
                        HostCredentials::default()
                    }
                };
                for (editor, value, placeholder) in [
                    (
                        &this.form_password,
                        credentials.password,
                        "未保存密码，请输入",
                    ),
                    (
                        &this.form_passphrase,
                        credentials.passphrase,
                        "私钥口令（可选）",
                    ),
                ] {
                    editor.update(cx, |editor, cx| {
                        editor.set_text(value, cx);
                        editor.set_placeholder(placeholder, cx);
                        editor.set_enabled(true, cx);
                        editor.set_masked(true, cx);
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn host_secret_field(
        &self,
        label: &'static str,
        passphrase: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = self.theme;
        let editor = if passphrase {
            &self.form_passphrase
        } else {
            &self.form_password
        };
        let visible = if passphrase {
            self.form_show_passphrase
        } else {
            self.form_show_password
        };
        let loading = self.form_credentials_loading;
        div()
            .flex()
            .flex_col()
            .min_w(px(0.))
            .gap_2()
            .child(
                div()
                    .text_size(crate::ui_typography::size(12.))
                    .text_color(theme.muted)
                    .child(label),
            )
            .child(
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
                    .child(div().flex_1().min_w(px(0.)).child(editor.clone()))
                    .child(
                        div()
                            .id(if passphrase {
                                "host-show-passphrase"
                            } else {
                                "host-show-password"
                            })
                            .h(px(28.))
                            .px_2()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_sm()
                            .text_size(crate::ui_typography::size(11.))
                            .text_color(theme.accent)
                            .opacity(if loading { 0.5 } else { 1. })
                            .child(if visible { "隐藏" } else { "显示" })
                            .when(!loading, |s| {
                                s.cursor_pointer()
                                    .tab_index(0)
                                    .hover(move |s| s.bg(theme.accent_soft))
                                    .focus(move |s| s.bg(theme.accent_soft))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_host_secret(passphrase, cx)
                            }))
                            .on_key_down(cx.listener(
                                move |this, event: &gpui::KeyDownEvent, _, cx| {
                                    if matches!(event.keystroke.key.as_str(), "enter" | "space")
                                        && !event.keystroke.modifiers.platform
                                        && !event.keystroke.modifiers.control
                                        && !event.keystroke.modifiers.alt
                                    {
                                        this.toggle_host_secret(passphrase, cx);
                                        cx.stop_propagation();
                                    }
                                },
                            )),
                    ),
            )
    }

    fn toggle_host_secret(&mut self, passphrase: bool, cx: &mut Context<Self>) {
        if self.form_credentials_loading {
            return;
        }
        let (visible, editor) = if passphrase {
            (&mut self.form_show_passphrase, &self.form_passphrase)
        } else {
            (&mut self.form_show_password, &self.form_password)
        };
        *visible = !*visible;
        editor.update(cx, |editor, cx| editor.set_masked(!*visible, cx));
        cx.notify();
    }
}
