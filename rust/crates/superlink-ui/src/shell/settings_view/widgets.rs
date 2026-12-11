use super::*;

impl SuperLinkApp {
    /// Panel shell shared by every section so paddings and borders match.
    pub(in crate::shell) fn settings_panel(
        &self,
        title: &'static str,
        body: AnyElement,
    ) -> AnyElement {
        let theme = self.theme;
        self.settings_surface(
            div()
                .id(title)
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    div()
                        .text_size(crate::ui_typography::size(14.))
                        .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                        .text_color(theme.text)
                        .child(title),
                )
                .child(div().min_w(px(0.)).child(body))
                .into_any_element(),
        )
    }

    pub(in crate::shell) fn settings_surface(&self, body: AnyElement) -> AnyElement {
        let theme = self.theme;
        div()
            .w_full()
            .max_w(px(880.))
            .min_w(px(0.))
            .flex_shrink_0()
            .p_5()
            .rounded_lg()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border.opacity(0.75))
            .child(body)
            .into_any_element()
    }

    pub(in crate::shell) fn settings_label(&self, text: impl Into<SharedString>) -> AnyElement {
        let theme = self.theme;
        div()
            .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
            .text_color(theme.muted)
            .line_height(px(20.))
            .child(text.into())
            .into_any_element()
    }

    pub(in crate::shell) fn settings_action(
        &self,
        id: &'static str,
        label: &'static str,
        primary: bool,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .h(px(34.))
            .flex_shrink_0()
            .px_4()
            .rounded_md()
            .cursor_pointer()
            .border_1()
            .border_color(if primary { theme.accent } else { theme.border })
            .bg(if primary { theme.accent } else { theme.surface })
            .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
            .text_color(if primary { theme.surface } else { theme.text })
            .hover(move |style| {
                if primary {
                    style.opacity(0.88)
                } else {
                    style.bg(theme.accent_soft)
                }
            })
            .child(label)
            .on_click(cx.listener(move |this, _, window, cx| action(this, window, cx)))
            .into_any_element()
    }

    pub(super) fn settings_info_row(
        &self,
        label: impl Into<SharedString>,
        value: impl Into<SharedString>,
    ) -> AnyElement {
        let theme = self.theme;
        let label = label.into();
        div()
            .flex()
            .items_start()
            .gap_4()
            .py_2()
            .border_b_1()
            .border_color(theme.border.opacity(0.45))
            .text_size(crate::ui_typography::size(12.))
            .line_height(px(18.))
            .child(
                div()
                    .w(px(112.))
                    .flex_shrink_0()
                    .text_color(theme.muted)
                    .child(label.clone()),
            )
            .child(
                div()
                    .id(label)
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_x_scroll()
                    .text_color(theme.text)
                    .child(div().whitespace_nowrap().child(value.into())),
            )
            .into_any_element()
    }

    pub(super) fn settings_copy_row(
        &self,
        label: &'static str,
        value: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(self.settings_info_row(label, value.clone())),
            )
            .child(self.settings_action(
                "copy-settings-data-directory",
                "复制路径",
                false,
                move |this, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(value.clone()));
                    this.notice = Some("工作区路径已复制".into());
                    cx.notify();
                },
                cx,
            ))
            .text_color(theme.text)
            .into_any_element()
    }
}
