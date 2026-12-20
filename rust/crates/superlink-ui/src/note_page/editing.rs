use super::*;

impl NotePage {
    pub(super) fn bind_note(&mut self, cx: &mut Context<Self>) {
        self.preview = Default::default();
        let listen = |field: &'static str| {
            let page = cx.entity().downgrade();
            let id = self.selected.clone();
            move |text: &str, app: &mut gpui::App| {
                let Some(id) = id.clone() else { return };
                let page = page.clone();
                let text = text.to_owned();
                app.defer(move |app| {
                    let _ = page.update(app, |page, cx| page.update_note(&id, field, text, cx));
                });
            }
        };
        let (title, tags, body) = (listen("title"), listen("tags"), listen("body"));
        let note = self.current().cloned().unwrap_or_default();
        self.bind_body(&note, cx);
        if matches!(self.desk.panel, Some(Panel::History)) {
            self.desk.panel = None;
        }
        let enabled = note.deferred.is_none() && !note.deleted && self.selected.is_some();
        self.title_editor.update(cx, |e, cx| {
            e.set_on_change(title, cx);
            e.set_text(note.title, cx);
            e.set_enabled(enabled, cx);
        });
        self.tags_editor.update(cx, |e, cx| {
            e.set_on_change(tags, cx);
            e.set_text(note.tags, cx);
            e.set_enabled(enabled, cx);
        });
        self.body_editor.update(cx, |e, cx| {
            e.set_on_change(body, cx);

            e.set_enabled(enabled, cx);
        });
    }

    pub(super) fn update_note(
        &mut self,
        id: &str,
        field: &str,
        text: String,
        cx: &mut Context<Self>,
    ) {
        let Some(note) = self.notebook.notes.iter_mut().find(|note| note.id == id) else {
            return;
        };
        if note.deleted || note.deferred.is_some() {
            return;
        }
        match field {
            "title" => note.title = text,
            "tags" => note.tags = text,
            _ => {
                note.body = text;
                if self.selected.as_ref().map(|s| s.as_str()) == Some(id) {
                    self.preview = Default::default();
                }
            }
        }
        note.updated_at = Some(chrono::Utc::now());
        self.query.refresh(note);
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

    #[allow(clippy::too_many_arguments)]
    pub(super) fn confirm_dialog(
        &self,
        id: &'static str,
        icon: &'static str,
        danger: bool,
        title: String,
        detail_label: &'static str,
        detail_value: String,
        explanation: String,
        confirm_label: &'static str,
        cancel_id: &'static str,
        confirm_id: &'static str,
        on_cancel: fn(&mut Self, &mut Context<Self>),
        on_confirm: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let tone = if danger { theme.danger } else { theme.accent };
        let badge_bg = if danger {
            theme.danger.opacity(0.10)
        } else {
            theme.accent_soft
        };
        let close_id = SharedString::from(format!("{id}-close"));
        let summary = (!detail_value.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .w_full()
                .px_3()
                .py(px(10.))
                .rounded_lg()
                .border_1()
                .border_color(theme.border.opacity(0.55))
                .bg(theme.sidebar)
                .child(
                    div()
                        .text_size(crate::ui_typography::size(10.5))
                        .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                        .text_color(theme.muted)
                        .child(detail_label),
                )
                .child(
                    div()
                        .w_full()
                        .min_w(px(0.))
                        .truncate()
                        .text_size(crate::ui_typography::size(13.))
                        .font_weight(crate::ui_typography::weight(FontWeight::MEDIUM))
                        .text_color(theme.text)
                        .child(detail_value),
                )
        });
        let cancel_for_overlay = on_cancel;
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .bg(gpui::rgba(0x0f172a55))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, _, _, cx| cancel_for_overlay(this, cx)),
            )
            .child(
                div()
                    .id(id)
                    .track_focus(&self.delete_focus)
                    .w_full()
                    .max_w(px(420.))
                    .flex()
                    .flex_col()
                    .p_6()
                    .rounded(px(16.))
                    .border_1()
                    .border_color(theme.border.opacity(0.85))
                    .bg(theme.surface)
                    .shadow_lg()
                    .text_color(theme.text)
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        if event.keystroke.key == "escape" {
                            on_cancel(this, cx);
                        }
                        cx.stop_propagation();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap_3()
                            .child(
                                div()
                                    .size(px(44.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .rounded(px(13.))
                                    .border_1()
                                    .border_color(tone.opacity(0.12))
                                    .bg(badge_bg)
                                    .child(icons::icon(icon, 20., tone)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .flex()
                                    .items_center()
                                    .min_h(px(44.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.))
                                            .text_size(crate::ui_typography::size(16.5))
                                            .line_height(gpui::relative(1.35))
                                            .font_weight(crate::ui_typography::weight(
                                                FontWeight::SEMIBOLD,
                                            ))
                                            .child(title),
                                    ),
                            )
                            .child(
                                div()
                                    .id(close_id)
                                    .size(px(30.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .rounded_md()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(theme.hover))
                                    .on_click(
                                        cx.listener(move |this, _, _, cx| on_cancel(this, cx)),
                                    )
                                    .child(icons::icon("shell/x.svg", 14., theme.muted)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .pt_4()
                            .w_full()
                            .children(summary)
                            .child(
                                div()
                                    .w_full()
                                    .text_size(crate::ui_typography::size(13.))
                                    .line_height(gpui::relative(1.55))
                                    .text_color(theme.muted)
                                    .child(explanation),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap_2()
                            .pt_6()
                            .child(self.dialog_secondary_button(cancel_id, "取消", on_cancel, cx))
                            .child(self.dialog_primary_button(
                                confirm_id,
                                confirm_label,
                                danger,
                                on_confirm,
                                cx,
                            )),
                    ),
            )
            .into_any_element()
    }

    fn dialog_secondary_button(
        &self,
        id: &'static str,
        label: &'static str,
        handler: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        div()
            .id(id)
            .h(px(36.))
            .min_w(px(80.))
            .px_4()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .rounded_lg()
            .border_1()
            .border_color(theme.border.opacity(0.75))
            .bg(theme.surface)
            .cursor_pointer()
            .text_size(crate::ui_typography::size(13.))
            .font_weight(crate::ui_typography::weight(FontWeight::MEDIUM))
            .text_color(theme.text)
            .hover(move |s| s.bg(theme.hover))
            .on_click(cx.listener(move |this, _, _, cx| handler(this, cx)))
            .child(label)
            .into_any_element()
    }

    fn dialog_primary_button(
        &self,
        id: &'static str,
        label: &'static str,
        danger: bool,
        handler: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let background = if danger { theme.danger } else { theme.accent };
        div()
            .id(id)
            .h(px(36.))
            .min_w(px(84.))
            .px_4()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .rounded_lg()
            .bg(background)
            .cursor_pointer()
            .text_size(crate::ui_typography::size(13.))
            .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
            .text_color(gpui::white())
            .hover(move |s| s.opacity(0.9))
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
        if self.closing || self.groups_open || self.delete_focus.is_focused(window) {
            return;
        }
        if event.keystroke.key == "escape"
            && self.search.read(cx).focus_handle(cx).is_focused(window)
        {
            self.reset_search(cx);
            self.filter_notes("", cx);
            cx.stop_propagation();
            return;
        }
        if event.keystroke.key == "escape" && self.desk.finding {
            self.close_find(cx);
            self.body_editor.read(cx).focus_handle(cx).focus(window);
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if !modifiers.secondary() {
            return;
        }
        if event.keystroke.key == "f" && !modifiers.alt {
            if !modifiers.shift
                && self.current().is_some()
                && !self.search.read(cx).focus_handle(cx).is_focused(window)
            {
                self.open_find(cx);
                self.find.read(cx).focus_handle(cx).focus(window);
                cx.stop_propagation();
                return;
            }
            self.desk.collapsed = false;
            self.desk.focus = false;
            cx.notify();
            self.search.update(cx, |e, cx| e.select_all_text(cx));
            self.search.read(cx).focus_handle(cx).focus(window);
            cx.stop_propagation();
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
