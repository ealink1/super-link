//! GPUI display bounds and pointer coordinates are logical pixels.
use gpui::{Bounds, Pixels, Size, point, px, size};

pub(crate) fn fit(display: Option<Bounds<Pixels>>, result: bool) -> (Bounds<Pixels>, Size<Pixels>) {
    let preferred = if result {
        size(px(960.), px(620.))
    } else {
        size(px(1280.), px(800.))
    };
    let minimum = if result {
        size(px(480.), px(300.))
    } else {
        size(px(760.), px(480.))
    };
    let Some(display) = display else {
        return (Bounds::new(point(px(0.), px(0.)), preferred), minimum);
    };
    let available = size(display.size.width * 0.94, display.size.height * 0.88);
    let initial = preferred.min(&available);
    (
        Bounds::centered_at(display.center(), initial),
        minimum.min(&initial),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fits_scaled_and_negative_origin_displays() {
        for scale in [1., 1.25, 1.5, 2., 2.5] {
            for result in [false, true] {
                let screen = Bounds::new(
                    point(px(-1920.), px(-320.)),
                    size(px(1920. / scale), px(1080. / scale)),
                );
                let (bounds, min) = fit(Some(screen), result);
                assert!(bounds.left() >= screen.left() && bounds.top() >= screen.top());
                assert!(bounds.right() <= screen.right() && bounds.bottom() <= screen.bottom());
                assert!(bounds.size.width >= min.width && bounds.size.height >= min.height);
            }
        }
    }
}
