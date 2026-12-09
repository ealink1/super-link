//! Terminal metrics stay independent of the surrounding interface text style.
use gpui::{Font, FontFeatures, Pixels, font, px};
use std::sync::Arc;

pub(super) const HORIZONTAL_PADDING: f32 = 20.;
pub(super) const VERTICAL_PADDING: f32 = 16.;

pub(super) fn terminal_font() -> Font {
    let family = if cfg!(target_os = "macos") {
        "Menlo"
    } else if cfg!(target_os = "windows") {
        "Consolas"
    } else {
        "monospace"
    };
    let mut font = font(family);
    // Terminal columns depend on individual character advances, including
    // punctuation in commands and tables. Avoid typographic substitutions.
    font.features = FontFeatures(Arc::new(vec![
        ("liga".into(), 0),
        ("calt".into(), 0),
        ("kern".into(), 0),
    ]));
    font
}

pub(super) fn line_height(font_size: f32) -> Pixels {
    px((font_size * 1.4).round().max(font_size + 4.))
}

pub(super) fn row_at(y: Pixels, height: Pixels, rows: usize) -> usize {
    let row = (y / height.max(px(1.))).floor().max(0.) as usize;
    row.min(rows.saturating_sub(1))
}

/// The caret is centered on the glyph rather than filling the line leading.
pub(super) fn caret_metrics(font_size: Pixels, line_height: Pixels) -> (Pixels, Pixels) {
    let height = (font_size + px(2.)).min(line_height);
    (((line_height - height) / 2.).floor(), height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_testing_uses_painted_rows_even_when_viewport_has_a_remainder() {
        // 698px contains 34 rows of 20px and 18px of unused space. Dividing the
        // viewport by the number of rows incorrectly selects row 32 here.
        assert_eq!(row_at(px(660.5), px(20.), 34), 33);
        assert_eq!(row_at(px(19.9), px(20.), 34), 0);
        assert_eq!(row_at(px(20.), px(20.), 34), 1);
        assert_eq!(row_at(px(-8.), px(20.), 34), 0);
        assert_eq!(row_at(px(697.), px(20.), 34), 33);
    }

    #[test]
    fn caret_and_rows_stay_on_whole_pixels_across_supported_font_sizes() {
        for size in 10..=24 {
            let line = line_height(size as f32);
            let (top, height) = caret_metrics(px(size as f32), line);
            assert!(line >= px(size as f32 + 4.));
            assert!(top >= px(0.));
            assert!(top + height <= line);
            assert_eq!(f32::from(line).fract(), 0.);
            assert_eq!(f32::from(top).fract(), 0.);
        }
    }
}
