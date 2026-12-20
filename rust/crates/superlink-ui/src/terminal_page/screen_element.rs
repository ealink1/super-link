use super::*;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct LineKey {
    revision: u64,
    offset: usize,
    theme: Theme,
    size: Pixels,
    scale: f32,
}

impl LineKey {
    fn same_style(self, other: Self) -> bool {
        self.size == other.size && self.scale == other.scale && self.theme == other.theme
    }

    fn new(screen: &Screen, offset: usize, theme: Theme, size: Pixels, scale: f32) -> Self {
        Self {
            revision: screen.revision(),
            offset,
            theme,
            size,
            scale,
        }
    }
}

pub(super) struct ScreenElement {
    pub(super) page: Entity<TerminalPage>,
    pub(super) rows: usize,
    pub(super) scroll_offset: usize,
    pub(super) focused: bool,
    /// 侧栏动画期间保持屏幕尺寸不变，动画结束再重排一次。
    pub(super) hold_size: bool,
}

pub(super) struct Prepaint {
    #[cfg(feature = "shell-bench")]
    started: Instant,
    #[cfg(feature = "shell-bench")]
    shaped: usize,
    selection: Vec<PaintQuad>,
    lines: Rc<Vec<Rc<RenderedLine>>>,
    cursor: Option<PaintQuad>,
}

impl IntoElement for ScreenElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for ScreenElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        #[cfg(feature = "shell-bench")]
        let started = Instant::now();
        #[cfg(feature = "shell-bench")]
        let mut shaped_count = 0;
        let style = window.text_style();
        let font = typography::terminal_font();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let cell_width = window
            .text_system()
            .shape_line(
                "M".into(),
                font_size,
                &[TextRun {
                    len: 1,
                    font: font.clone(),
                    color: rgb(0xffffff).into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }],
                None,
            )
            .width;
        let cols = (bounds.size.width / cell_width.max(px(1.0)))
            .floor()
            .clamp(2.0, 500.0) as usize;
        let rows = (bounds.size.height / window.line_height())
            .floor()
            .clamp(2.0, 200.0) as usize;
        let hold_size = self.hold_size;
        self.page.update(cx, |page, _| {
            page.screen_bounds = Some(bounds);
            page.screen_cell_width = f32::from(cell_width.max(px(1.0)));
            page.screen_line_height = window.line_height();
            if hold_size || (page.screen.cols() == cols && page.screen.rows() == rows) {
                return;
            }
            if page.screen.cols() != cols {
                // A width change may move both ends onto different logical lines.
                page.selection = None;
                page.selecting_text = false;
            }
            page.screen.resize(cols, rows);
            page.scroll_offset = page.scroll_offset.min(page.screen.scrollback_len());
            if let Some(queue) = &page.write_queue {
                queue.resize(cols as u16, rows as u16);
            }
        });
        let theme = self.page.read(cx).theme;
        // 动画期间沿用旧几何，否则整块 scrollback 每帧都要重排一次。
        let rows = if self.hold_size {
            self.page.read(cx).screen.rows()
        } else {
            rows
        };
        self.rows = rows;
        let page = self.page.read(cx);
        let screen = &page.screen;
        let key = LineKey::new(
            screen,
            self.scroll_offset,
            theme,
            font_size,
            window.scale_factor(),
        );
        let cached = page.line_key == Some(key);
        let mut row_index = std::collections::HashMap::new();
        let lines = if cached {
            page.screen_lines.clone()
        } else {
            let reuse = page.line_key.is_some_and(|old| old.same_style(key));
            row_index.reserve(self.rows);
            let mut lines = Vec::with_capacity(self.rows);
            for row in 0..self.rows {
                let stamp = screen.row_stamp(row, self.scroll_offset);
                row_index.insert(stamp, row);
                if reuse && let Some(&index) = page.row_index.get(&stamp) {
                    lines.push(page.screen_lines[index].clone());
                    continue;
                }
                let (mut text, mut runs) = screen.visible_row(row, self.scroll_offset);
                let bytes = text.len();
                #[cfg(feature = "shell-bench")]
                let optimize = !page.benchmark_baseline;
                #[cfg(not(feature = "shell-bench"))]
                let optimize = true;
                if optimize {
                    rendered_line::trim_padding(&mut text, &mut runs);
                }
                let runs: Vec<TextRun> = runs
                    .into_iter()
                    .map(|(range, cell)| {
                        let mut font = font.clone();
                        if cell.bold {
                            font.weight = gpui::FontWeight::BOLD;
                        }
                        if cell.italic {
                            font.style = gpui::FontStyle::Italic;
                        }
                        let foreground = if cell.fg == Color::Default {
                            theme.text
                        } else {
                            cell_color(cell.fg)
                        };
                        let background = if cell.bg == Color::Default {
                            theme.surface
                        } else {
                            cell_color(cell.bg)
                        };
                        TextRun {
                            len: range.len(),
                            font,
                            color: visible_ink(
                                if cell.reverse { background } else { foreground },
                                if cell.reverse { foreground } else { background },
                                theme,
                            ),
                            background_color: if cell.reverse {
                                Some(foreground)
                            } else {
                                (cell.bg != Color::Default).then_some(background)
                            },
                            underline: cell.underline.then_some(gpui::UnderlineStyle {
                                thickness: px(1.),
                                color: None,
                                wavy: false,
                            }),
                            strikethrough: None,
                        }
                    })
                    .collect();
                #[cfg(feature = "shell-bench")]
                {
                    shaped_count += 1;
                }
                let shaped = window.text_system().shape_line(
                    SharedString::from(text),
                    font_size,
                    &runs,
                    None,
                );
                let background = !optimize || runs.iter().any(|run| run.background_color.is_some());
                lines.push(Rc::new(RenderedLine {
                    shaped,
                    background,
                    bytes,
                    advance: cell_width.max(px(1.)),
                }));
            }
            Rc::new(lines)
        };
        // A caret blink or a selection change needs fresh overlays only.
        let mut cursor = None;
        if self.focused
            && page.focus.is_focused(window)
            && self.scroll_offset == 0
            && screen.cursor_visible()
            && page.cursor_blink.visible(true)
        {
            let (row, col) = screen.cursor();
            if let Some(line) = lines.get(row) {
                let x = line.x_for_index(byte_index(screen, row, col));
                let (top, height) = typography::caret_metrics(font_size, window.line_height());
                cursor = Some(fill(
                    Bounds::new(
                        point(
                            bounds.left() + x,
                            bounds.top() + window.line_height() * row as f32 + top,
                        ),
                        size(px(2.), height),
                    ),
                    theme.accent,
                ));
            }
        }
        let selection = self
            .page
            .read(cx)
            .selection_quads(&lines, bounds, window.line_height());
        if !cached {
            self.page.update(cx, |page, _| {
                page.row_index = row_index;
                page.line_key = Some(key);
                page.screen_lines = lines.clone();
            });
        }
        Prepaint {
            #[cfg(feature = "shell-bench")]
            started,
            #[cfg(feature = "shell-bench")]
            shaped: shaped_count,
            lines,
            cursor,
            selection,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.page.read(cx).focus.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.page.clone()),
            cx,
        );
        let line_height = window.line_height();
        for (row, line) in prepaint.lines.iter().enumerate() {
            let origin = point(bounds.left(), bounds.top() + line_height * row as f32);
            if line.background {
                let _ = line
                    .shaped
                    .paint_background(origin, line_height, window, cx);
            }
        }
        for quad in prepaint.selection.drain(..) {
            window.paint_quad(quad);
        }
        for (row, line) in prepaint.lines.iter().enumerate() {
            let origin = point(bounds.left(), bounds.top() + line_height * row as f32);
            if !line.shaped.text.is_empty() {
                let _ = line.shaped.paint(origin, line_height, window, cx);
            }
        }
        if let Some(cursor) = prepaint.cursor.take() {
            window.paint_quad(cursor);
        }
        #[cfg(feature = "shell-bench")]
        self.page.update(cx, |page, _| {
            if page.paint_sample.is_none() {
                page.paint_sample = Some((prepaint.started.elapsed(), prepaint.shaped));
            }
        });
    }
}

fn byte_index(screen: &Screen, row: usize, col: usize) -> usize {
    screen.byte_index(row, col)
}

fn cell_color(color: Color) -> gpui::Hsla {
    match color {
        Color::Default => rgb(0xd0d7de).into(),
        Color::Indexed(index) => rgb(palette(index)).into(),
        Color::Rgb(r, g, b) => rgb(((r as u32) << 16) | ((g as u32) << 8) | b as u32).into(),
    }
}

fn palette(index: u8) -> u32 {
    const ANSI: [u32; 16] = [
        0x1b1f23, 0xe06c75, 0x98c379, 0xd19a66, 0x61afef, 0xc678dd, 0x56b6c2, 0xabb2bf, 0x5c6370,
        0xe06c75, 0x98c379, 0xd19a66, 0x61afef, 0xc678dd, 0x56b6c2, 0xffffff,
    ];
    if index < 16 {
        return ANSI[index as usize];
    }
    if index >= 232 {
        let level = 8 + (index as u32 - 232) * 10;
        return (level << 16) | (level << 8) | level;
    }
    let index = index as u32 - 16;
    let steps = [0u32, 95, 135, 175, 215, 255];
    let r = steps[(index / 36) as usize];
    let g = steps[((index % 36) / 6) as usize];
    let b = steps[(index % 6) as usize];
    (r << 16) | (g << 8) | b
}

fn luminance(color: gpui::Hsla) -> f32 {
    let rgb = color.to_rgb();
    let linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgb.r) + 0.7152 * linear(rgb.g) + 0.0722 * linear(rgb.b)
}
fn contrast(a: gpui::Hsla, b: gpui::Hsla) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
fn visible_ink(ink: gpui::Hsla, background: gpui::Hsla, theme: Theme) -> gpui::Hsla {
    // Fyne adjusts ANSI ink only in day mode, preserving its hue and saturation.
    if theme.canvas.l < 0.5 || contrast(ink, background) >= 4.5 {
        return ink;
    }
    let target = if luminance(background) > 0.18 { 0. } else { 1. };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..24 {
        let fraction = (low + high) / 2.;
        let candidate = gpui::Hsla {
            l: ink.l + (target - ink.l) * fraction,
            ..ink
        };
        if contrast(candidate, background) >= 4.6 {
            high = fraction;
        } else {
            low = fraction;
        }
    }
    gpui::Hsla {
        l: ink.l + (target - ink.l) * high,
        ..ink
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compare_idle_redraws_and_invalidation() {
        let mut screen = Screen::new(120, 60);
        let mut parser = vte::Parser::new();
        screen.feed(
            &mut parser,
            &b"\x1b[32mstatus\x1b[0m 1234567890\r\n".repeat(60),
        );
        let key = |s: &Screen| LineKey::new(s, 0, Theme::light(), px(14.), 2.);
        let run = |cache: bool| {
            let mut previous = None;
            let mut calls = 0;
            let start = Instant::now();
            for _ in 0..100 {
                let current = key(&screen);
                if !cache || previous != Some(current) {
                    for row in 0..screen.rows() {
                        std::hint::black_box(screen.visible_row(row, 0));
                        calls += 1;
                    }
                    previous = Some(current);
                }
            }
            eprintln!(
                "idle cache={cache} prepared={calls} elapsed={:?}",
                start.elapsed()
            );
            calls
        };
        assert_eq!(run(false), 6000);
        assert_eq!(run(true), 60);
        let last = key(&screen);
        assert!(last != LineKey { offset: 1, ..last });
        assert!(
            last != LineKey {
                theme: Theme::dark(),
                ..last
            }
        );
        assert!(
            last != LineKey {
                size: px(16.),
                ..last
            }
        );
        assert!(last != LineKey { scale: 1., ..last });
        screen.feed(&mut parser, b"!");
        assert!(last != key(&screen));
        let last = key(&screen);
        screen.resize(100, 40);
        assert!(last != key(&screen));
    }

    #[test]
    fn monitor_scale_changes_never_reuse_incompatible_layouts() {
        let screen = Screen::new(80, 24);
        for (a, b) in [(1., 1.25), (1.25, 1.5), (1.5, 2.), (2., 1.), (2., 3.)] {
            let first = LineKey::new(&screen, 0, Theme::dark(), px(14.), a);
            assert!(!first.same_style(LineKey { scale: b, ..first }));
            assert!(!first.same_style(LineKey {
                theme: Theme::light(),
                ..first
            }));
            assert!(!first.same_style(LineKey {
                size: px(16.),
                ..first
            }));
            assert!(first.same_style(LineKey { offset: 1, ..first }));
        }
    }

    #[test]
    fn day_mode_ansi_ink_stays_readable_and_night_colors_are_preserved() {
        let light = Theme::light();
        for color in [0xffffff, 0x56b6c2, 0x98c379, 0xd19a66] {
            let ink = rgb(color).into();
            assert!(contrast(visible_ink(ink, light.canvas, light), light.canvas) >= 4.5);
            assert_eq!(visible_ink(ink, Theme::dark().canvas, Theme::dark()), ink);
        }
    }
}
