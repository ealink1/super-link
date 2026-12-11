use super::*;

pub(super) const FRAME_RADIUS: f32 = 8.;
pub(super) const CONTROL_RADIUS: f32 = 6.;
// Child backgrounds touching the 1px frame must follow its inner edge.
pub(super) const INNER_FRAME_RADIUS: f32 = FRAME_RADIUS - 1.;

pub(super) fn text(value: impl Into<SharedString>, size: f32, color: gpui::Hsla) -> AnyElement {
    div()
        .text_size(crate::ui_typography::size(size))
        .text_color(color)
        .child(value.into())
        .into_any_element()
}
pub(super) fn section(title: &'static str, body: AnyElement, theme: Theme) -> AnyElement {
    div()
        .w_full()
        .min_w(px(0.))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap_4()
        .p_5()
        .rounded(px(FRAME_RADIUS))
        .border_1()
        .border_color(theme.border.opacity(0.65))
        .bg(theme.surface)
        .child(
            div()
                .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                .child(text(title, 14., theme.text)),
        )
        .child(div().w_full().min_w(px(0.)).child(body))
        .into_any_element()
}
pub(super) fn format_name(format: Format) -> &'static str {
    match format {
        Format::Xlsx => "Excel (XLSX)",
        Format::InsertSql => "SQL 文件",
        _ => format.name(),
    }
}
pub(super) fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Structure => "仅表结构",
        Mode::StructureAndData => "结构和数据",
    }
}
pub(super) fn detail(
    label: &'static str,
    value: impl Into<SharedString>,
    theme: Theme,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .min_w(px(110.))
        .flex_1()
        .child(text(label, 11., theme.muted))
        .child(text(value, 13., theme.text))
        .into_any_element()
}
impl SuperLinkApp {
    pub(super) fn export_action(
        &self,
        id: &'static str,
        label: &'static str,
        enabled: bool,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let action = std::rc::Rc::new(action);
        let click = action.clone();
        let primary = id == "export-start";
        div()
            .id(id)
            .h(px(34.))
            .px_4()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .rounded(px(CONTROL_RADIUS))
            .border_1()
            .border_color(if primary { theme.accent } else { theme.border })
            .bg(if primary { theme.accent } else { theme.surface })
            .text_size(crate::ui_typography::size(13.))
            .text_color(if primary { theme.surface } else { theme.text })
            .opacity(if enabled { 1. } else { 0.5 })
            .when(enabled, |s| {
                s.cursor_pointer().hover(move |s| {
                    if primary {
                        s.opacity(0.88)
                    } else {
                        s.bg(theme.accent_soft)
                    }
                })
            })
            .when(primary, |s| {
                s.w_full().h(px(38.)).gap_2().child(icons::icon(
                    "shell/file-code.svg",
                    15.,
                    theme.surface,
                ))
            })
            .child(label)
            .when(enabled, |s| {
                s.tab_index(0).focus(move |s| {
                    if primary {
                        s.border_color(theme.text)
                    } else {
                        s.bg(theme.accent_soft).text_color(theme.accent)
                    }
                })
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                if enabled {
                    click(this, window, cx);
                }
            }))
            .on_key_down(
                cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                    if enabled && activation(event) {
                        action(this, window, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .into_any_element()
    }
}

pub(super) fn activation(event: &gpui::KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_str(), "enter" | "space")
        && !event.keystroke.modifiers.platform
        && !event.keystroke.modifiers.control
        && !event.keystroke.modifiers.alt
}

pub(super) fn config_row(
    label: &'static str,
    value: impl Into<SharedString>,
    theme: Theme,
) -> AnyElement {
    div()
        .w_full()
        .flex()
        .items_start()
        .gap_3()
        .child(
            div()
                .w(px(48.))
                .flex_shrink_0()
                .child(text(label, 12., theme.muted)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .child(text(value, 12., theme.text)),
        )
        .into_any_element()
}
pub(super) fn config_section(title: &'static str, body: AnyElement, theme: Theme) -> AnyElement {
    div()
        .w_full()
        .min_w(px(0.))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap_3()
        .pb_4()
        .border_b_1()
        .border_color(theme.border.opacity(0.55))
        .child(
            div()
                .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                .child(text(title, 13., theme.text)),
        )
        .child(div().w_full().min_w(px(0.)).child(body))
        .into_any_element()
}
