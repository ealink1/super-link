use super::*;
use superlink_domain::NoteGroup;

impl NotePage {
    pub(super) fn open_group_manager(&mut self, cx: &mut Context<Self>) {
        if !self.loaded {
            return;
        }
        self.reset_group_editor(cx);
        self.groups_open = true;
        self.group_focus_pending = true;
        cx.notify();
    }

    pub(super) fn close_group_manager(&mut self, cx: &mut Context<Self>) {
        self.groups_open = false;
        self.group_delete_confirm = None;
        self.group_focus_pending = false;
        self.reset_group_editor(cx);
        cx.notify();
    }

    fn reset_group_editor(&mut self, cx: &mut Context<Self>) {
        self.renaming_group = None;
        self.group_error = None;
        self.group_editor
            .update(cx, |editor, cx| editor.set_text("", cx));
    }

    pub(super) fn groups_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let counts = self.notebook.notes.iter().fold(
            std::collections::HashMap::<&str, usize>::new(),
            |mut counts, note| {
                *counts.entry(&note.group_id).or_default() += 1;
                counts
            },
        );
        let groups = div()
            .id("note-group-manager-list")
            .flex()
            .flex_col()
            .gap_2()
            .min_h(px(0.))
            .overflow_y_scroll()
            .when(self.notebook.groups.is_empty(), |list| {
                list.child(
                    div()
                        .p_3()
                        .rounded_md()
                        .bg(theme.canvas)
                        .text_color(theme.muted)
                        .child("暂无自定义分组"),
                )
            })
            .children(self.notebook.groups.iter().map(|group| {
                let id = group.id.clone();
                let rename = id.clone();
                let name = group.name.clone();
                let count = counts.get(group.id.as_str()).copied().unwrap_or_default();
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_3()
                    .p_3()
                    .flex_shrink_0()
                    .rounded_lg()
                    .border_1()
                    .border_color(if self.renaming_group.as_deref() == Some(id.as_str()) {
                        theme.accent
                    } else {
                        theme.border.opacity(0.7)
                    })
                    .bg(theme.canvas)
                    .child(
                        div()
                            .size(px(32.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .bg(theme.accent_soft)
                            .child(icons::icon("shell/folder.svg", 16., theme.accent)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(80.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(crate::ui_typography::weight(FontWeight::MEDIUM))
                                    .child(name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(crate::ui_typography::size(11.))
                                    .text_color(theme.muted)
                                    .child(format!("{count} 篇笔记")),
                            ),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("note-group-rename-{id}")))
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |style| style.bg(theme.accent_soft))
                            .child("重命名")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.renaming_group = Some(rename.clone());
                                this.group_error = None;
                                this.group_editor
                                    .update(cx, |editor, cx| editor.set_text(name.clone(), cx));
                                this.group_editor.read(cx).focus_handle(cx).focus(window);
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("note-group-remove-{id}")))
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .text_color(theme.danger)
                            .hover(move |style| style.bg(theme.danger.opacity(0.1)))
                            .child("删除")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.group_delete_confirm = Some(id.clone());
                                cx.notify();
                            })),
                    )
            }));
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .bg(gpui::rgba(0x00000044))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.close_group_manager(cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .id("note-group-manager")
                    .w_full()
                    .max_w(px(500.))
                    .max_h(gpui::relative(0.9))
                    .min_h(px(0.))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_5()
                    .rounded_xl()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .shadow_lg()
                    .text_size(crate::ui_typography::size(13.))
                    .text_color(theme.text)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .flex_shrink_0()
                            .child(
                                div()
                                    .size(px(36.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_md()
                                    .bg(theme.accent_soft)
                                    .child(icons::icon("shell/folder.svg", 18., theme.accent)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                                    .text_size(crate::ui_typography::size(16.))
                                    .child("管理分组"),
                            )
                            .child(self.action(
                                "note-group-close",
                                "关闭",
                                Self::close_group_manager,
                                cx,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .flex_shrink_0()
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .flex_1()
                                    .h(px(34.))
                                    .flex()
                                    .items_center()
                                    .px_2()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(theme.canvas)
                                    .child(self.group_editor.clone()),
                            )
                            .child(self.action(
                                "note-group-save",
                                if self.renaming_group.is_some() {
                                    "保存名称"
                                } else {
                                    "新建分组"
                                },
                                Self::save_group,
                                cx,
                            ))
                            .children(self.renaming_group.is_some().then(|| {
                                self.action(
                                    "note-group-cancel-rename",
                                    "取消",
                                    |this, cx| {
                                        this.reset_group_editor(cx);
                                        cx.notify();
                                    },
                                    cx,
                                )
                            })),
                    )
                    .children(
                        self.group_error
                            .clone()
                            .map(|error| div().text_color(theme.danger).child(error)),
                    )
                    .child(groups),
            )
            .into_any_element()
    }

    pub(super) fn permanently_delete_group(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.notebook.groups.iter().any(|group| group.id == id) {
            cx.notify();
            return;
        }
        let prefix = format!("{}/", self.group_name(id));
        if self
            .notebook
            .groups
            .iter()
            .any(|g| g.name.starts_with(&prefix))
        {
            self.group_error = Some("请先移动或删除子分组".into());
            cx.notify();
            return;
        }
        self.notebook.groups.retain(|group| group.id != id);
        self.notebook.notes.retain(|note| note.group_id != id);
        self.prune_editors();
        self.move_confirm = None;
        self.export_confirm = None;
        if self.renaming_group.as_deref() == Some(id) {
            self.reset_group_editor(cx);
        }
        if self.group_filter.as_deref() == Some(id) {
            self.group_filter = None;
        }
        self.prune_checked();
        if self.current().is_none() {
            self.selected = self
                .visible_notes()
                .first()
                .map(|note| note.id.clone().into());
            self.bind_note(cx);
        }
        self.changed(cx);
        self.save(cx);
        self.group_focus_pending = true;
    }

    fn save_group(&mut self, cx: &mut Context<Self>) {
        let name = self.group_editor.read(cx).text().trim().to_string();
        let mut book = self.notebook.clone();
        if let Err(msg) = save_path(&mut book, &name, self.renaming_group.as_deref()) {
            self.group_error = Some(msg.into());
            cx.notify();
            return;
        }
        if let Err(error) = book.validate() {
            self.group_error = Some(error.to_string().into());
            cx.notify();
            return;
        }
        self.notebook = book;
        self.reset_group_editor(cx);
        self.changed(cx);
    }

    pub(super) fn move_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let ids = self.checked_visible_ids();
        if ids.is_empty() {
            return div().into_any_element();
        }
        let label = if ids.len() > 1 {
            format!("移动 {} 篇到", ids.len())
        } else {
            "移动到".into()
        };
        let selected: std::collections::HashSet<_> = ids.iter().collect();
        let groups: std::collections::HashSet<&str> = self
            .notebook
            .notes
            .iter()
            .filter(|note| selected.contains(&note.id))
            .map(|note| note.group_id.as_str())
            .collect();
        let current_group = if groups.len() == 1 {
            groups.into_iter().next().map(str::to_string)
        } else {
            None
        };
        div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_2()
            .px_5()
            .py_3()
            .flex_shrink_0()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.toolbar)
            .child(
                div()
                    .text_size(crate::ui_typography::size(11.5))
                    .text_color(theme.muted)
                    .child(label),
            )
            .children(self.group_list().into_iter().map(move |(group_id, name)| {
                let theme = self.theme;
                let selected = current_group.as_deref() == Some(group_id.as_str());
                let target_ids = ids.clone();
                let target_group_id = group_id.clone();
                let target_group_name = name.clone();
                div()
                    .id(SharedString::from(format!("note-move-{group_id}")))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .h(px(26.))
                    .px_3()
                    .rounded_full()
                    .border_1()
                    .border_color(if selected {
                        theme.accent.opacity(0.25)
                    } else {
                        theme.border.opacity(0.6)
                    })
                    .bg(if selected {
                        theme.accent_soft
                    } else {
                        theme.surface
                    })
                    .text_size(crate::ui_typography::size(12.))
                    .text_color(if selected { theme.accent } else { theme.text })
                    .hover(move |s| s.bg(theme.accent_soft))
                    .child(SharedString::from(name))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.move_open = false;
                        this.move_confirm = Some(PendingMove {
                            ids: target_ids.clone(),
                            group_id: target_group_id.clone(),
                            group_name: target_group_name.clone(),
                        });
                        cx.notify();
                    }))
            }))
            .into_any_element()
    }

    pub(super) fn move_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pending = self.move_confirm.as_ref()?;
        let count = pending.ids.len();
        let title = if count > 1 {
            format!("移动 {count} 篇笔记到分组？")
        } else {
            "移动笔记到分组？".into()
        };
        let explanation = format!(
            "所选的 {count} 篇笔记将移动到「{}」，之后仍可继续调整分组。",
            pending.group_name
        );
        Some(self.confirm_dialog(
            "note-move-dialog",
            "shell/folder.svg",
            false,
            title,
            "目标分组",
            pending.group_name.clone(),
            explanation,
            "移动",
            "note-move-cancel",
            "note-move-confirm",
            Self::cancel_move,
            Self::confirm_move,
            cx,
        ))
    }

    pub(super) fn cancel_move(&mut self, cx: &mut Context<Self>) {
        self.move_confirm = None;
        cx.notify();
    }

    pub(super) fn confirm_move(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.move_confirm.take() else {
            return;
        };
        let now = chrono::Utc::now();
        let selected: std::collections::HashSet<_> = pending.ids.into_iter().collect();
        for note in &mut self.notebook.notes {
            if selected.contains(&note.id) {
                note.group_id = pending.group_id.clone();
                note.updated_at = Some(now);
            }
        }
        self.checked.clear();
        self.move_open = false;
        self.group_filter = None;
        self.changed(cx);
    }
}

fn save_path(book: &mut Notebook, path: &str, rename: Option<&str>) -> Result<(), &'static str> {
    let parts = path.split('/').map(str::trim).collect::<Vec<_>>();
    if parts.len() > 6 || parts.iter().any(|p| p.is_empty()) {
        return Err("分组路径最多六层，每层名称不能为空");
    }
    let name = parts.join("/");
    if let Some(id) = rename {
        let old = book
            .groups
            .iter()
            .find(|g| g.id == id)
            .ok_or("分组不存在")?
            .name
            .clone();
        let prefix = format!("{old}/");
        if name.starts_with(&prefix) {
            return Err("不能将分组移入自身");
        }
        for g in &mut book.groups {
            if g.id == id {
                g.name = name.clone();
            } else if let Some(tail) = g.name.strip_prefix(&prefix) {
                g.name = format!("{name}/{tail}");
                if g.name.matches('/').count() >= 6 {
                    return Err("子分组路径超过六层");
                }
            }
        }
    }
    for end in 1..=parts.len() {
        let name = parts[..end].join("/");
        if book.groups.iter().any(|g| g.name == name) {
            if end == parts.len() && rename.is_none() {
                return Err("该分组已存在");
            }
            continue;
        }
        book.groups.push(NoteGroup {
            id: uuid::Uuid::new_v4().to_string(),
            name,
        });
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rename_tree_preserves_ids() {
        let mut b = Notebook::default();
        save_path(&mut b, "工作/设计/验收", None).unwrap();
        let id = b.groups[0].id.clone();
        let leaf = b.groups[2].id.clone();
        assert!(save_path(&mut b, "工作/设计", Some(&id)).is_err());
        save_path(&mut b, "归档/工作", Some(&id)).unwrap();
        assert!(
            b.groups
                .iter()
                .any(|g| g.name == "归档/工作/设计/验收" && g.id == leaf)
        );
        b.validate().unwrap();
    }
}
