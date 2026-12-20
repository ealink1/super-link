//! The `EntityInputHandler` half of the SQL editor: ranges, IME and text replacement.

use std::ops::Range;

use gpui::{
    Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window, point, px, size,
};

use super::{PAD_X, PAD_Y, SqlTextEditor, actions::utf16_byte};
use crate::sql_highlight::line_of;

impl EntityInputHandler for SqlTextEditor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.enabled {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|range| self.range_from_utf16(range))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        if self.marked_range.is_none() {
            self.record_edit();
        }
        self.blink.reset();
        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.marked_range.take();
        self.rebuild();
        self.ensure_caret_visible();
        self.refresh_completion(cx);
        cx.notify();
        self.emit_change(cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.enabled {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|range| self.range_from_utf16(range))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        if self.marked_range.is_none() {
            self.record_edit();
        }
        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        self.rebuild();
        self.marked_range =
            (!new_text.is_empty()).then_some(range.start..range.start + new_text.len());
        self.selected_range = new_selected_range_utf16
            .as_ref()
            .map(|selected| {
                let start = utf16_byte(new_text, selected.start);
                let end = utf16_byte(new_text, selected.end);
                range.start + start..range.start + end
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.ensure_caret_visible();
        self.blink.reset();
        // 输入法合成期间也要刷新：否则合成中的字母不会出候选，
        // 必须等到提交（再按一次空格/回车）才看得到补全列表。
        self.refresh_completion(cx);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.last.as_ref()?;
        let range = self.range_from_utf16(&range_utf16);
        if !layout.visual.is_empty() {
            let index = layout.visual.iter().position(|r| r.contains(range.start))?;
            let row = &layout.visual[index];
            let line = &layout.lines[index];
            let (top, height) = layout.tops[index];
            return Some(Bounds::new(
                point(
                    bounds.left() + px(PAD_X) + line.x_for_index(row.offset(range.start)),
                    bounds.top() + px(PAD_Y) + top,
                ),
                size(px(2.), height),
            ));
        }
        let line = line_of(&layout.starts, range.start);
        let index = line.saturating_sub(layout.first);
        let shaped = layout.lines.get(index)?;
        let line_start = layout.starts[line];
        let top = bounds.top() + px(PAD_Y) + layout.line_height * (index as f32);
        Some(Bounds::from_corners(
            point(
                bounds.left()
                    + px(self.gutter() + PAD_X - self.scroll_x)
                    + shaped.x_for_index(
                        layout
                            .mappings
                            .get(index)
                            .and_then(|m| m.as_ref())
                            .map(|m| m.display_offset(range.start - line_start))
                            .unwrap_or(range.start - line_start),
                    ),
                top,
            ),
            point(
                bounds.left()
                    + px(self.gutter() + PAD_X - self.scroll_x)
                    + shaped.x_for_index(
                        layout
                            .mappings
                            .get(index)
                            .and_then(|m| m.as_ref())
                            .map(|m| m.display_offset(range.end - line_start))
                            .unwrap_or(range.end - line_start),
                    ),
                top + layout.line_height,
            ),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let index = self.index_for_position(point)?;
        Some(self.offset_to_utf16(index))
    }
}
