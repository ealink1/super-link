use super::*;

impl TerminalPage {
    pub(super) fn monitor_host_summary(&self, metrics: &Metrics) -> AnyElement {
        let theme = self.theme;
        let (name, identity) = match &self.target {
            Some(Target::Remote { host, .. }) => (
                host.name.clone(),
                if self.privacy {
                    "••••@••••••".into()
                } else {
                    format!("{}@{}:{}", host.user, host.host, host.port)
                },
            ),
            _ => ("本地终端".into(), "本机终端".into()),
        };
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .min_w(px(0.))
            .gap_2()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icons::icon("shell/server.svg", 17., theme.accent))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(crate::ui_typography::size(14.))
                            .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                            .child(name),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(crate::ui_typography::size(11.))
                            .text_color(theme.muted)
                            .child(format!("运行 {}", metrics.uptime)),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .min_w(px(0.))
                    .truncate()
                    .font_family("monospace")
                    .text_size(crate::ui_typography::size(12.))
                    .child(identity),
            )
            .child(
                div()
                    .w_full()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(crate::ui_typography::size(11.))
                    .text_color(theme.muted)
                    .child(platform_caption(metrics)),
            )
            .into_any_element()
    }

    pub(super) fn monitor_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let directory = if self.auxiliary.loaded_path.is_empty() {
            "未读取目录"
        } else {
            &self.auxiliary.loaded_path
        };
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .px_3()
            .h(px(36.))
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.canvas)
            .child(icons::icon("shell/folder.svg", 13., theme.muted))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(crate::ui_typography::size(11.))
                    .text_color(theme.muted)
                    .child(directory.to_owned()),
            )
            .when(self.transport.is_some(), |row| {
                row.child(
                    div()
                        .id("monitor-open-sftp")
                        .cursor_pointer()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .text_size(crate::ui_typography::size(11.))
                        .text_color(theme.accent)
                        .hover(move |s| s.bg(theme.accent_soft))
                        .child("SFTP ›")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_panel(super::super::Mode::Files, cx)
                        })),
                )
            })
            .into_any_element()
    }
}
