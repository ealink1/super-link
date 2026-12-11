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
            .bg(theme.canvas)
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
                    .child(icons::icon(
                        if self.error.is_some() || !self.loaded || self.saving || self.dirty {
                            "shell/file-code.svg"
                        } else {
                            "shell/check.svg"
                        },
                        14.,
                        if self.error.is_some() {
                            theme.danger
                        } else {
                            theme.muted
                        },
                    ))
                    .child(
                        div()
                            .text_size(crate::ui_typography::size(12.))
                            .text_color(if self.error.is_some() {
                                theme.danger
                            } else {
                                theme.muted
                            })
                            .child(status),
                    ),
            );
        if self.current().is_some() {
            header = header
                .child(self.action(
                    "note-export",
                    "导出",
                    |this, cx| this.export_markdown(cx),
                    cx,
                ))
                .child(self.action(
                    "note-move",
                    "移动到分组",
                    |this, cx| {
                        this.move_open = !this.move_open;
                        cx.notify();
                    },
                    cx,
                ))
                .child(self.action("note-delete", "删除", Self::request_note_delete, cx));
        }
        header.into_any_element()
    }
}
