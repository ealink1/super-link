use super::*;

impl TerminalPage {
    pub(super) fn host_identity_icon(&self) -> impl IntoElement + use<> {
        div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(36.))
            .flex_shrink_0()
            .rounded_lg()
            .bg(self.theme.accent_soft)
            .child(icons::icon("shell/terminal.svg", 19., self.theme.accent))
    }

    pub(super) fn host_connect_button(
        &self,
        index: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = self.theme;
        div()
            .id(("quick-connect", index))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .gap_2()
            .h(px(30.))
            .px_3()
            .rounded_md()
            .bg(theme.accent_soft)
            .text_color(theme.accent)
            .text_size(crate::ui_typography::size(12.))
            .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
            .cursor_pointer()
            .hover(move |s| s.bg(theme.accent).text_color(theme.surface))
            .child("连接")
            .on_click(
                cx.listener(move |this, _, window, cx| this.connect_host_at(index, window, cx)),
            )
    }

    pub(super) fn host_metadata(&self, host: &ShellHost) -> impl IntoElement + use<> {
        let theme = self.theme;
        let tags = super::super::host_actions::tags(&host.tags);
        div()
            .flex()
            .items_center()
            .gap_1()
            .min_w(px(0.))
            .h(px(20.))
            .line_height(px(14.))
            .overflow_hidden()
            .when(tags.is_empty(), |row| {
                row.child(icons::icon("shell/folder.svg", 12., theme.muted))
                    .child(
                        div()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(crate::ui_typography::size(11.))
                            .text_color(theme.muted)
                            .child(group_label(&host.group)),
                    )
            })
            .children(tags.iter().take(2).map(|tag| {
                div()
                    .min_w(px(0.))
                    .max_w(px(100.))
                    .truncate()
                    .px_2()
                    .py(px(2.))
                    .rounded_sm()
                    .bg(theme.button)
                    .text_size(crate::ui_typography::size(10.5))
                    .text_color(theme.muted)
                    .child(tag.clone())
            }))
            .children((tags.len() > 2).then(|| {
                div()
                    .flex_shrink_0()
                    .text_size(crate::ui_typography::size(11.))
                    .text_color(theme.muted)
                    .child(format!("+{}", tags.len() - 2))
            }))
    }

    /// Latency uses the active theme and is independent of session state.
    pub(super) fn latency_badge(&self, host: &ShellHost) -> Option<gpui::AnyElement> {
        let theme = self.theme;
        let (label, mut color, background) = match *self.host_latency.get(&host.id)? {
            LatencyState::Measuring(_) => ("测速中…".into(), theme.muted, theme.button),
            LatencyState::Measured(ms) if ms <= 100 => {
                (format!("{ms} ms"), theme.success, theme.success_soft)
            }
            LatencyState::Measured(ms) if ms <= 200 => {
                (format!("{ms} ms"), theme.warning_text, theme.warning_bg)
            }
            LatencyState::Measured(ms) => {
                (format!("{ms} ms"), theme.danger, theme.danger.opacity(0.10))
            }
            LatencyState::Unreachable => {
                ("不可达".into(), theme.danger, theme.danger.opacity(0.10))
            }
        };
        // Small badge text needs a stronger tone than the icon accent colors.
        color.l = if theme.canvas.l > 0.5 {
            color.l.min(0.32)
        } else {
            color.l.max(0.68)
        };
        Some(
            div()
                .id(SharedString::from(format!("host-latency-{}", host.id)))
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap_1()
                .px(px(6.))
                .py(px(3.))
                .rounded_md()
                .bg(background)
                .text_size(crate::ui_typography::size(10.5))
                .line_height(px(14.))
                .text_color(color)
                .child(icons::icon("superlink/gauge.svg", 11., color))
                .child(label)
                .into_any_element(),
        )
    }
}
