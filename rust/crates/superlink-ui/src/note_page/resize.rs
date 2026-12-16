use super::*;
use gpui::{CursorStyle, MouseButton, MouseMoveEvent, Pixels};

#[derive(Clone, Copy)]
pub(super) enum Drag {
    Sidebar { origin: Pixels, width: f32 },
    Groups { origin: Pixels, height: f32 },
}

impl NotePage {
    pub(super) fn pane_sizes(&self, window: &Window) -> (f32, f32) {
        let size = window.viewport_size();
        let max_width = (f32::from(size.width) - 280.).clamp(200., 480.);
        let max_height = (f32::from(size.height) - 300.).max(navigation::GROUP_ROW_HEIGHT);
        let default_rows = (self.notebook.groups.len() + 2).min(4) as f32;
        let default_height = default_rows * navigation::GROUP_ROW_HEIGHT
            + (default_rows - 1.) * navigation::GROUP_ROW_GAP;
        (
            self.sidebar_width.clamp(200., max_width),
            self.group_list_height
                .unwrap_or(default_height)
                .clamp(navigation::GROUP_ROW_HEIGHT, max_height),
        )
    }

    pub(super) fn resize_note_panes(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.pressed_button != Some(MouseButton::Left) {
            if self.resize_drag.take().is_some() {
                cx.notify();
            }
            return;
        }
        match self.resize_drag {
            Some(Drag::Sidebar { origin, width }) => {
                self.sidebar_width = width + f32::from(event.position.x - origin);
                self.sidebar_width = self.pane_sizes(window).0;
            }
            Some(Drag::Groups { origin, height }) => {
                self.group_list_height = Some(height + f32::from(event.position.y - origin));
                self.group_list_height = Some(self.pane_sizes(window).1);
            }
            None => return,
        }
        cx.notify();
    }

    pub(super) fn sidebar_resize_handle(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let accent = self.theme.accent;
        div()
            .id("note-sidebar-resize")
            .absolute()
            .left(px(width - 4.))
            .top_0()
            .bottom_0()
            .w(px(8.))
            .cursor(CursorStyle::ResizeLeftRight)
            .hover(move |grip| grip.bg(accent.opacity(0.16)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.resize_drag = Some(Drag::Sidebar {
                        origin: event.position.x,
                        width,
                    });
                }),
            )
            .into_any_element()
    }

    pub(super) fn group_resize_handle(&self, height: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        div()
            .id("note-groups-resize")
            .h(px(10.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::ResizeUpDown)
            .child(
                div()
                    .w(px(32.))
                    .h(px(3.))
                    .rounded_full()
                    .bg(theme.border)
                    .hover(move |grip| grip.bg(theme.accent.opacity(0.45))),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.resize_drag = Some(Drag::Groups {
                        origin: event.position.y,
                        height,
                    });
                }),
            )
            .into_any_element()
    }
}
