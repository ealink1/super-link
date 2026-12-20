use super::*;
use gpui::{Div, Stateful};

pub(in crate::terminal_page) fn button(
    theme: Theme,
    id: &'static str,
    enabled: bool,
    primary: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .h(px(30.))
        .px_2()
        .gap_1()
        .rounded_md()
        .border_1()
        .border_color(if primary { theme.accent } else { theme.border })
        .bg(if primary { theme.accent } else { theme.surface })
        .text_color(if primary { theme.surface } else { theme.text })
        .text_size(crate::ui_typography::size(12.))
        .opacity(if enabled { 1. } else { 0.4 })
        .when(enabled, |d| d.cursor_pointer())
        .hover(move |d| if enabled { d.opacity(0.8) } else { d })
}

pub(in crate::terminal_page) fn input(editor: Entity<SqlEditor>, theme: Theme) -> Div {
    div()
        .flex()
        .items_center()
        .flex_1()
        .min_w(px(0.))
        .h(px(32.))
        .px_2()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface)
        .child(editor)
}

pub(super) fn bytes(value: i64) -> String {
    let value = value.max(0) as f64;
    for (unit, factor) in [("GiB", 1073741824.), ("MiB", 1048576.), ("KiB", 1024.)] {
        if value >= factor {
            return format!("{:.1} {unit}", value / factor);
        }
    }
    format!("{value:.0} B")
}

impl TerminalPage {
    pub(super) fn file_button(
        &self,
        id: &'static str,
        label: &'static str,
        enabled: bool,
        primary: bool,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        button(self.theme, id, enabled, primary)
            .child(label)
            .when(enabled, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| action(this, cx)))
            })
            .into_any_element()
    }
}
