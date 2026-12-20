use super::*;

type Edit = (SharedString, Range<usize>);

#[derive(Default)]
pub(super) struct History {
    undo: Vec<Edit>,
    redo: Vec<Edit>,
}

impl History {
    pub(super) fn record(&mut self, content: &SharedString, range: &Range<usize>) {
        self.redo.clear();
        push(&mut self.undo, (content.clone(), range.clone()));
    }
}

fn push(stack: &mut Vec<Edit>, edit: Edit) {
    stack.push(edit);
    while stack.len() > 64 || stack.iter().map(|item| item.0.len()).sum::<usize>() > 256 * 1024 {
        stack.remove(0);
    }
}

impl SqlEditor {
    fn restore_edit(&mut self, redo: bool, cx: &mut Context<Self>) {
        let History { undo, redo: future } = &mut self.history;
        let (from, to) = if redo { (future, undo) } else { (undo, future) };
        let Some((text, range)) = from.pop() else {
            return;
        };
        push(to, (self.content.clone(), self.selected_range.clone()));
        self.content = text;
        self.selected_range = range;
        self.selection_reversed = false;
        self.blink.reset();
        self.emit_change(cx);
        cx.notify();
    }

    pub(super) fn on_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.enabled {
            return;
        }
        if self.marked_range.is_some() {
            cx.stop_propagation();
            return;
        }
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        match key {
            "backspace" => {
                if self.selected_range.is_empty() {
                    self.select_to(self.previous_boundary(self.cursor_offset()), cx);
                }
                self.replace_text_in_range(None, "", window, cx);
            }
            "delete" => {
                if self.selected_range.is_empty() {
                    self.select_to(self.next_boundary(self.cursor_offset()), cx);
                }
                self.replace_text_in_range(None, "", window, cx);
            }
            "left" | "right" => {
                let offset = match (key, modifiers.secondary()) {
                    (_, true) if cfg!(windows) => {
                        crate::text::word_step(&self.content, self.cursor_offset(), key == "right")
                    }
                    ("left", true) => 0,
                    ("right", true) => self.content.len(),
                    ("left", _) => self.previous_boundary(self.cursor_offset()),
                    _ => self.next_boundary(self.cursor_offset()),
                };
                if modifiers.shift {
                    self.select_to(offset, cx);
                } else {
                    self.move_to(offset, cx);
                }
            }
            "home" => self.move_to(0, cx),
            "end" => self.move_to(self.content.len(), cx),
            "tab" => {
                if let Some(handler) = self.on_tab.as_ref() {
                    cx.stop_propagation();
                    handler(modifiers.shift, window, cx);
                }
            }
            "z" if modifiers.secondary() => self.restore_edit(modifiers.shift, cx),
            "y" if cfg!(windows) && modifiers.control => self.restore_edit(true, cx),
            "r" if modifiers.secondary() => {
                if let Some(handler) = self.on_run.as_ref() {
                    handler(window, cx);
                }
            }
            "a" if modifiers.secondary() => self.select_all(cx),
            "c" if modifiers.secondary() => self.copy(cx),
            "x" if modifiers.secondary() && !self.masked => {
                self.copy(cx);
                self.replace_text_in_range(None, "", window, cx);
            }
            "v" if modifiers.secondary() => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    let text = text.replace("\r\n", " ").replace(['\n', '\r'], " ");
                    self.replace_text_in_range(None, &text, window, cx);
                }
            }
            _ => {}
        }
    }

    fn copy(&self, cx: &mut Context<Self>) {
        if !self.masked && !self.selected_range.is_empty() {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_is_bounded_and_new_edits_invalidate_redo() {
        let mut history = History::default();
        let text = SharedString::from("a".repeat(65536));
        for _ in 0..10 {
            history.record(&text, &(1..1));
        }
        assert_eq!(history.undo.len(), 4);
        history.redo.push(history.undo.pop().unwrap());
        history.record(&text, &(0..0));
        assert!(history.redo.is_empty());
    }
}
