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
        div()
            .id(id)
            .cursor_pointer()
            .px_2()
            .py_1()
            .rounded_md()
            .text_size(px(12.0))
            .text_color(theme.text)
            .hover(move |s| s.bg(theme.accent_soft))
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

    pub(super) fn content(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let Some(note) = self.current() else {
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .text_color(theme.muted)
                .child(div().text_size(px(14.0)).child("选择或新建一篇笔记"))
                .child(
                    div()
                        .text_size(px(12.0))
                        .child("笔记保存在本地工作区，正文使用 Markdown"),
                )
                .into_any_element();
        };
        let preview = div()
            .id("note-preview")
            .flex_1()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .overflow_y_scroll()
            .px_6()
            .py_4()
            .text_size(px(14.))
            .line_height(gpui::relative(1.55))
            .text_color(theme.text)
            .children(markdown_blocks(&trimmed(&note.body), theme))
            .into_any_element();
        let group = self.group_name(&note.group_id);
        let toolbar = self.toolbar(cx);
        let words = note.body.chars().filter(|c| !c.is_whitespace()).count();
        let body = match self.editor_mode {
            EditorMode::Preview => preview,
            EditorMode::Split => div()
                .flex()
                .flex_1()
                .min_h(px(0.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(14.0))
                        .line_height(gpui::relative(1.55))
                        .border_r_1()
                        .border_color(theme.border)
                        .child(self.body_editor.clone()),
                )
                .child(preview)
                .into_any_element(),
            _ => div()
                .flex_1()
                .min_h(px(0.0))
                .px_6()
                .py_4()
                .text_size(px(14.0))
                .line_height(gpui::relative(1.55))
                .child(self.body_editor.clone())
                .into_any_element(),
        };

        // 阅读列宽：窗口再宽也不让正文铺满，行宽保持在可读范围。
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .min_w(px(0.0))
            .w_full()
            .max_w(px(980.0))
            .child(
                div()
                    .px_6()
                    .pt_5()
                    .pb_1()
                    .text_size(px(26.0))
                    .line_height(gpui::relative(1.25))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title_editor.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_6()
                    .pb_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .flex_shrink_0()
                            .text_size(px(12.0))
                            .text_color(theme.muted)
                            .child(icons::icon("shell/folder.svg", 13.0, theme.muted))
                            .child(div().max_w(px(140.0)).truncate().child(group)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(12.0))
                            .text_color(theme.muted)
                            .child(self.tags_editor.clone()),
                    ),
            )
            .child(toolbar)
            .children(note.deleted.then(|| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .mx_6()
                    .my_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(theme.warning_bg)
                    .text_color(theme.warning_text)
                    .text_size(px(12.0))
                    .child("此笔记在回收站中")
                    .child(self.action(
                        "note-restore",
                        "恢复",
                        |this, cx| this.set_deleted(false, cx),
                        cx,
                    ))
            }))
            .child(body)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_6()
                    .py_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .text_size(px(11.0))
                    .text_color(theme.muted)
                    .child(format!("{words} 字"))
                    .child(SharedString::from(stamp(note)))
                    .child(div().flex_1())
                    .children(self.dirty.then(|| div().child("修改会在停顿后自动保存"))),
            )
            .into_any_element()
    }
}
