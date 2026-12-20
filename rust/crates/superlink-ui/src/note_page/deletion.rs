use super::*;

impl NotePage {
    pub(super) fn request_batch_delete(&mut self, cx: &mut Context<Self>) {
        let ids = self.checked_visible_ids();
        if ids.is_empty() {
            return;
        }
        self.batch_delete = Some(ids);
        self.delete_confirm = None;
        cx.notify();
    }

    fn delete_notes(&mut self, ids: &[String], cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        let selected: std::collections::HashSet<String> = ids.iter().cloned().collect();
        let permanent = self
            .notebook
            .notes
            .iter()
            .filter(|note| selected.contains(&note.id))
            .all(|note| note.deleted);
        if permanent {
            self.notebook
                .notes
                .retain(|note| !selected.contains(&note.id));
        } else {
            let now = chrono::Utc::now();
            for note in &mut self.notebook.notes {
                if selected.contains(&note.id) {
                    note.deleted = true;
                    note.updated_at = Some(now);
                }
            }
        }
        if permanent {
            self.prune_editors();
        }
        self.checked.retain(|id| !selected.contains(id));
        if self
            .selected
            .as_ref()
            .is_some_and(|id| selected.contains(id.as_str()))
            || self.current().is_none()
        {
            self.selected = self
                .visible_notes()
                .first()
                .map(|note| note.id.clone().into());
            self.bind_note(cx);
        }
        self.changed(cx);
    }

    fn confirm_note_delete(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.group_delete_confirm.take() {
            self.permanently_delete_group(&id, cx);
            return;
        }
        if let Some(ids) = self.batch_delete.take() {
            self.delete_notes(&ids, cx);
            return;
        }
        let Some(id) = self.delete_confirm.take() else {
            return;
        };
        let Some(note) = self.current().filter(|note| note.id == id.as_str()) else {
            cx.notify();
            return;
        };
        if note.deleted {
            self.notebook.notes.retain(|note| note.id != id.as_str());
            self.checked.remove(id.as_str());
            self.selected = self
                .visible_notes()
                .first()
                .map(|note| note.id.clone().into());
            self.bind_note(cx);
            self.changed(cx);
        } else {
            self.delete_current(cx);
        }
    }

    fn cancel_note_delete(&mut self, cx: &mut Context<Self>) {
        self.delete_confirm = None;
        self.batch_delete = None;
        if self.group_delete_confirm.take().is_some() {
            self.group_focus_pending = true;
        }
        cx.notify();
    }

    pub(super) fn delete_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (title, detail_label, detail_value, explanation, confirm): (
            String,
            &'static str,
            String,
            String,
            &'static str,
        ) = if let Some(id) = &self.group_delete_confirm {
            let group = self.notebook.groups.iter().find(|group| group.id == *id)?;
            let count = self
                .notebook
                .notes
                .iter()
                .filter(|note| note.group_id == *id)
                .count();
            let explanation = if count == 0 {
                "这个分组没有笔记。删除分组后无法恢复。".into()
            } else {
                format!("此分组及其中的 {count} 篇笔记（含已在回收站的笔记）将永久删除，无法恢复。")
            };
            (
                "永久删除分组？".into(),
                "分组",
                group.name.clone(),
                explanation,
                "永久删除",
            )
        } else if let Some(ids) = &self.batch_delete {
            let chosen: std::collections::HashSet<_> = ids.iter().collect();
            let notes: Vec<&Note> = self
                .notebook
                .notes
                .iter()
                .filter(|note| chosen.contains(&note.id))
                .collect();
            if notes.is_empty() {
                return None;
            }
            let count = notes.len();
            if notes.iter().all(|note| note.deleted) {
                (
                    format!("永久删除 {count} 篇笔记？"),
                    "已选择",
                    format!("{count} 篇笔记"),
                    "此操作无法撤销，所选笔记将无法恢复。".into(),
                    "永久删除",
                )
            } else {
                (
                    format!("将 {count} 篇笔记移入回收站？"),
                    "已选择",
                    format!("{count} 篇笔记"),
                    "移入后可在回收站恢复。".into(),
                    "移入回收站",
                )
            }
        } else {
            let id = self.delete_confirm.as_ref()?;
            let note = self.current().filter(|note| note.id == id.as_str())?;
            let name = if note.title.trim().is_empty() {
                "未命名笔记"
            } else {
                note.title.trim()
            };
            if note.deleted {
                (
                    "永久删除笔记？".into(),
                    "笔记",
                    name.to_string(),
                    "此操作无法撤销，笔记将无法恢复。".into(),
                    "永久删除",
                )
            } else {
                (
                    "将笔记移入回收站？".into(),
                    "笔记",
                    name.to_string(),
                    "移入后可在回收站恢复。".into(),
                    "移入回收站",
                )
            }
        };
        Some(self.confirm_dialog(
            "note-delete-dialog",
            "shell/trash-2.svg",
            true,
            title,
            detail_label,
            detail_value,
            explanation,
            confirm,
            "note-delete-cancel",
            "note-delete-confirm",
            Self::cancel_note_delete,
            Self::confirm_note_delete,
            cx,
        ))
    }
}
