use super::*;

fn conflict_copies(
    local: &Notebook,
    remote: &Notebook,
) -> Result<(Notebook, Option<String>), String> {
    let disk: std::collections::HashMap<_, _> = remote.notes.iter().map(|n| (&n.id, n)).collect();
    let mut book = remote.clone();
    let mut first = None;
    for n in &local.notes {
        let other = disk.get(&n.id).copied();
        if other == Some(n) || n.deferred.is_some() {
            continue;
        }
        let mut copy = n.clone();
        copy.id = uuid::Uuid::new_v4().to_string();
        copy.title = format!("冲突副本 · {}", n.title)
            .chars()
            .take(200)
            .collect();
        copy.deleted = false;
        if !book.groups.iter().any(|g| g.id == copy.group_id) {
            copy.group_id.clear();
        }
        first.get_or_insert(copy.id.clone());
        book.notes.push(copy);
    }
    book.validate().map_err(|e| e.to_string())?;
    Ok((book, first))
}

impl NotePage {
    pub(super) fn compare(&mut self, cx: &mut Context<Self>) {
        let svc = self.service.clone();
        let job = cx.background_executor().spawn(async move { svc.load() });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |p, cx| {
                match result {
                    Ok(book) => {
                        p.desk.incoming = Some(book);
                        p.desk.panel = Some(Panel::Conflict);
                        p.desk.index = 0;
                    }
                    Err(e) => p.error = Some(e.to_string().into()),
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn history(&mut self, cx: &mut Context<Self>) {
        if self.dirty || self.pending_save.is_some() {
            self.save(cx);
            self.error = Some("请在当前修改保存完成后查看历史版本".into());
            cx.notify();
            return;
        }
        let Some(id) = self.selected.clone() else {
            return;
        };
        let selected = id.clone();
        let svc = self.service.clone();
        let job = cx
            .background_executor()
            .spawn(async move { svc.history(&id) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |p, cx| {
                if p.selected.as_ref() != Some(&selected) || p.closing || p.dirty {
                    return;
                }
                match result {
                    Ok(rows) if rows.is_empty() => {
                        p.notice = Some("此笔记暂无历史版本".into());
                        p.desk.panel = None;
                    }
                    Ok(rows) => {
                        p.desk.versions = rows;
                        p.desk.index = 0;
                        p.desk.panel = Some(Panel::History);
                    }
                    Err(e) => p.error = Some(e.to_string().into()),
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn backup(&mut self, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_new_path(&superlink_app::data_root(), Some("SuperLink.slnotes"));
        let svc = self.service.clone();
        let book = self.notebook.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = picker.await else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move { svc.backup(&path, book) })
                .await;
            let _ = this.update(cx, |p, cx| {
                match result {
                    Ok(()) => {
                        p.notice = Some("已导出加密备份 · 还原需要原工作区密钥".into());
                        p.desk.panel = None;
                    }
                    Err(e) => p.error = Some(e.to_string().into()),
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn restore(&mut self, legacy: bool, cx: &mut Context<Self>) {
        if self.dirty || self.pending_save.is_some() || (legacy && !self.loaded) {
            self.error = Some("请先完成当前保存".into());
            cx.notify();
            return;
        }
        let picker = (!legacy).then(|| {
            cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("选择本机或跨设备加密备份".into()),
            })
        });
        let revision = self.notebook.revision;
        let svc = self.service.clone();
        cx.spawn(async move |this, cx| {
            let path = if let Some(picker) = picker {
                let Ok(Ok(Some(mut paths))) = picker.await else {
                    return;
                };
                let Some(path) = paths.pop() else { return };
                Some(path)
            } else {
                None
            };
            let source = path.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    if let Some(path) = path {
                        svc.open_backup(&path).map(Some)
                    } else {
                        svc.legacy()
                    }
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                if p.dirty || p.notebook.revision != revision || p.closing {
                    p.error = Some("笔记已更改，请重新选择备份".into());
                } else {
                    match result {
                        Ok(Some(book)) => {
                            if p.loaded && book.revision != revision {
                                p.error = Some("磁盘笔记已更改，请先重新载入".into());
                                cx.notify();
                                return;
                            }
                            p.desk.index = 0;
                            p.desk.incoming = Some(book);
                            p.desk.panel = Some(Panel::Restore);
                        }
                        Err(superlink_app::NotebookError::NeedsPassword) => {
                            if let Some(path) = source {
                                p.prompt_transfer(path, false, cx);
                            }
                        }
                        Ok(None) => p.error = Some("没有可用的迁移前快照".into()),
                        Err(e) => {
                            p.error = Some(format!("还原失败，请检查备份和工作区密钥 · {e}").into())
                        }
                    }
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn accept_version(&mut self, cx: &mut Context<Self>) {
        match self.desk.panel {
            Some(Panel::History) => {
                let Some(version) = self.desk.versions.get(self.desk.index).cloned() else {
                    return;
                };
                if let Some(n) = self
                    .current_mut()
                    .filter(|n| !n.deleted && n.id == version.id && n.deferred.is_none())
                {
                    n.title = version.title;
                    n.tags = version.tags;
                    n.body = version.body;
                    n.updated_at = Some(chrono::Utc::now());
                    let row = n.clone();
                    self.query.refresh(&row);
                    self.bind_note(cx);
                } else {
                    return;
                }
            }
            Some(Panel::Conflict) => {
                let Some(remote) = &self.desk.incoming else {
                    return;
                };
                match conflict_copies(&self.notebook, remote) {
                    Ok((book, first)) => {
                        self.desk.conflict = false;
                        self.install(book, cx);
                        if let Some(id) = first {
                            self.select(&id, cx);
                        }
                    }
                    Err(e) => {
                        self.error = Some(e.into());
                        cx.notify();
                        return;
                    }
                }
            }
            Some(Panel::Draft | Panel::Restore) => {
                let Some(book) = self.desk.incoming.take() else {
                    return;
                };
                if (self.loaded && self.notebook.revision != book.revision) || self.dirty {
                    return;
                }
                self.desk.restoring = self.desk.panel == Some(Panel::Restore);
                self.install(book, cx);
            }
            _ => return,
        }
        self.desk.incoming = None;
        self.desk.versions.clear();
        self.desk.panel = None;
        self.changed(cx);
        self.save(cx);
    }

    fn dismiss_version(&mut self, cx: &mut Context<Self>) {
        if self.desk.panel == Some(Panel::Draft) {
            let service = self.service.clone();
            let task = cx
                .background_executor()
                .spawn(async move { service.discard_draft() });
            cx.spawn(async move |this, cx| {
                let res = task.await;
                let _ = this.update(cx, |p, cx| {
                    if let Err(e) = res {
                        p.error = Some(e.to_string().into())
                    } else {
                        p.desk.panel = None;
                        p.desk.incoming = None;
                    }
                    cx.notify()
                });
            })
            .detach();
            return;
        }
        self.desk.panel = None;
        self.desk.incoming = None;
        self.desk.versions.clear();
        cx.notify()
    }

    pub(super) fn version_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = self.theme;
        let panel = self.desk.panel;
        let (title, ok, cancel) = match panel {
            Some(Panel::Draft) => ("检测到异常退出前的草稿", "恢复草稿", "丢弃草稿"),
            Some(Panel::History) => ("历史版本 · 恢复正文、标题与标签", "恢复此版本", "取消"),
            Some(Panel::Conflict) => (
                "保存冲突 · 保留磁盘版本，为已加载的不同笔记另建副本。未加载的正文和分组以磁盘为准",
                "保留副本",
                "返回编辑",
            ),
            _ => (
                "还原将替换当前全部笔记、分组与回收站，缺失项及其历史将永久删除。请先备份。",
                "确认替换",
                "取消",
            ),
        };
        let mut row = div().flex().items_center().flex_wrap().gap_2();
        let current = self.current();
        let mut left = current;
        let mut right = self.desk.versions.get(self.desk.index);
        let mut count = self.desk.versions.len();
        if let Some(book) = &self.desk.incoming {
            if panel == Some(Panel::Conflict) {
                let disk: std::collections::HashMap<_, _> =
                    book.notes.iter().map(|n| (&n.id, n)).collect();
                let conflicts: Vec<_> = self
                    .notebook
                    .notes
                    .iter()
                    .filter(|n| n.deferred.is_none() && disk.get(&n.id) != Some(n))
                    .collect();
                count = conflicts.len();
                left = conflicts.get(self.desk.index).copied();
                right = left.and_then(|n| book.notes.iter().find(|o| o.id == n.id));
            } else {
                count = book.notes.len();
                right = book.notes.get(self.desk.index);
                left = right.and_then(|n| self.notebook.notes.iter().find(|o| o.id == n.id));
                row = row.child(format!("共 {} 篇 · {} 个分组", count, book.groups.len()));
            }
        }
        if count > 1 {
            row = row
                .child(self.action(
                    "v-prev",
                    "上一项",
                    move |p, cx| {
                        p.desk.index = (p.desk.index + count - 1) % count;
                        cx.notify()
                    },
                    cx,
                ))
                .child(format!("{} / {}", self.desk.index + 1, count))
                .child(self.action(
                    "v-next",
                    "下一项",
                    move |p, cx| {
                        p.desk.index = (p.desk.index + 1) % count;
                        cx.notify()
                    },
                    cx,
                ));
        }
        let pane = |label: &'static str, n: Option<&Note>| {
            let mut pane = div()
                .id(label)
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .p_4()
                .rounded_lg()
                .bg(theme.surface)
                .overflow_y_scroll()
                .child(div().mb_2().text_color(theme.accent).child(label));
            if let Some(n) = n {
                pane = pane
                    .child(div().font_weight(FontWeight::BOLD).child(n.title.clone()))
                    .child(div().mb_3().text_color(theme.muted).child(format!(
                        "{} · {}",
                        stamp(n),
                        n.tags
                    )))
                    .child(n.deferred.as_ref().map_or_else(
                        || {
                            let mut end = n.body.len().min(32 << 10);
                            while !n.body.is_char_boundary(end) {
                                end -= 1;
                            }
                            if end < n.body.len() {
                                format!("{}\n… 仅显示前 32 KiB，恢复时使用完整正文", &n.body[..end])
                            } else {
                                n.body.clone()
                            }
                        },
                        |d| format!("摘要 · {}", d.summary),
                    ));
            } else {
                pane = pane.child("无对应笔记")
            }
            pane
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .p_5()
            .gap_3()
            .bg(theme.sidebar)
            .text_color(theme.text)
            .text_size(px(14.))
            .child(title)
            .children(
                self.error
                    .clone()
                    .map(|e| div().text_color(theme.danger).child(e)),
            )
            .child(row)
            .child(
                div()
                    .flex()
                    .gap_3()
                    .flex_1()
                    .min_h(px(0.))
                    .child(pane("当前窗口", left))
                    .child(pane(
                        if panel == Some(Panel::Conflict) {
                            "磁盘版本"
                        } else {
                            "待恢复版本"
                        },
                        right,
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .justify_end()
                    .child(self.action("v-cancel", cancel, Self::dismiss_version, cx))
                    .child(self.action("v-accept", ok, Self::accept_version, cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conflict_keeps_the_remote_and_the_edited_text() {
        let remote = Notebook {
            notes: vec![Note {
                id: "id".into(),
                title: "remote".into(),
                body: "disk".into(),
                ..Default::default()
            }],
            revision: 3,
            ..Default::default()
        };
        let mut local = remote.clone();
        local.notes[0].body = "edited".into();
        local.notes[0].group_id = "gone".into();
        let (result, id) = conflict_copies(&local, &remote).unwrap();
        assert_eq!(result.revision, 3);
        assert_eq!(result.notes[0], remote.notes[0]);
        assert_eq!(result.notes[1].id, id.unwrap());
        assert_eq!(result.notes[1].body, "edited");
        assert!(result.notes[1].group_id.is_empty());
        assert_eq!(conflict_copies(&remote, &remote).unwrap(), (remote, None));
    }
}
