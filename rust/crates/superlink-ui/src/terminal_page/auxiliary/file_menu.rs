use super::*;
use file_actions::Edit;

impl TerminalPage {
    pub(super) fn file_context_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let position = self.auxiliary.file_menu?;
        let file = self.selected_file()?;
        let theme = self.theme;
        let editing = self.auxiliary.edit.is_some();
        let confirming = self.auxiliary.remove_confirm;
        let mut menu = div()
            .id("sftp-context-menu")
            .flex()
            .flex_col()
            .gap_1()
            .p_1()
            .w(px(if editing { 280. } else { 204. }))
            .rounded_md()
            .shadow_md()
            .occlude()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .text_size(crate::ui_typography::size(12.))
            .text_color(theme.text)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_file_menu(cx)))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.close_file_menu(cx);
                }
            }));
        if editing {
            menu = menu
                .p_3()
                .gap_2()
                .child(if self.auxiliary.edit == Some(Edit::Rename) {
                    "重命名"
                } else {
                    "修改权限"
                })
                .child(
                    div()
                        .truncate()
                        .text_color(theme.muted)
                        .child(file.name.clone()),
                )
                .child(file_controls::input(self.auxiliary.name.clone(), theme))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(self.file_button(
                            "sftp-edit-save",
                            "保存",
                            true,
                            true,
                            |this, cx| this.apply_file_edit(cx),
                            cx,
                        ))
                        .child(self.file_button(
                            "sftp-edit-cancel",
                            "取消",
                            true,
                            false,
                            |this, cx| this.close_file_menu(cx),
                            cx,
                        )),
                );
        } else if confirming {
            menu = menu
                .p_3()
                .gap_2()
                .child("确认删除此项？")
                .child(
                    div()
                        .truncate()
                        .text_color(theme.muted)
                        .child(file.name.clone()),
                )
                .child(
                    div()
                        .text_size(crate::ui_typography::size(11.))
                        .text_color(theme.muted)
                        .child("文件夹必须为空"),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(self.file_button(
                            "sftp-remove-confirm",
                            "确认删除",
                            true,
                            false,
                            |this, cx| {
                                if let Some(path) = this.selected_path(cx) {
                                    this.file_operation(
                                        move |sftp, cancel| {
                                            sftp.remove(&path, cancel)
                                                .map(|_| FileResult::Done("已删除".into()))
                                        },
                                        cx,
                                    );
                                }
                            },
                            cx,
                        ))
                        .child(self.file_button(
                            "sftp-remove-cancel",
                            "取消",
                            true,
                            false,
                            |this, cx| this.close_file_menu(cx),
                            cx,
                        )),
                );
        } else {
            let directory = file.directory;
            let options = [
                if directory {
                    "打开文件夹"
                } else {
                    "下载"
                },
                "重命名",
                "修改权限",
                "删除",
            ];
            menu = menu.children(options.into_iter().enumerate().map(|(index, label)| {
                div()
                    .id(("sftp-context-action", index))
                    .px_3()
                    .py_2()
                    .rounded_sm()
                    .cursor_pointer()
                    .text_color(if index == 3 { theme.danger } else { theme.text })
                    .hover(move |d| d.bg(theme.hover))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        match index {
                            0 => {
                                this.auxiliary.file_menu = None;
                                if directory {
                                    if let Some(path) = this.selected_path(cx) {
                                        this.navigate_files(path, cx);
                                    }
                                } else {
                                    this.download_file(cx);
                                }
                            }
                            1 => this.begin_file_edit(Edit::Rename, cx),
                            2 => this.begin_file_edit(Edit::Permissions, cx),
                            _ => this.auxiliary.remove_confirm = true,
                        }
                        cx.notify();
                    }))
            }));
        }
        Some(
            gpui::deferred(
                gpui::anchored()
                    .position(position)
                    .snap_to_window_with_margin(px(8.))
                    .child(menu),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }

    fn close_file_menu(&mut self, cx: &mut Context<Self>) {
        self.auxiliary.file_menu = None;
        self.auxiliary.edit = None;
        self.auxiliary.remove_confirm = false;
        cx.notify();
    }
}
