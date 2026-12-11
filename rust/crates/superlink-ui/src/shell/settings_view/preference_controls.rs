use super::*;

impl SuperLinkApp {
    pub(super) fn preference_button(
        &self,
        id: &'static str,
        label: &'static str,
        selected: bool,
        enabled: bool,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let action = std::rc::Rc::new(action);
        let click = action.clone();
        div()
            .id(id)
            .h(px(34.))
            .px_3()
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .border_1()
            .border_color(if selected { theme.accent } else { theme.border })
            .bg(if selected {
                theme.accent_soft
            } else {
                theme.surface
            })
            .text_size(crate::ui_typography::size(13.))
            .text_color(if selected { theme.accent } else { theme.text })
            .opacity(if enabled { 1. } else { 0.45 })
            .child(label)
            .when(enabled, |s| {
                s.cursor_pointer()
                    .tab_index(0)
                    .hover(move |s| s.bg(theme.accent_soft))
                    .focus(move |s| s.border_color(theme.accent))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if enabled {
                    click(this, cx);
                }
            }))
            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                if enabled
                    && matches!(event.keystroke.key.as_str(), "enter" | "space")
                    && !event.keystroke.modifiers.platform
                    && !event.keystroke.modifiers.control
                    && !event.keystroke.modifiers.alt
                {
                    action(this, cx);
                    cx.stop_propagation();
                }
            }))
            .into_any_element()
    }
}
