use super::*;

impl NotePage {
    pub(super) fn request_note_delete(&mut self, cx: &mut Context<Self>) {
        if self.current().is_some() {
            self.delete_confirm = self.selected.clone();
            cx.notify();
        }
    }

    fn confirm_note_delete(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.group_delete_confirm.take() {
            self.permanently_delete_group(&id, cx);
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
        if self.group_delete_confirm.take().is_some() {
            self.group_focus_pending = true;
        }
        cx.notify();
    }

    pub(super) fn delete_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = self.theme;
        let (title, name, explanation, confirm) = if let Some(id) = &self.group_delete_confirm {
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
                "永久删除分组？",
                group.name.as_str(),
                explanation,
                "永久删除",
            )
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
                    "永久删除笔记？",
                    name,
                    "此操作无法撤销，笔记将无法恢复。".into(),
                    "永久删除",
                )
            } else {
                (
                    "将笔记移入回收站？",
                    name,
                    "移入后可在回收站恢复。".into(),
                    "移入回收站",
                )
            }
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                .bg(gpui::rgba(0x00000044))
                .child(
                    div()
                        .id("note-delete-dialog")
                        .track_focus(&self.delete_focus)
                        .w_full()
                        .max_w(px(400.))
                        .flex()
                        .flex_col()
                        .gap_4()
                        .p_5()
                        .rounded_xl()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.surface)
                        .shadow_lg()
                        .text_color(theme.text)
                        .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                            if event.keystroke.key == "escape" {
                                this.cancel_note_delete(cx);
                            }
                            cx.stop_propagation();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(icons::icon("shell/trash-2.svg", 17., theme.danger))
                                .child(
                                    div()
                                        .text_size(crate::ui_typography::size(16.))
                                        .font_weight(crate::ui_typography::weight(
                                            FontWeight::SEMIBOLD,
                                        ))
                                        .child(title),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .text_size(crate::ui_typography::size(13.))
                                .child(div().min_w(px(0.)).truncate().child(name.to_owned()))
                                .child(div().text_color(theme.muted).child(explanation)),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .child(self.action(
                                    "note-delete-cancel",
                                    "取消",
                                    Self::cancel_note_delete,
                                    cx,
                                ))
                                .child(self.action(
                                    "note-delete-confirm",
                                    confirm,
                                    Self::confirm_note_delete,
                                    cx,
                                )),
                        ),
                )
                .into_any_element(),
        )
    }
}
