use super::*;

impl SqlTextEditor {
    pub(super) fn gutter(&self) -> f32 {
        if self.plain { 0.0 } else { GUTTER }
    }
    pub fn set_rich_markdown(&mut self, rich: bool, cx: &mut Context<Self>) {
        self.rich_markdown = rich;
        cx.notify();
    }
    pub(super) fn rebuild(&mut self) {
        self.refresh_note_hits();
        self.source_revision = self.source_revision.wrapping_add(1);
        self.cached_starts = std::sync::Arc::new(line_starts(&self.content));
        // Large logical lines are expensive to shape even in short documents.
        self.simple_wrap = self.plain
            && (self.content.len() > 256 << 10
                || (self.content.len() > 8192 && self.content.lines().any(|s| s.len() > 8192)));
        self.cached_tokens = std::sync::Arc::new(if self.plain {
            // Plain editors draw visible source slices directly.
            Vec::new()
        } else {
            tokenize(&self.content)
        });
    }

    pub fn set_plain(&mut self, plain: bool, cx: &mut Context<Self>) {
        self.plain = plain;
        self.completion = None;
        self.rebuild();
        cx.notify();
    }

    pub(super) fn record_edit(&mut self) {
        self.redo.clear();
        self.undo
            .push((self.content.clone(), self.selected_range.clone()));
        while self.undo.len() > 100 || self.undo.iter().map(|s| s.0.len()).sum::<usize>() > 8 << 20
        {
            self.undo.remove(0);
        }
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) {
        if !self.enabled {
            return;
        }
        if let Some((text, range)) = self.undo.pop() {
            self.redo
                .push((self.content.clone(), self.selected_range.clone()));
            self.content = text;
            self.selected_range = range;
            self.marked_range = None;
            self.rebuild();
            self.ensure_caret_visible();
            self.emit_change(cx);
            cx.notify();
        }
    }

    pub fn redo(&mut self, cx: &mut Context<Self>) {
        if !self.enabled {
            return;
        }
        if let Some((text, range)) = self.redo.pop() {
            self.undo
                .push((self.content.clone(), self.selected_range.clone()));
            self.content = text;
            self.selected_range = range;
            self.marked_range = None;
            self.rebuild();
            self.ensure_caret_visible();
            self.emit_change(cx);
            cx.notify();
        }
    }

    /// 1-based 行列位置，编辑器底部状态行使用。
    pub fn caret_position(&self) -> (usize, usize) {
        let caret = self.cursor_offset();
        let starts = self.cached_starts.as_ref();
        let line = line_of(starts, caret);
        let start = starts.get(line).copied().unwrap_or(0);
        let column = self.content[start..caret].chars().count() + 1;
        (line + 1, column)
    }

    /// 光标显示与否：失焦一律隐藏，聚焦时按闪烁相位。
    pub(super) fn caret_visible(&self) -> bool {
        self.enabled && self.blink.visible(true)
    }

    pub(crate) fn formatting_state(&self) -> formatting::FormattingState {
        formatting::state(&self.content, self.selected_range.clone(), self.enabled)
    }

    pub fn format(&mut self, prefix: &str, suffix: &str, cx: &mut Context<Self>) {
        if !self.enabled {
            return;
        }
        if prefix.contains("```") {
            let edit = formatting::toggle_fence(&self.content, self.selected_range.clone());
            self.record_edit();
            self.content = formatting::apply(&self.content, &edit).into();
            self.selected_range = edit.selected;
            self.rebuild();
            self.ensure_caret_visible();
            self.emit_change(cx);
            cx.notify();
            return;
        }
        let edit = if suffix.is_empty() {
            formatting::toggle_block_edit(&self.content, self.selected_range.clone(), prefix)
        } else {
            // 光标未选中文字时作用于光标处单词，避免插入空标记（`****` 会被
            // CommonMark 解析成水平线）；两侧都不是单词时退回单个字符。
            let range = if self.selected_range.is_empty() {
                let word = crate::text::word_range(&self.content, self.cursor_offset());
                let caret = self.cursor_offset();
                if let Some(c) = self.content[caret..].chars().next()
                    && word.is_empty()
                {
                    caret..caret + c.len_utf8()
                } else {
                    word
                }
            } else {
                self.selected_range.clone()
            };
            if range.is_empty() {
                return;
            }
            let active =
                formatting::state(&self.content, range.clone(), self.enabled).active(prefix);
            formatting::toggle_inline(&self.content, range, prefix, suffix, active)
        };
        self.record_edit();
        self.content = formatting::apply(&self.content, &edit).into();
        self.selected_range = edit.selected;
        self.rebuild();
        self.ensure_caret_visible();
        self.emit_change(cx);
        cx.notify();
    }
}

pub(super) fn utf16_byte(text: &str, offset: usize) -> usize {
    let mut count = 0;
    for (byte, ch) in text.char_indices() {
        if count >= offset {
            return byte;
        }
        count += ch.len_utf16();
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marked_selection_offsets_are_relative_to_composition() {
        assert_eq!(utf16_byte("中😀文", 1), 3);
        assert_eq!(utf16_byte("中😀文", 3), 7);
        assert_eq!(utf16_byte("中😀文", 4), 10);
    }
}
