use super::*;

impl Render for NotePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let (sidebar_width, group_height) = self.pane_sizes(window);
        if self.groups_open && std::mem::take(&mut self.group_focus_pending) {
            self.group_editor.read(cx).focus_handle(cx).focus(window);
        }
        if (self.delete_confirm.is_some() || self.group_delete_confirm.is_some())
            && !self.delete_focus.is_focused(window)
        {
            self.delete_focus.focus(window);
        }
        div()
            .relative()
            .flex()
            .size_full()
            .bg(theme.sidebar)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_shortcut(event, window, cx)
            }))
            .on_mouse_move(cx.listener(Self::resize_note_panes))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.resize_drag.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .child(self.sidebar(sidebar_width, group_height, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .min_h(px(0.))
                    .child(self.note_header(cx))
                    .children(self.move_open.then(|| self.move_panel(cx)))
                    .child(self.content(cx)),
            )
            .child(self.sidebar_resize_handle(sidebar_width, cx))
            .children(self.groups_open.then(|| self.groups_panel(cx)))
            .children(self.delete_dialog(cx))
    }
}

impl NotePage {
    fn note_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let error = self.error.is_some();
        let clean = self.loaded && !error && !self.saving && !self.dirty;
        let status = self
            .error
            .clone()
            .or_else(|| self.notice.clone())
            .unwrap_or_else(|| {
                if !self.loaded {
                    "正在读取本地笔记…".into()
                } else if self.saving {
                    "正在保存…".into()
                } else if self.dirty {
                    "有未保存修改".into()
                } else {
                    "本地笔记已保存".into()
                }
            });
        let (status_icon, status_color) = if error {
            ("shell/file-code.svg", theme.danger)
        } else if clean {
            ("shell/check.svg", theme.success)
        } else if self.loaded && (self.saving || self.dirty) {
            ("shell/pencil.svg", theme.warning_text)
        } else {
            ("shell/file-code.svg", theme.muted)
        };
        let mut header = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_2()
            .px_5()
            .py_3()
            .min_h(px(56.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_1()
                    .min_w(px(160.))
                    .child(icons::icon(status_icon, 14., status_color))
                    .child(
                        div()
                            .text_size(crate::ui_typography::size(12.))
                            .text_color(if error { theme.danger } else { theme.muted })
                            .child(status),
                    ),
            );
        if self.current().is_some() {
            header = header
                .child(self.header_action(
                    "note-export",
                    "导出",
                    "superlink/export.svg",
                    false,
                    cx,
                    |this, cx| this.export_markdown(cx),
                ))
                .child(self.header_action(
                    "note-move",
                    "移动到分组",
                    "shell/folder.svg",
                    false,
                    cx,
                    |this, cx| {
                        this.move_open = !this.move_open;
                        cx.notify();
                    },
                ))
                .child(self.header_action(
                    "note-delete",
                    "删除",
                    "shell/trash-2.svg",
                    true,
                    cx,
                    Self::request_note_delete,
                ));
        }
        header.into_any_element()
    }

    fn header_action(
        &self,
        id: &'static str,
        label: &'static str,
        icon: &'static str,
        danger: bool,
        cx: &mut Context<Self>,
        handler: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let theme = self.theme;
        div()
            .id(id)
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_2()
            .h(px(32.))
            .px_3()
            .flex_shrink_0()
            .rounded_lg()
            .border_1()
            .border_color(theme.border.opacity(0.65))
            .bg(theme.surface)
            .text_size(crate::ui_typography::size(12.))
            .text_color(if danger { theme.danger } else { theme.text })
            .hover(move |s| {
                s.bg(if danger {
                    theme.danger.opacity(0.08)
                } else {
                    theme.accent_soft
                })
            })
            .on_click(cx.listener(move |this, _, _, cx| handler(this, cx)))
            .child(icons::icon(
                icon,
                13.,
                if danger { theme.danger } else { theme.muted },
            ))
            .child(label)
            .into_any_element()
    }
}
