use super::*;

impl SuperLinkApp {
    pub(super) fn start_database_export(
        &mut self,
        draft: Draft,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        if self.database_export.busy() || self.quitting {
            return;
        }
        self.database_export.archive();
        let cancel = superlink_app::QueryCancel::new();
        let id = uuid::Uuid::new_v4();
        let progress = Arc::new(Mutex::new(Progress {
            phase: "准备导出".into(),
            ..Default::default()
        }));
        self.database_export.active = Some(Task {
            id,
            cancel: cancel.clone(),
            progress: progress.clone(),
            draft: draft.clone(),
            path: path.clone(),
            started: chrono::Local::now(),
            clock: std::time::Instant::now(),
            cancelling: false,
        });
        let service = self.service.clone();
        let queries = self.queries.clone();
        let task = cx.background_executor().spawn(async move {
            let credentials =
                read_credentials(&service, &draft.profile).map_err(|e| e.to_string())?;
            let mut report = |snapshot: &Progress| {
                *progress.lock().unwrap_or_else(|e| e.into_inner()) = snapshot.clone()
            };
            if draft.databases.is_some() {
                batch::export_databases(&queries, &credentials, &draft, &path, &cancel, &mut report)
            } else if let Some(table) = &draft.table {
                queries.export_table_selected(
                    &credentials,
                    TableRequest {
                        profile: &draft.profile,
                        scope: &draft.database,
                        table,
                        path: &path,
                        mode: draft.mode,
                        format: draft.format,
                        options: draft.options,
                    },
                    &draft.selection,
                    &cancel,
                    Some(&mut report),
                )
            } else {
                queries.export_selected(
                    &credentials,
                    Request {
                        profile: &draft.profile,
                        scope: &draft.database,
                        path: &path,
                        mode: draft.mode,
                    },
                    (draft.options, &draft.selection),
                    &cancel,
                    Some(&mut report),
                )
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if !this
                    .database_export
                    .active
                    .as_ref()
                    .is_some_and(|task| task.id == id)
                {
                    return;
                }
                let task = this.database_export.active.take().expect("matched task");
                let mut progress = task
                    .progress
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                let (outcome, error) = match result {
                    Ok(summary) => {
                        progress.completed_tables = summary.tables;
                        progress.rows = summary.rows;
                        progress.done = true;
                        (Outcome::Success, None)
                    }
                    Err(_) if task.cancel.is_cancelled() => (Outcome::Cancelled, None),
                    Err(error) => (Outcome::Failed, Some(error)),
                };
                this.database_export.last = Some(Record {
                    format: task.draft.format,
                    database: task.draft.target(),
                    connection: task.draft.profile.name,
                    mode: task.draft.mode,
                    path: task.path,
                    started: task.started,
                    elapsed: task.clock.elapsed(),
                    outcome,
                    progress,
                    error,
                });
                this.notice = Some(format!("导出{}", outcome.label()).into());
                cx.notify();
            });
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(150))
                    .await;
                if !this
                    .update(cx, |this, cx| {
                        if !this
                            .database_export
                            .active
                            .as_ref()
                            .is_some_and(|task| task.id == id)
                        {
                            return false;
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    pub(super) fn cancel_database_export(&mut self, cx: &mut Context<Self>) {
        if let Some(task) = self.database_export.active.as_mut()
            && !task.cancelling
        {
            task.cancelling = true;
            let cancel = task.cancel.clone();
            cx.background_executor()
                .spawn(async move {
                    cancel.cancel();
                })
                .detach();
        }
        cx.notify();
    }
}
