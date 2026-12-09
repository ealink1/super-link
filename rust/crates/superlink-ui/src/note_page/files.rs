use super::*;

impl NotePage {
    pub(super) fn import_markdown(&mut self, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("导入 Markdown 笔记".into()),
        });
        cx.spawn(async move |this, cx| {
            let paths = match picker.await {
                Ok(Ok(Some(paths))) => paths,
                _ => return,
            };
            let group = this
                .update(cx, |this, _| this.target_group())
                .unwrap_or_default();
            let task = cx
                .background_executor()
                .spawn(async move { superlink_app::documents::read_notes(&paths, &group) });
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(notes) => {
                        let mut book = this.notebook.clone();
                        book.notes.extend(notes);
                        match book.validate() {
                            Ok(()) => {
                                this.notebook = book;
                                this.changed(cx);
                            }
                            Err(e) => this.error = Some(e.to_string().into()),
                        }
                    }
                    Err(e) => this.error = Some(e.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn export_markdown(&mut self, cx: &mut Context<Self>) {
        let Some(note) = self.current().cloned() else {
            return;
        };
        let default_name = format!("{}.md", file_stem(&note.title));
        let picker = cx.prompt_for_new_path(&superlink_app::data_root(), Some(&default_name));
        // 导出保留标题：正文里的 Markdown 原样写出，只在缺少标题行时补一行。
        let document = export_document(&note);
        cx.spawn(async move |this, cx| {
            let path = match picker.await {
                Ok(Ok(Some(path))) => path,
                _ => return,
            };
            let task = cx
                .background_executor()
                .spawn(async move { superlink_app::documents::write_document(&path, &document) });
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => this.notice = Some("已导出 Markdown".into()),
                    Err(e) => this.error = Some(e.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// 导出用的文件名：去掉路径分隔符与控制字符，空标题退回「笔记」。
fn file_stem(title: &str) -> String {
    let cleaned: String = title
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .take(60)
        .collect();
    let cleaned = cleaned.trim_matches(['.', ' ']);
    if cleaned.is_empty() {
        "笔记".into()
    } else {
        cleaned.to_string()
    }
}

/// 导出内容：正文已经以标题开头时原样输出，否则补一个一级标题。
fn export_document(note: &superlink_domain::Note) -> String {
    let title = note.title.trim();
    let body = note.body.as_str();
    if title.is_empty() || body.trim_start().starts_with("# ") {
        body.to_string()
    } else {
        format!("# {title}\n\n{body}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_adds_a_heading_only_when_missing() {
        let note = superlink_domain::Note {
            title: "运维".into(),
            body: "正文".into(),
            ..Default::default()
        };
        assert_eq!(export_document(&note), "# 运维\n\n正文");
        let note = superlink_domain::Note {
            title: "运维".into(),
            body: "# 已有标题\n正文".into(),
            ..Default::default()
        };
        assert_eq!(export_document(&note), "# 已有标题\n正文");
        let note = superlink_domain::Note {
            body: "无标题".into(),
            ..Default::default()
        };
        assert_eq!(export_document(&note), "无标题");
    }

    #[test]
    fn export_filename_is_safe_and_bounded() {
        assert_eq!(file_stem("   "), "笔记");
        assert_eq!(file_stem("a/b:c*d"), "a_b_c_d");
        assert_eq!(file_stem("..").len(), "笔记".len());
        assert_eq!(file_stem(&"中".repeat(100)).chars().count(), 60);
    }
}
