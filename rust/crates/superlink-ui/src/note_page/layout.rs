use super::*;

impl Render for NotePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let (sidebar_width, group_height) = self.pane_sizes(window);
        if self.groups_open && std::mem::take(&mut self.group_focus_pending) {
            self.group_editor.read(cx).focus_handle(cx).focus(window);
        }
        if (self.delete_confirm.is_some()
            || self.group_delete_confirm.is_some()
            || self.batch_delete.is_some()
            || self.move_confirm.is_some()
            || self.export_confirm.is_some())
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
            .children(self.move_dialog(cx))
            .children(self.export_dialog(cx))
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
        let checked_count = self.checked_visible_ids().len();
        let left = if checked_count > 0 {
            div()
                .flex()
                .items_center()
                .gap_2()
                .flex_1()
                .min_w(px(160.))
                .child(
                    div()
                        .h(px(28.))
                        .px_2()
                        .flex()
                        .items_center()
                        .gap_1()
                        .rounded_full()
                        .border_1()
                        .border_color(theme.accent.opacity(0.22))
                        .bg(theme.accent_soft)
                        .text_size(crate::ui_typography::size(12.))
                        .font_weight(crate::ui_typography::weight(FontWeight::MEDIUM))
                        .text_color(theme.accent)
                        .child(icons::icon("shell/check.svg", 12., theme.accent))
                        .child(format!("已选择 {checked_count} 篇")),
                )
                .child(
                    div()
                        .id("note-clear-selection")
                        .cursor_pointer()
                        .text_size(crate::ui_typography::size(11.5))
                        .text_color(theme.muted)
                        .hover(move |s| s.text_color(theme.text))
                        .child("取消选择")
                        .on_click(cx.listener(|this, _, _, cx| this.clear_checked(cx))),
                )
                .into_any_element()
        } else {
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
                )
                .into_any_element()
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
            .child(left);
        if checked_count > 0 {
            header = header
                .child(self.header_action(
                    "note-batch-export",
                    "导出",
                    "superlink/export.svg",
                    false,
                    cx,
                    |this, cx| this.request_export(cx),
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
                    "note-batch-delete",
                    "删除",
                    "shell/trash-2.svg",
                    true,
                    cx,
                    |this, cx| this.request_batch_delete(cx),
                ));
        } else if self.current().is_some() {
            // 所有操作都以勾选集合为目标，未勾选时只展示禁用态。
            header = header
                .child(self.header_action_disabled(
                    "note-export-disabled",
                    "导出",
                    "superlink/export.svg",
                ))
                .child(self.header_action_disabled(
                    "note-move-disabled",
                    "移动到分组",
                    "shell/folder.svg",
                ))
                .child(self.header_action_disabled(
                    "note-delete-disabled",
                    "删除",
                    "shell/trash-2.svg",
                ));
        }
        header.into_any_element()
    }

    fn header_action_disabled(
        &self,
        id: &'static str,
        label: &'static str,
        icon: &'static str,
    ) -> AnyElement {
        let theme = self.theme;
        div()
            .id(id)
            .flex()
            .items_center()
            .gap_2()
            .h(px(32.))
            .px_3()
            .flex_shrink_0()
            .rounded_lg()
            .border_1()
            .border_color(theme.border.opacity(0.45))
            .bg(theme.surface)
            .opacity(0.45)
            .text_size(crate::ui_typography::size(12.))
            .text_color(theme.muted)
            .child(icons::icon(icon, 13., theme.muted))
            .child(label)
            .into_any_element()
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
