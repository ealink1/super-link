use super::*;
use file_controls::input;

impl TerminalPage {
    pub(super) fn files_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let ready = self.transport.is_some() && !self.auxiliary.busy;
        let loaded = !self.auxiliary.loaded_path.is_empty();
        let files = &self.auxiliary.visible;
        let pages = files.len().div_ceil(200).max(1);
        let page = self.auxiliary.page.min(pages - 1);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .text_color(theme.text)
            .text_size(crate::ui_typography::size(12.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_shrink_0()
                    .p_3()
                    .gap_2()
                    .child(
                        div()
                            .text_size(crate::ui_typography::size(11.))
                            .text_color(theme.muted)
                            .child("远程目录"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                input(self.auxiliary.path.clone(), theme)
                                    .id("sftp-path-input")
                                    .on_key_down(cx.listener(
                                        |this, event: &gpui::KeyDownEvent, _, cx| {
                                            if event.keystroke.key == "enter" {
                                                cx.stop_propagation();
                                                this.list_files(cx);
                                            }
                                        },
                                    )),
                            )
                            .child(self.file_button(
                                "sftp-go",
                                "前往",
                                ready,
                                false,
                                |this, cx| this.list_files(cx),
                                cx,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(self.file_button(
                                "sftp-parent",
                                "上级",
                                ready && loaded && self.auxiliary.loaded_path != "/",
                                false,
                                |this, cx| {
                                    let parent = superlink_terminal::files::remote_parent(
                                        &this.auxiliary.loaded_path,
                                    );
                                    this.navigate_files(parent, cx);
                                },
                                cx,
                            ))
                            .child(self.file_button(
                                "sftp-refresh",
                                "刷新",
                                ready,
                                false,
                                |this, cx| {
                                    let path = if this.auxiliary.loaded_path.is_empty() {
                                        this.remote_path(cx)
                                    } else {
                                        this.auxiliary.loaded_path.clone()
                                    };
                                    this.navigate_files(path, cx);
                                },
                                cx,
                            ))
                            .child(div().flex_1())
                            .child(self.file_button(
                                "sftp-upload",
                                "上传",
                                ready && loaded,
                                true,
                                |this, cx| this.upload_file(cx),
                                cx,
                            ))
                            .child(self.file_button(
                                "sftp-download",
                                "下载",
                                ready && self.selected_file().is_some_and(|f| !f.directory),
                                false,
                                |this, cx| this.download_file(cx),
                                cx,
                            )),
                    )
                    .child(input(self.auxiliary.filter.clone(), theme))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(crate::ui_typography::size(11.))
                            .text_color(theme.muted)
                            .child(if loaded {
                                format!("{} 项 · 可拖入文件上传", files.len())
                            } else {
                                "连接后读取远程文件".into()
                            })
                            .child(
                                div()
                                    .id("sftp-hidden")
                                    .cursor_pointer()
                                    .text_color(theme.accent)
                                    .child(if self.auxiliary.show_hidden {
                                        "✓ 显示隐藏文件"
                                    } else {
                                        "显示隐藏文件"
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.auxiliary.show_hidden = !this.auxiliary.show_hidden;
                                        this.auxiliary.refilter();
                                        this.auxiliary.page = 0;
                                        this.auxiliary.selected = None;
                                        this.auxiliary.file_menu = None;
                                        this.auxiliary.edit = None;
                                        this.auxiliary.remove_confirm = false;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .px_3()
                    .h(px(28.))
                    .border_y_1()
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .text_size(crate::ui_typography::size(11.))
                    .text_color(theme.muted)
                    .child(div().flex_1().child("名称 / 修改时间"))
                    .child(div().w(px(72.)).text_right().child("大小")),
            )
            .child(
                div()
                    .id("sftp-list")
                    .border_2()
                    .border_color(theme.canvas)
                    .can_drop(move |value, _, _| {
                        ready && loaded && value.is::<gpui::ExternalPaths>()
                    })
                    .drag_over::<gpui::ExternalPaths>(move |style, _, _, _| {
                        style.border_color(theme.accent).bg(theme.accent_soft)
                    })
                    .on_drop(cx.listener(|this, files: &gpui::ExternalPaths, _, cx| {
                        cx.stop_propagation();
                        if files.paths().len() > superlink_terminal::MAX_UPLOAD_FILES {
                            this.auxiliary.file_error = Some(format!(
                                "每次最多拖入 {} 个文件",
                                superlink_terminal::MAX_UPLOAD_FILES
                            ));
                            cx.notify();
                            return;
                        }
                        this.upload_paths(files.paths().to_vec(), cx);
                    }))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .when(files.is_empty(), |d| d.child(self.file_empty_state(cx)))
                    .children(
                        files
                            .iter()
                            .skip(page * 200)
                            .take(200)
                            .map(|&i| self.file_row(&self.auxiliary.files[i], cx)),
                    ),
            )
            .when(pages > 1, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .py_2()
                        .child(self.file_button(
                            "sftp-prev",
                            "上一页",
                            page > 0,
                            false,
                            |this, cx| {
                                this.auxiliary.page = this.auxiliary.page.saturating_sub(1);
                                cx.notify();
                            },
                            cx,
                        ))
                        .child(format!("{} / {}", page + 1, pages))
                        .child(self.file_button(
                            "sftp-next",
                            "下一页",
                            page + 1 < pages,
                            false,
                            |this, cx| {
                                this.auxiliary.page += 1;
                                cx.notify();
                            },
                            cx,
                        )),
                )
            })
            .child(self.file_status(cx))
            .children(self.file_context_menu(cx))
            .into_any_element()
    }
}
