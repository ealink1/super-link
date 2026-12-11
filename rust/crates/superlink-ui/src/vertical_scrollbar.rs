use crate::theme::Theme;
use gpui::{
    AnyElement, Bounds, DispatchPhase, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, ScrollHandle, div, point, prelude::*, px, size,
};
use std::{cell::Cell, rc::Rc};

const INSET: f32 = 4.;
const BAR_WIDTH: f32 = 5.;
const MIN_THUMB_HEIGHT: f32 = 20.;
const MAX_THUMB_HEIGHT: f32 = 68.;

#[derive(Clone, Copy)]
struct Drag {
    origin: Pixels,
    offset: f32,
    max: f32,
    travel: f32,
}

#[derive(Default)]
pub(crate) struct VerticalScrollbar {
    pub handle: ScrollHandle,
    drag: Rc<Cell<Option<Drag>>>,
}

struct Geometry {
    thumb: f32,
    top: f32,
    max: f32,
    travel: f32,
}

impl Geometry {
    fn measure(handle: &ScrollHandle, track: f32) -> Option<Self> {
        let max = f32::from(handle.max_offset().height);
        let viewport = f32::from(handle.bounds().size.height);
        if max <= 0. || viewport <= 0. || track <= 0. {
            return None;
        }
        let thumb = (track * viewport / (viewport + max))
            .clamp(MIN_THUMB_HEIGHT, MAX_THUMB_HEIGHT)
            .min(track);
        let travel = track - thumb;
        let offset = -f32::from(handle.offset().y);
        Some(Self {
            thumb,
            top: offset.clamp(0., max) / max * travel,
            max,
            travel,
        })
    }
}

impl VerticalScrollbar {
    pub fn render(&self, id: &'static str, theme: Theme) -> AnyElement {
        let press = self.handle.clone();
        let paint = self.handle.clone();
        let pressed_drag = self.drag.clone();
        let paint_drag = self.drag.clone();
        div()
            .id(id)
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(4.))
            .w(px(9.))
            .on_mouse_down(
                MouseButton::Left,
                move |event: &MouseDownEvent, window, cx| {
                    let bounds = press.bounds();
                    let height = f32::from(bounds.size.height) - INSET * 2.;
                    let Some(g) = Geometry::measure(&press, height).filter(|g| g.travel > 0.)
                    else {
                        return;
                    };
                    let y = f32::from(event.position.y - bounds.top()) - INSET;
                    let offset = if y >= g.top && y <= g.top + g.thumb {
                        (-f32::from(press.offset().y)).clamp(0., g.max)
                    } else {
                        ((y - g.thumb / 2.) / g.travel).clamp(0., 1.) * g.max
                    };
                    press.set_offset(point(press.offset().x, px(-offset)));
                    pressed_drag.set(Some(Drag {
                        origin: event.position.y,
                        offset,
                        max: g.max,
                        travel: g.travel,
                    }));
                    cx.stop_propagation();
                    window.refresh();
                },
            )
            .child(
                gpui::canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let height = f32::from(bounds.size.height) - INSET * 2.;
                        let Some(g) = Geometry::measure(&paint, height) else {
                            paint_drag.set(None);
                            return;
                        };
                        let origin =
                            point(bounds.right() - px(BAR_WIDTH), bounds.top() + px(INSET));
                        let mut track = gpui::fill(
                            Bounds::new(origin, size(px(BAR_WIDTH), px(height))),
                            theme.border.opacity(0.45),
                        );
                        track.corner_radii = px(BAR_WIDTH / 2.).into();
                        window.paint_quad(track);
                        let thumb_origin = point(origin.x, origin.y + px(g.top));
                        let mut thumb = gpui::fill(
                            Bounds::new(thumb_origin, size(px(BAR_WIDTH), px(g.thumb))),
                            theme.muted.opacity(if paint_drag.get().is_some() {
                                0.85
                            } else {
                                0.65
                            }),
                        );
                        thumb.corner_radii = px(BAR_WIDTH / 2.).into();
                        window.paint_quad(thumb);

                        let motion = paint_drag.clone();
                        let handle = paint.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase != DispatchPhase::Capture {
                                return;
                            }
                            let Some(drag) = motion.get() else {
                                return;
                            };
                            if event.pressed_button != Some(MouseButton::Left) {
                                motion.set(None);
                            } else {
                                let offset = (drag.offset
                                    + f32::from(event.position.y - drag.origin) * drag.max
                                        / drag.travel)
                                    .clamp(0., drag.max);
                                handle.set_offset(point(handle.offset().x, px(-offset)));
                                cx.stop_propagation();
                            }
                            window.refresh();
                        });
                        let released = paint_drag.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, _| {
                            if phase == DispatchPhase::Capture
                                && event.button == MouseButton::Left
                                && released.take().is_some()
                            {
                                window.refresh();
                            }
                        });
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }
}
