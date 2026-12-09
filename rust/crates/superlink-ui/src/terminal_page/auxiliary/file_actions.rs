use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Edit {
    Rename,
    Permissions,
}

pub(super) fn rename_target(directory: &str, name: &str) -> Result<String, &'static str> {
    let name = name.trim();
    if name.is_empty()
        || name.len() > 4096
        || name.contains(['/', '\0'])
        || matches!(name, "." | "..")
    {
        return Err("请输入有效的文件名称，不能包含 / 或为空");
    }
    Ok(superlink_terminal::files::remote_join(directory, name))
}

impl TerminalPage {
    pub(super) fn selected_file(&self) -> Option<&RemoteFile> {
        let name = self.auxiliary.selected.as_ref()?;
        self.auxiliary.files.iter().find(|file| &file.name == name)
    }

    pub(super) fn navigate_files(&mut self, path: String, cx: &mut Context<Self>) {
        if self.auxiliary.busy {
            return;
        }
        self.auxiliary.path.update(cx, |e, cx| e.set_text(path, cx));
        self.list_files(cx);
    }

    pub(super) fn begin_file_edit(&mut self, edit: Edit, cx: &mut Context<Self>) {
        let Some(file) = self.selected_file() else {
            return;
        };
        let value = if edit == Edit::Rename {
            file.name.clone()
        } else {
            String::new()
        };
        self.auxiliary.name.update(cx, |e, cx| {
            e.set_text(value, cx);
            e.set_placeholder(
                if edit == Edit::Rename {
                    "新的文件名称"
                } else {
                    "八进制权限，例如 644 或 755"
                },
                cx,
            );
        });
        self.auxiliary.edit = Some(edit);
        self.auxiliary.remove_confirm = false;
        cx.notify();
    }

    pub(super) fn apply_file_edit(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.selected_path(cx) else {
            return;
        };
        let text = self.auxiliary.name.read(cx).text().trim().to_string();
        let result = match self.auxiliary.edit {
            Some(Edit::Rename) => rename_target(&self.auxiliary.loaded_path, &text).map(|target| {
                self.file_operation(
                    move |sftp, cancel| {
                        sftp.rename_file(&path, &target, cancel)
                            .map(|_| FileResult::Done("重命名成功".into()))
                    },
                    cx,
                );
            }),
            Some(Edit::Permissions) => u32::from_str_radix(&text, 8)
                .ok()
                .filter(|mode| *mode <= 0o777)
                .ok_or("请输入 000–777 范围内的八进制权限")
                .map(|mode| {
                    self.file_operation(
                        move |sftp, cancel| {
                            sftp.set_permissions(&path, mode, cancel)
                                .map(|_| FileResult::Done("权限已更新".into()))
                        },
                        cx,
                    );
                }),
            None => return,
        };
        if let Err(message) = result {
            self.auxiliary.file_error = Some(message.into());
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rename_preserves_directory_and_rejects_traversal() {
        assert_eq!(
            rename_target("/home/user", "app.conf"),
            Ok("/home/user/app.conf".into())
        );
        assert_eq!(rename_target("/", "file"), Ok("/file".into()));
        for name in ["", ".", "..", "../outside", "a/b", "a\0b"] {
            assert!(rename_target("/home/user", name).is_err());
        }
    }
}
