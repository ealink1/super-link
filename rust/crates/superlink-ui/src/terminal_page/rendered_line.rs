use super::*;
use std::ops::Range;

/// Trailing unstyled ASCII spaces occupy cells but need no glyphs. Keep
/// their byte range for mouse hit testing, caret movement and selection.
pub(super) struct RenderedLine {
    pub shaped: ShapedLine,
    pub background: bool,
    pub bytes: usize,
    pub advance: Pixels,
}

impl RenderedLine {
    pub fn x_for_index(&self, index: usize) -> Pixels {
        let index = index.min(self.bytes);
        if index < self.shaped.len() {
            self.shaped.x_for_index(index)
        } else {
            self.shaped.width + self.advance * (index - self.shaped.len()) as f32
        }
    }

    pub fn index_for_x(&self, x: Pixels) -> usize {
        if x < self.shaped.width {
            self.shaped.index_for_x(x).unwrap_or(0)
        } else {
            let cells = ((x - self.shaped.width) / self.advance).floor() as usize;
            self.shaped.len().saturating_add(cells).min(self.bytes)
        }
    }
}

pub(super) fn trim_padding(text: &mut String, runs: &mut Vec<(Range<usize>, crate::vt::Style)>) {
    if let Some((range, style)) = runs.last_mut()
        && *style == crate::vt::Style::default()
    {
        let end = text.trim_end_matches(' ').len().max(range.start);
        text.truncate(end);
        range.end = end;
        if range.start == range.end {
            runs.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_backgrounds_underlines_unicode_and_virtual_columns() {
        let mut screen = Screen::new(16, 3);
        screen.feed(
            &mut vte::Parser::new(),
            "中\x1b[44m  \x1b[0m  \r\n\x1b[4m  \x1b[0m".as_bytes(),
        );
        for (i, expected) in ["中  ", "  ", ""].into_iter().enumerate() {
            let (mut text, mut runs) = screen.row(i);
            trim_padding(&mut text, &mut runs);
            assert_eq!(text, expected);
            assert_eq!(runs.iter().map(|r| r.0.len()).sum::<usize>(), text.len());
        }
        for scale in [1., 1.25, 1.5, 1.75, 2., 2.5, 3.] {
            let line = RenderedLine {
                shaped: ShapedLine::default(),
                bytes: 100,
                advance: px(9.25 * scale),
                background: false,
            };
            for i in 0..100 {
                assert_eq!(
                    line.index_for_x(line.x_for_index(i) + line.advance * 0.5),
                    i
                );
            }
            assert_eq!(line.index_for_x(px(10000.)), 100);
        }
    }
}
