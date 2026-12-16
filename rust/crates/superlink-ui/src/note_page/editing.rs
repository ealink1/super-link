use super::*;

impl NotePage {
    pub(super) fn bind_note(&mut self, cx: &mut Context<Self>) {
        let note = self.current().cloned().unwrap_or_default();
        let enabled = !note.deleted && self.selected.is_some();
        self.title_editor.update(cx, |e, cx| {
            e.set_text(note.title, cx);
            e.set_enabled(enabled, cx);
        });
        self.tags_editor.update(cx, |e, cx| {
            e.set_text(note.tags, cx);
            e.set_enabled(enabled, cx);
        });
        self.body_editor.update(cx, |e, cx| {
            e.set_text(note.body, cx);
            e.set_enabled(enabled, cx);
        });
    }

    pub(super) fn update_note(&mut self, field: &str, text: String, cx: &mut Context<Self>) {
        let Some(note) = self.current_mut() else {
            return;
        };
        if note.deleted {
            return;
        }
        match field {
            "title" => note.title = text,
            "tags" => note.tags = text,
            _ => note.body = text,
        }
        note.updated_at = Some(chrono::Utc::now());
        self.changed(cx);
    }

    pub(super) fn action(
        &self,
        id: &'static str,
        label: &'static str,
        handler: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let danger = id == "note-delete" || id == "note-delete-confirm";
        div()
            .id(id)
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_2()
            .h(px(32.))
            .px_3()
            .flex_shrink_0()
            .border_1()
            .border_color(if danger {
                theme.danger.opacity(0.28)
            } else {
                theme.border.opacity(0.65)
            })
            .rounded_lg()
            .bg(theme.surface)
            .text_size(crate::ui_typography::size(12.0))
            .text_color(if danger { theme.danger } else { theme.text })
            .hover(move |s| {
                s.bg(if danger {
                    theme.danger.opacity(0.08)
                } else {
                    theme.accent_soft
                })
            })
            .on_click(cx.listener(move |this, _, _, cx| handler(this, cx)))
            .child(label)
            .into_any_element()
    }

    /// Cmd/Ctrl 格式化快捷键。只在正文编辑器聚焦时生效，
    /// 避免在搜索框、标题框里按 ⌘B 去改正文。
    pub(super) fn handle_shortcut(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.keystroke.modifiers;
        if !modifiers.platform {
            return;
        }
        // ⌘S 不依赖焦点：标题、标签、正文里都可以立即落盘。
        if event.keystroke.key == "s" {
            cx.stop_propagation();
            self.save(cx);
            return;
        }
        let focused = {
            let editor = self.body_editor.read(cx);
            editor.focus_handle(cx).is_focused(window)
        };
        if !focused {
            return;
        }
        let (prefix, suffix) = match event.keystroke.key.as_str() {
            "b" => ("**", "**"),
            "i" => ("*", "*"),
            "e" => ("`", "`"),
            "x" if modifiers.shift => ("~~", "~~"),
            "k" => ("[", "](https://)"),
            _ => return,
        };
        cx.stop_propagation();
        self.body_editor
            .update(cx, |editor, cx| editor.format(prefix, suffix, cx));
    }
}
