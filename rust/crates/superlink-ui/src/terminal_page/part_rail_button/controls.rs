use super::*;

#[derive(Clone, Copy)]
enum ControlStyle {
    Normal,
    Selected,
    Primary,
}

pub(super) fn host_page_control(theme: Theme, id: &'static str, selected: bool) -> Stateful<Div> {
    control(
        theme,
        id,
        if selected {
            ControlStyle::Selected
        } else {
            ControlStyle::Normal
        },
    )
}

fn control(theme: Theme, id: &'static str, style: ControlStyle) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .h(px(34.))
        .rounded_md()
        .border_1()
        .border_color(match style {
            ControlStyle::Primary => theme.accent,
            _ => theme.border,
        })
        .cursor_pointer()
        .text_size(crate::ui_typography::size(12.))
        .text_color(match style {
            ControlStyle::Normal => theme.text,
            ControlStyle::Selected => theme.accent,
            ControlStyle::Primary => theme.surface,
        })
        .bg(match style {
            ControlStyle::Normal => theme.surface,
            ControlStyle::Selected => theme.accent_soft,
            ControlStyle::Primary => theme.accent,
        })
        // GPUI asserts on a second hover() call, even before the element paints.
        .hover(move |s| match style {
            ControlStyle::Primary => s.opacity(0.88),
            _ => s.bg(theme.accent_soft),
        })
}

pub(super) fn new_host_control(theme: Theme) -> Stateful<Div> {
    control(theme, "new-host", ControlStyle::Primary)
        .px_4()
        .gap_2()
        .child(icons::icon("shell/plus.svg", 14., theme.surface))
        .child("新建主机")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_host_button_builds_in_both_themes() {
        for theme in [Theme::light(), Theme::dark()] {
            let _button = new_host_control(theme);
        }
    }

    #[test]
    fn selected_and_normal_host_controls_build_in_both_themes() {
        for theme in [Theme::light(), Theme::dark()] {
            for selected in [false, true] {
                let _button = host_page_control(theme, "control", selected);
            }
        }
    }
}
