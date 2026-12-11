//! Shared bounded text estimates for query results and editable tables.
pub(crate) const COLUMN_SAMPLE_ROWS: usize = 24;
pub(crate) const COLUMN_WIDTH_MIN: f32 = 64.;
pub(crate) const COLUMN_WIDTH_MAX: f32 = 420.;

/// Visible columns with one neighbouring column on either side for smooth movement.
#[derive(Clone, Debug)]
pub(crate) struct ColumnWindow {
    pub range: std::ops::Range<usize>,
    pub before: f32,
    pub after: f32,
}

impl ColumnWindow {
    pub fn new(widths: &[f32], offset: f32, viewport: f32, index_width: f32) -> Self {
        let mut edges = Vec::with_capacity(widths.len() + 1);
        edges.push(0.);
        for width in widths {
            edges.push(edges.last().copied().unwrap_or(0.) + width);
        }
        let count = widths.len();
        let range = if viewport <= 0. || count == 0 {
            0..count
        } else {
            let left = (offset - index_width).max(0.);
            let right = (offset + viewport - index_width).max(0.);
            let first = edges[1..]
                .partition_point(|edge| *edge <= left)
                .min(count - 1);
            let end = edges[..count]
                .partition_point(|edge| *edge < right)
                .max(first + 1);
            first.saturating_sub(1)..(end + 1).min(count)
        };
        Self {
            before: edges[range.start],
            after: edges[count] - edges[range.end],
            range,
        }
    }
}

pub(crate) fn text_width(text: &str, base_font_px: f32) -> f32 {
    text.chars()
        .take(120)
        .map(|character| {
            if character.is_whitespace() {
                0.34
            } else if character.is_ascii() {
                0.62
            } else if character.is_numeric() {
                0.6
            } else {
                1.0
            }
        })
        .sum::<f32>()
        * f32::from(crate::ui_typography::size(base_font_px))
}

pub(crate) fn suggested_width(
    header: &str,
    values: impl Iterator<Item = String>,
    font_px: f32,
) -> f32 {
    let widest = values
        .take(COLUMN_SAMPLE_ROWS)
        .map(|value| text_width(&value, font_px))
        .fold(text_width(header, font_px), f32::max);
    (widest + 28.).clamp(COLUMN_WIDTH_MIN, COLUMN_WIDTH_MAX)
}

#[cfg(test)]
mod viewport_tests {
    use super::ColumnWindow;

    #[test]
    fn wide_tables_render_only_visible_columns_and_keep_full_scroll_extent() {
        let widths = vec![100.; 40];
        for offset in [0., 60., 750., 3500., 9000.] {
            let window = ColumnWindow::new(&widths, offset, 600., 70.);
            assert!(window.range.len() <= 9);
            assert_eq!(
                window.before + window.range.len() as f32 * 100. + window.after,
                4000.
            );
            assert!(window.range.end <= widths.len());
        }
    }

    #[test]
    fn variable_widths_cover_intersections_and_unmeasured_or_empty_viewports() {
        let widths = [80., 420., 120., 300., 90.];
        let window = ColumnWindow::new(&widths, 600., 240., 70.);
        assert_eq!(window.range, 1..5);
        assert_eq!(window.before, 80.);
        assert_eq!(window.after, 0.);
        assert_eq!(ColumnWindow::new(&widths, 0., 0., 70.).range, 0..5);
        assert_eq!(ColumnWindow::new(&[], 0., 600., 70.).range, 0..0);
    }
}
