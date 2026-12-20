//! UI-thread typography snapshot. Pixel layout stays unchanged; authored text
//! sizes and emphasis weights scale from the same 13pt / 400 baseline.
use gpui::{FontWeight, Pixels, px};
use std::cell::Cell;
use superlink_app::settings::{
    DEFAULT_UI_FONT_SIZE, DEFAULT_UI_FONT_WEIGHT, MAX_UI_FONT_SIZE, MAX_UI_FONT_WEIGHT,
    MIN_UI_FONT_SIZE, MIN_UI_FONT_WEIGHT,
};

#[derive(Clone, Copy)]
struct Preferences {
    size: u32,
    weight: u32,
}

thread_local! {
    // All SuperLink views render on the GPUI thread. Refreshing a preference
    // invalidates the window so cached child views rebuild from this snapshot.
    static DENSITY: Cell<i64> = const { Cell::new(0) };
    static PREFERENCES: Cell<Preferences> = const { Cell::new(Preferences {
        size: DEFAULT_UI_FONT_SIZE, weight: DEFAULT_UI_FONT_WEIGHT,
    }) };
}

pub(crate) fn set_preferences(size: u32, weight: u32) {
    PREFERENCES.set(Preferences {
        size: size.clamp(MIN_UI_FONT_SIZE, MAX_UI_FONT_SIZE),
        weight: weight.clamp(MIN_UI_FONT_WEIGHT, MAX_UI_FONT_WEIGHT),
    });
}

pub(crate) fn set_density(value: i64) {
    DENSITY.set(value.clamp(-1, 1));
}
pub(crate) fn row_height(base: f32) -> f32 {
    (base + DENSITY.get() as f32 * 4.).max(PREFERENCES.get().size as f32 + 10.)
}

pub(crate) fn size(base: f32) -> Pixels {
    px(base * PREFERENCES.get().size as f32 / DEFAULT_UI_FONT_SIZE as f32)
}

pub(crate) fn weight(base: FontWeight) -> FontWeight {
    FontWeight(
        (base.0 + PREFERENCES.get().weight as f32 - DEFAULT_UI_FONT_WEIGHT as f32)
            .clamp(100., 900.),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn density_respects_the_minimum_text_height() {
        let old = DENSITY.get();
        set_density(-1);
        assert_eq!(row_height(30.), 26.);
        set_density(0);
        assert_eq!(row_height(30.), 30.);
        set_density(10);
        assert_eq!(row_height(30.), 34.);
        set_density(old);
    }

    #[test]
    fn preferences_scale_text_and_keep_emphasis_relative_to_body() {
        let original = PREFERENCES.get();
        set_preferences(13, 400);
        assert_eq!(size(13.), px(13.));
        assert_eq!(size(22.), px(22.));
        assert_eq!(weight(FontWeight::NORMAL), FontWeight::NORMAL);
        set_preferences(16, 500);
        assert_eq!(size(13.), px(16.));
        assert!(size(22.) > size(13.));
        assert_eq!(weight(FontWeight::NORMAL), FontWeight::MEDIUM);
        assert_eq!(weight(FontWeight::SEMIBOLD), FontWeight::BOLD);
        set_preferences(u32::MAX, u32::MAX);
        assert_eq!(size(13.), px(MAX_UI_FONT_SIZE as f32));
        assert_eq!(weight(FontWeight::BLACK), FontWeight(900.));
        PREFERENCES.set(original);
    }
}
