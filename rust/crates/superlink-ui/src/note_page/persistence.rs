use super::*;

pub(super) type PendingSave = async_channel::Receiver<Result<(), String>>;

impl NotePage {
    pub(super) fn changed(&mut self, cx: &mut Context<Self>) {
        if self.desk.recent.len() > self.notebook.notes.len() {
            self.prune_editors();
        }
        self.dirty = true;
        self.schedule_checkpoint(cx);
        self.notice = None;
        self.change = self.change.wrapping_add(1);
        let change = self.change;
        // Dropping the previous task cancels its timer, including during rapid typing.
        self.debounce = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(400))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.change == change {
                    this.save(cx);
                }
            });
        }));
        cx.notify();
    }

    fn schedule_checkpoint(&mut self, cx: &mut Context<Self>) {
        if self.desk.checkpoint.is_some() || self.desk.conflict {
            return;
        }
        self.desk.checkpoint = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(100))
                    .await;
                let Ok(Some((service, book, change))) = this.update(cx, |p, _| {
                    (p.dirty && !p.closing && !p.desk.conflict && p.pending_save.is_none())
                        .then(|| (p.service.clone(), p.notebook.clone(), p.change))
                }) else {
                    break;
                };
                let result = cx
                    .background_executor()
                    .spawn(async move { service.checkpoint(&book) })
                    .await;
                if !this
                    .update(cx, |p, cx| {
                        if result.is_err() && p.dirty && p.pending_save.is_none() {
                            p.save(cx);
                        }
                        p.change != change
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
            let _ = this.update(cx, |p, _| p.desk.checkpoint = None);
        }));
    }

    pub(super) fn save(&mut self, cx: &mut Context<Self>) {
        if !self.desk.conflict
            && !self.closing
            && self.loaded
            && self.dirty
            && self.pending_save.is_none()
        {
            self.start_save(cx);
        }
    }

    fn start_save(&mut self, cx: &mut Context<Self>) {
        let change = self.change;
        let snapshot = self.notebook.clone();
        let service = self.service.clone();
        let restoring = self.desk.restoring;
        let (done, pending) = async_channel::bounded(1);
        self.pending_save = Some(pending);
        let task = cx.background_executor().spawn(async move {
            let result = if restoring {
                service.restore_revision(&snapshot)
            } else {
                service.save_revision(&snapshot)
            };
            let bulk = snapshot
                .notes
                .iter()
                .filter(|n| n.deferred.is_none())
                .take(64)
                .count()
                == 64
                || snapshot.notes.iter().map(|n| n.body.len()).sum::<usize>() > 8 << 20;
            let index = result
                .as_ref()
                .ok()
                .filter(|_| bulk)
                .and_then(|rev| service.cached_index(*rev));
            (result, index)
        });
        cx.spawn(async move |this, cx| {
            let (result, index) = task.await;
            let _ = this.update(cx, |page, cx| {
                page.pending_save = None;
                match &result {
                    Ok(revision) => {
                        page.desk.restoring = false;
                        page.notebook.revision = *revision;
                        if page.current().is_some_and(|n| n.deferred.is_some()) {
                            page.fetch(cx);
                        }
                        page.error = None;
                        if page.change == change {
                            page.dirty = false;
                            if let Some(index) = index {
                                release_saved_bodies(
                                    &mut page.notebook,
                                    index,
                                    page.selected.as_ref().map(|id| id.as_ref()),
                                );
                            }
                            page.schedule_view(cx);
                        } else {
                            page.save(cx);
                        }
                    }
                    Err(error) => {
                        if error.conflict() {
                            page.desk.restoring = false;
                            page.desk.conflict = true;
                            page.compare(cx);
                        }
                        page.error =
                            Some(format!("保存失败，修改仍保留在当前窗口：{error}").into());
                        if page.change != change {
                            page.save(cx);
                        }
                    }
                }
                cx.notify();
            });
            // Signal only after the page has adopted the revision. A failure in
            // another quit step must leave the next save on the right revision.
            let _ = done.try_send(result.map(drop).map_err(|e| e.to_string()));
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn flush_for_quit(
        &mut self,
        cx: &mut Context<Self>,
    ) -> gpui::Task<Result<(), String>> {
        self.closing = true;
        self.desk.save_view = None;
        self.debounce = None;
        cx.notify();
        // Join an in-flight save, then write only if newer changes remain.
        // Never pin a worker on a condition variable waiting for another worker.
        cx.spawn(async move |this, cx| {
            loop {
                let pending = this
                    .update(cx, |page, cx| {
                        if page.pending_save.is_none() && page.dirty && page.loaded {
                            page.start_save(cx);
                        }
                        page.pending_save.clone()
                    })
                    .map_err(|_| "笔记窗口已关闭，无法确认保存".to_owned())?;
                let Some(pending) = pending else {
                    let task = this
                        .update(cx, |p, cx| p.persist_view(cx))
                        .map_err(|_| "笔记窗口已关闭".to_owned())?;
                    return task.await;
                };
                pending
                    .recv()
                    .await
                    .map_err(|_| "笔记保存任务中断".to_owned())??;
            }
        })
    }
}

// Only release rows validated by this exact save. The active editor and any
// later edits must stay live, including a selection made during the write.
fn release_saved_bodies(book: &mut Notebook, index: Notebook, selected: Option<&str>) {
    if book.revision != index.revision {
        return;
    }
    for (n, row) in book.notes.iter_mut().zip(index.notes) {
        if n.id == row.id && Some(n.id.as_str()) != selected && row.deferred.is_some() {
            n.body = String::new();
            n.deferred = row.deferred;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bulk_release_keeps_selection_and_rejects_stale_rows() {
        let mut book = Notebook {
            revision: 7,
            notes: ["a", "b"]
                .map(|id| Note {
                    id: id.into(),
                    body: "文".into(),
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        };
        let mut index = book.clone();
        for n in &mut index.notes {
            n.body.clear();
            n.deferred = Some(superlink_domain::note::BodyInfo {
                bytes: 3,
                encoded_bytes: 3,
                ..Default::default()
            });
        }
        index.revision = 6;
        release_saved_bodies(&mut book, index.clone(), Some("b"));
        assert_eq!(book.notes[0].body, "文");
        index.revision = 7;
        release_saved_bodies(&mut book, index, Some("b"));
        assert!(book.notes[0].body.is_empty() && book.notes[0].deferred.is_some());
        assert_eq!(book.notes[1].body, "文");
        assert!(book.notes[1].deferred.is_none());
    }
}
