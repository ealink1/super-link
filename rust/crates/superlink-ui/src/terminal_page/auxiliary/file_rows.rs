use super::*;
use file_controls::bytes;

impl TerminalPage {
    pub(super) fn file_row(&self, file: &RemoteFile, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let name = file.name.clone();
        let directory = file.directory;
        let menu_name = name.clone();
        let selected = self.auxiliary.selected.as_ref() == Some(&name);
        let modified = file
            .modified
            .and_then(|s| chrono::DateTime::from_timestamp(s, 0))
            .map(|d| {
                d.with_timezone(&chrono::Local)
                    .format("%m-%d %H:%M")
                    .to_string()
            })
            .unwrap_or_else(|| "修改时间未知".into());
        div()
            .id(SharedString::from(format!("remote-file-{name}")))
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap_2()
            .px_3()
            .h(px(54.))
            .border_b_1()
            .border_color(theme.border)
            .bg(if selected {
                theme.accent_soft
            } else {
                theme.surface
            })
            .cursor_pointer()
            .hover(move |d| d.bg(theme.accent_soft))
            .child(icons::icon(
                if directory {
                    "shell/folder.svg"
                } else {
                    "shell/file-code.svg"
                },
                17.,
                if directory { theme.accent } else { theme.muted },
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .gap_1()
                    .child(
                        div()
                            .truncate()
                            .font_weight(crate::ui_typography::weight(FontWeight::MEDIUM))
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .text_size(crate::ui_typography::size(10.))
                            .text_color(theme.muted)
                            .child(modified),
                    ),
            )
            .child(
                div()
                    .w(px(72.))
                    .text_right()
                    .text_size(crate::ui_typography::size(11.))
                    .text_color(theme.muted)
                    .child(if directory {
                        "文件夹".into()
                    } else {
                        bytes(file.size)
                    }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if this.auxiliary.busy {
                        return;
                    }
                    this.auxiliary.selected = Some(menu_name.clone());
                    this.auxiliary.file_menu = Some(event.position);
                    this.auxiliary.edit = None;
                    this.auxiliary.remove_confirm = false;
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                if this.auxiliary.busy {
                    return;
                }
                this.auxiliary.file_menu = None;
                if directory && event.click_count() == 2 {
                    let path =
                        superlink_terminal::files::remote_join(&this.auxiliary.loaded_path, &name);
                    this.navigate_files(path, cx);
                } else {
                    this.auxiliary.edit = None;
                    this.auxiliary.remove_confirm = false;
                    this.auxiliary.selected = Some(name.clone());
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    pub(super) fn file_empty_state(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let (title, detail) = if self.transport.is_none() {
            ("尚未连接", "连接远程主机后即可浏览和传输文件")
        } else if self.auxiliary.busy {
            ("正在读取目录…", "正在通过 SFTP 获取文件")
        } else if self.auxiliary.file_error.is_some() {
            ("无法读取目录", "请检查路径和访问权限，再点击刷新重试")
        } else if self.auxiliary.loaded_path.is_empty() {
            ("浏览远程文件", "输入远程目录，点击前往")
        } else if !self.auxiliary.files.is_empty() {
            ("没有匹配的文件", "尝试其他关键词，或显示隐藏文件")
        } else {
            ("此文件夹为空", "点击上传，将本地文件传到此目录")
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_3()
            .px_4()
            .py_6()
            .child(icons::icon("shell/folder.svg", 28., theme.muted))
            .child(
                div()
                    .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                    .child(title),
            )
            .child(
                div()
                    .text_size(crate::ui_typography::size(11.))
                    .text_color(theme.muted)
                    .child(detail),
            )
            .when(self.auxiliary.file_error.is_some(), |d| {
                d.child(self.file_button(
                    "sftp-retry",
                    "重试",
                    !self.auxiliary.busy,
                    false,
                    |this, cx| this.list_files(cx),
                    cx,
                ))
            })
            .into_any_element()
    }

    pub(super) fn file_status(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let error = self
            .auxiliary
            .file_error
            .as_ref()
            .or(self.auxiliary.file_warning.as_ref());
        let status = if let Some(error) = error {
            error.clone()
        } else if self.auxiliary.busy {
            let transferred = self.auxiliary.progress.load(Ordering::Relaxed);
            if transferred == 0 {
                "正在处理，请稍候…".into()
            } else {
                format!("已传输 {}", bytes(transferred as i64))
            }
        } else if self.auxiliary.loaded_path.is_empty() {
            "等待连接与目录读取".into()
        } else {
            let dirs = self.auxiliary.files.iter().filter(|f| f.directory).count();
            format!(
                "{dirs} 个文件夹 · {} 个文件",
                self.auxiliary.files.len() - dirs
            )
        };
        let status = self
            .auxiliary
            .file_notice
            .as_ref()
            .filter(|_| error.is_none() && !self.auxiliary.busy)
            .map(|notice| format!("{notice} · {status}"))
            .unwrap_or(status);
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .min_h(px(36.))
            .px_3()
            .py_2()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .text_size(crate::ui_typography::size(11.))
            .text_color(if error.is_some() {
                theme.danger
            } else {
                theme.muted
            })
            .child(
                div()
                    .id("sftp-status-message")
                    .flex_1()
                    .min_w(px(0.))
                    .max_h(px(80.))
                    .overflow_y_scroll()
                    .child(status),
            )
            .when(self.auxiliary.busy, |d| {
                d.child(self.file_button(
                    "sftp-stop",
                    "取消",
                    true,
                    false,
                    |this, cx| {
                        this.auxiliary.cancel.cancel();
                        cx.notify();
                    },
                    cx,
                ))
            })
            .into_any_element()
    }
}
