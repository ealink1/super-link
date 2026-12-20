use super::*;
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct EditorState {
    undo: Vec<(SharedString, Range<usize>)>,
    redo: Vec<(SharedString, Range<usize>)>,
    selection: Range<usize>,
    reversed: bool,
    scroll_x: f32,
    scroll_line: usize,
}

impl SqlTextEditor {
    pub(crate) fn selection(&self) -> Range<usize> {
        self.selected_range.clone()
    }

    pub(crate) fn snapshot_state(&self) -> EditorState {
        EditorState {
            undo: self.undo.clone(),
            redo: self.redo.clone(),
            selection: self.selected_range.clone(),
            reversed: self.selection_reversed,
            scroll_x: self.scroll_x,
            scroll_line: self.scroll_line,
        }
    }

    pub(crate) fn take_state(&mut self) -> EditorState {
        EditorState {
            undo: std::mem::take(&mut self.undo),
            redo: std::mem::take(&mut self.redo),
            selection: self.selected_range.clone(),
            reversed: self.selection_reversed,
            scroll_x: self.scroll_x,
            scroll_line: self.scroll_line,
        }
    }

    pub(crate) fn restore(
        &mut self,
        text: String,
        state: EditorState,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        self.set_text(text, cx);
        self.undo = state.undo;
        self.redo = state.redo;
        self.selected_range = state.selection;
        self.selection_reversed = state.reversed;
        self.scroll_x = state.scroll_x;
        self.scroll_line = state.scroll_line;
        self.reveal_caret = false;
        self.selecting = false;
        self.completion = None;
        self.completion_popup = None;
        self.last = None;
        self.enabled = enabled;
    }
}

impl EditorState {
    pub(crate) fn checked(mut self, body: &str) -> Self {
        if body.get(self.selection.clone()).is_none() {
            return Self::default();
        }
        self.scroll_line = self.scroll_line.min(body.len());
        self.undo.retain(|(s, r)| s.get(r.clone()).is_some());
        self.redo.retain(|(s, r)| s.get(r.clone()).is_some());
        self
    }
    pub(crate) fn retain_history(&mut self, budget: &mut usize) {
        for entries in [&mut self.undo, &mut self.redo] {
            let count = entries
                .iter()
                .rev()
                .take_while(|(text, _)| {
                    let cost = text.len() + std::mem::size_of::<(SharedString, Range<usize>)>();
                    if *budget < cost {
                        return false;
                    }
                    *budget -= cost;
                    true
                })
                .count();
            entries.drain(..entries.len() - count);
        }
    }
}
