use super::*;

impl NotePage {
    pub(super) fn import_markdown(&mut self, cx: &mut Context<Self>) {
        if !self.loaded || self.closing {
            return;
        }
        let group = self.target_group();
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
            let Ok((mut candidate, change)) =
                this.update(cx, |p, _| (p.notebook.clone(), p.change))
            else {
                return;
            };
            let task = cx.background_executor().spawn(async move {
                let notes = superlink_app::documents::read_notes(&paths, &group)?;
                let count = notes.len();
                let first = notes.first().ok_or("没有可导入的笔记")?.id.clone();
                candidate.notes.extend(notes);
                candidate.validate().map_err(|e| e.to_string())?;
                Ok::<_, String>((first, group, candidate, count))
            });
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.closing || !this.loaded {
                    return;
                }
                match result {
                    Ok((selected, imported_group, mut book, count)) => {
                        // While validation ran, a save or a new edit may have
                        // superseded our snapshot. Never replace live rows.
                        if change != this.change || book.revision != this.notebook.revision {
                            this.error = Some("导入期间笔记已更改，请重新选择文件导入".into());
                            cx.notify();
                            return;
                        }
                        this.notebook
                            .notes
                            .extend(book.notes.drain(book.notes.len() - count..));
                        this.desk.tag = None;
                        this.desk.favorites = false;
                        this.view = NoteView::Read;
                        if this
                            .group_filter
                            .as_ref()
                            .is_some_and(|id| id != &imported_group)
                        {
                            this.group_filter = Some(imported_group);
                        }
                        this.selected = Some(selected.into());
                        this.checked.clear();
                        this.move_open = false;
                        this.delete_confirm = None;
                        this.batch_delete = None;
                        this.reset_search(cx);
                        this.bind_note(cx);
                        this.changed(cx);
                        this.notice = Some(format!("已导入 {count} 篇笔记").into());
                    }
                    Err(e) => this.error = Some(e.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn request_export(&mut self, cx: &mut Context<Self>) {
        let ids = self.checked_visible_ids();
        if ids.is_empty() {
            return;
        }
        self.export_confirm = Some(ids);
        cx.notify();
    }

    pub(super) fn export_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ids = self.export_confirm.as_ref()?;
        let by_id: std::collections::HashMap<_, _> =
            self.notebook.notes.iter().map(|n| (&n.id, n)).collect();
        let notes: Vec<&Note> = ids.iter().filter_map(|id| by_id.get(id).copied()).collect();
        if notes.is_empty() {
            return None;
        }
        let count = notes.len();
        let (title, detail_label, detail_value, explanation) = if count == 1 {
            let note = notes[0];
            let name = if note.title.trim().is_empty() {
                "未命名笔记".to_string()
            } else {
                note.title.trim().to_string()
            };
            (
                "导出笔记？".to_string(),
                "笔记",
                name,
                "选择位置后将导出为 Markdown 文件。".to_string(),
            )
        } else {
            (
                format!("导出 {count} 篇笔记？"),
                "已选择",
                format!("{count} 篇笔记"),
                "选择文件夹后将批量导出为 Markdown 文件，自动避让重名与已有文件。".to_string(),
            )
        };
        Some(self.confirm_dialog(
            "note-export-dialog",
            "superlink/export.svg",
            false,
            title,
            detail_label,
            detail_value,
            explanation,
            "导出",
            "note-export-cancel",
            "note-export-confirm",
            Self::cancel_export,
            Self::confirm_export,
            cx,
        ))
    }

    pub(super) fn cancel_export(&mut self, cx: &mut Context<Self>) {
        self.export_confirm = None;
        cx.notify();
    }

    pub(super) fn confirm_export(&mut self, cx: &mut Context<Self>) {
        let Some(ids) = self.export_confirm.take() else {
            return;
        };
        self.perform_export(&ids, cx);
    }

    fn perform_export(&mut self, ids: &[String], cx: &mut Context<Self>) {
        let by_id: std::collections::HashMap<_, _> =
            self.notebook.notes.iter().map(|n| (&n.id, n)).collect();
        let notes: Vec<Note> = ids
            .iter()
            .filter_map(|id| by_id.get(id).copied().cloned())
            .collect();
        if notes.is_empty() {
            return;
        }
        let service = self.service.clone();
        let rev = self.notebook.revision;
        if notes.iter().any(|n| n.deferred.is_some()) {
            let job = cx.background_executor().spawn(async move {
                let mut notes = notes;
                service.hydrate(rev, &mut notes).map(|_| notes)
            });
            cx.spawn(async move |this, cx| {
                let res = job.await;
                let _ = this.update(cx, |p, cx| match res {
                    Ok(notes) => p.export_loaded(notes, cx),
                    Err(e) => {
                        p.error = Some(e.to_string().into());
                        cx.notify();
                    }
                });
            })
            .detach();
        } else {
            self.export_loaded(notes, cx);
        }
    }

    fn export_loaded(&mut self, notes: Vec<Note>, cx: &mut Context<Self>) {
        if notes.len() == 1 {
            self.export_note(notes[0].clone(), cx);
            return;
        }
        let picker = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择导出文件夹".into()),
        });
        cx.spawn(async move |this, cx| {
            let directory = match picker.await {
                Ok(Ok(Some(mut paths))) => paths.pop(),
                _ => return,
            };
            let Some(directory) = directory else {
                return;
            };
            let task = cx
                .background_executor()
                .spawn(async move { write_notes(&directory, &notes) });
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(count) => this.notice = Some(format!("已导出 {count} 篇 Markdown").into()),
                    Err(error) => this.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn export_note(&mut self, note: Note, cx: &mut Context<Self>) {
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
                .spawn(async move { superlink_app::documents::write_note(&path, &document) });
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

fn write_notes(directory: &std::path::Path, notes: &[Note]) -> Result<usize, String> {
    let mut used = std::collections::HashSet::new();
    let mut written = 0;
    for note in notes {
        let stem = file_stem(&note.title);
        let name = next_export_name(&stem, &mut used, |name| directory.join(name).exists());
        superlink_app::documents::create_note_file(&directory.join(&name), &export_document(note))
            .map_err(|e| format!("已导出 {written} 篇，其余导出已停止，{e}"))?;
        written += 1;
    }
    Ok(written)
}

fn next_export_name(
    stem: &str,
    used: &mut std::collections::HashSet<String>,
    exists: impl Fn(&str) -> bool,
) -> String {
    let mut suffix = 1u32;
    loop {
        let name = if suffix == 1 {
            format!("{stem}.md")
        } else {
            format!("{stem} ({suffix}).md")
        };
        if !used.contains(&name) && !exists(&name) {
            used.insert(name.clone());
            return name;
        }
        suffix += 1;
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
    } else if reserved_windows_stem(cleaned) {
        format!("_{cleaned}")
    } else {
        cleaned.to_string()
    }
}

// Device names remain reserved even with extensions (e.g. CON.notes.md).
fn reserved_windows_stem(stem: &str) -> bool {
    let base = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        matches!(
            base.strip_prefix(prefix),
            Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
        )
    })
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
    fn batch_export_preserves_prior_files_and_duplicate_titles() {
        let dir = tempfile::tempdir().unwrap();
        let existing = dir.path().join("周报.md");
        std::fs::write(&existing, "keep").unwrap();
        let notes = ["a", "b"].map(|body| Note {
            title: "周报".into(),
            body: body.into(),
            ..Default::default()
        });
        assert_eq!(write_notes(dir.path(), &notes).unwrap(), 2);
        assert_eq!(std::fs::read_to_string(existing).unwrap(), "keep");
        for (i, note) in notes.iter().enumerate() {
            assert_eq!(
                std::fs::read_to_string(dir.path().join(format!("周报 ({}).md", i + 2))).unwrap(),
                export_document(note)
            );
        }
    }

    #[test]
    fn batch_export_names_avoid_duplicates_and_existing_files() {
        let mut used = std::collections::HashSet::new();
        let exists = |name: &str| name == "重复.md" || name == "重复 (2).md";
        assert_eq!(next_export_name("重复", &mut used, exists), "重复 (3).md");
        assert_eq!(next_export_name("重复", &mut used, exists), "重复 (4).md");
        assert_eq!(next_export_name("唯一", &mut used, exists), "唯一.md");
    }

    #[test]
    fn export_filename_is_safe_and_bounded() {
        for name in ["Con", "nul", "Aux.txt", "PRN", "com1", "Lpt9", "LPT²"] {
            assert_eq!(file_stem(name), format!("_{name}"));
        }
        assert_eq!(file_stem("Company"), "Company");
        assert_eq!(file_stem("   "), "笔记");
        assert_eq!(file_stem("a/b:c*d"), "a_b_c_d");
        assert_eq!(file_stem("..").len(), "笔记".len());
        assert_eq!(file_stem(&"中".repeat(100)).chars().count(), 60);
    }
}
