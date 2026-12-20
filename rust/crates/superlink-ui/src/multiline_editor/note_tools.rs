use super::*;
impl SqlTextEditor {
    pub(crate) fn note_jump(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        if self.content.get(range.clone()).is_none() {
            return;
        }
        self.selected_range = range;
        self.selection_reversed = false;
        self.marked_range = None;
        self.ensure_caret_visible();
        cx.notify()
    }
    pub(crate) fn note_replace(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        if !self.enabled || self.content.get(range.clone()).is_none() {
            return;
        }
        self.record_edit();
        let mut content = self.content.to_string();
        content.replace_range(range.clone(), text);
        self.content = content.into();
        self.rebuild();
        let end = range.start + text.len();
        self.note_jump(end..end, cx);
        self.emit_change(cx);
    }
    pub(crate) fn note_search(&mut self, query: &str, cx: &mut Context<Self>) {
        if self.note_needle != query {
            self.note_needle = query.into();
            self.refresh_note_hits();
            cx.notify();
        }
    }
    pub(super) fn refresh_note_hits(&mut self) {
        self.note_hits.clear();
        if !self.note_needle.is_empty() {
            self.note_hits.extend(
                self.content
                    .match_indices(&self.note_needle)
                    .map(|(i, s)| i..i + s.len()),
            );
        }
    }
    pub(crate) fn matches_in_note(&self) -> &[Range<usize>] {
        &self.note_hits
    }
    fn note_max(&self) -> usize {
        wrapping::max_scroll(&self.wrapped_rows, self.viewport_lines.max(1))
    }
    pub(crate) fn note_fraction(&self) -> f32 {
        self.scroll_line as f32 / self.note_max().max(1) as f32
    }
    pub(crate) fn note_scroll(&mut self, ratio: f32, cx: &mut Context<Self>) {
        self.reveal_caret = false;
        self.scroll_line = (ratio.clamp(0., 1.) * self.note_max() as f32).round() as usize;
        cx.notify();
    }
}
