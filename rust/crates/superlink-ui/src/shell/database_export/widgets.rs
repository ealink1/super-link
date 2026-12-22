use super::*;

pub(super) const CONTROL_RADIUS: f32 = 7.;
pub(super) fn text(value: impl Into<SharedString>, size: f32, color: gpui::Hsla) -> AnyElement {
    div()
        .text_size(crate::ui_typography::size(size))
        .text_color(color)
        .child(value.into())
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
        Mode::Structure => "仅结构",
        Mode::Data => "仅数据",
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
        let primary = matches!(id, "export-start" | "script-run");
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
            .when(id == "script-run", |s| {
                s.gap_2()
                    .child(icons::icon("superlink/play.svg", 13., theme.surface))
            })
            .when(id == "export-start", |s| {
                s.gap_2()
                    .child(icons::icon("shell/file-code.svg", 15., theme.surface))
            })
            .when(id == "export-history", |s| {
                s.gap_2()
                    .child(icons::icon("superlink/history.svg", 15., theme.muted))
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

pub(super) fn bold(label: impl Into<SharedString>, size: f32, t: Theme) -> AnyElement {
    div()
        .min_w(px(0.))
        .truncate()
        .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
        .text_size(crate::ui_typography::size(size))
        .text_color(t.text)
        .child(label.into())
        .into_any_element()
}

pub(super) fn size_label(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else {
        crate::shell::table_counts::format_bytes(bytes).unwrap_or_default()
    }
}

pub(super) fn transfer_header(
    title: &'static str,
    connection: String,
    target: String,
    t: Theme,
) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .px_5()
        .py_4()
        .flex_shrink_0()
        .border_b_1()
        .border_color(t.border)
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(40.))
                .flex_shrink_0()
                .bg(t.accent_soft)
                .rounded(px(10.))
                .child(icons::icon("superlink/database.svg", 21., t.accent)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap_1()
                .child(bold(title, 17., t))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_size(crate::ui_typography::size(12.))
                        .text_color(t.muted)
                        .child(div().min_w(px(0.)).truncate().child(connection))
                        .child(icons::icon("shell/chevron-right.svg", 13., t.muted))
                        .child(
                            div()
                                .min_w(px(0.))
                                .truncate()
                                .text_color(t.text)
                                .child(target),
                        ),
                ),
        )
}

impl SuperLinkApp {
    pub(super) fn transfer_choices(
        &self,
        id: &'static str,
        label: &'static str,
        choices: &[&'static str],
        current: usize,
        apply: impl Fn(&mut Self, usize, &mut Context<Self>) + Copy + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let mut group = div()
            .flex()
            .items_center()
            .gap_1()
            .p(px(3.))
            .rounded(px(8.))
            .bg(t.canvas)
            .border_1()
            .border_color(t.border)
            .w(px(if choices.len() > 3 {
                424.
            } else if id == "export-mode" {
                336.
            } else {
                296.
            }))
            .max_w(gpui::relative(1.));
        for (index, &choice) in choices.iter().enumerate() {
            let selected = current == index;
            let color = if id == "script-gtid" && index == 2 {
                t.danger
            } else {
                t.accent
            };
            group = group.child(
                div()
                    .id((id, index))
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .h(px(29.))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .when(selected, |s| {
                        s.bg(t.surface)
                            .shadow_sm()
                            .border_color(t.border.opacity(0.55))
                            .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                    })
                    .when(!selected, |s| s.hover(move |s| s.bg(t.hover)))
                    .child(text(choice, 12., if selected { color } else { t.muted }))
                    .when(!self.database_export.busy(), |s| {
                        s.tab_index(0)
                            .cursor_pointer()
                            .focus(move |s| s.border_color(color))
                            .on_click(cx.listener(move |this, _, _, cx| apply(this, index, cx)))
                            .on_key_down(cx.listener(move |this, e: &gpui::KeyDownEvent, _, cx| {
                                if activation(e) {
                                    apply(this, index, cx);
                                    cx.stop_propagation();
                                }
                            }))
                    }),
            );
        }
        div()
            .flex()
            .w_full()
            .items_center()
            .justify_between()
            .flex_wrap()
            .gap_2()
            .child(text(label, 13., t.text))
            .child(group)
            .into_any_element()
    }
}
