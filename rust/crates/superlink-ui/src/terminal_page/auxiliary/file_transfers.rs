use super::*;

impl TerminalPage {
    pub(super) fn upload_file(&mut self, cx: &mut Context<Self>) {
        if !self.can_upload_files() {
            return;
        }
        let generation = self.generation;
        let job = self.auxiliary.file_job;
        let picker = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("上传文件".into()),
        });
        cx.spawn(async move |this, cx| {
            let paths = match picker.await {
                Ok(Ok(Some(paths))) if !paths.is_empty() => paths,
                _ => return,
            };
            let _ = this.update(cx, |this, cx| {
                if this.generation == generation && this.auxiliary.file_job == job {
                    this.upload_paths(paths, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn can_upload_files(&self) -> bool {
        !self.auxiliary.busy && self.transport.is_some() && !self.auxiliary.loaded_path.is_empty()
    }

    pub(super) fn upload_paths(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        if !self.can_upload_files() {
            return;
        }
        if paths.is_empty() || paths.len() > superlink_terminal::MAX_UPLOAD_FILES {
            self.auxiliary.file_error = Some(format!(
                "每次可上传 1–{} 个文件",
                superlink_terminal::MAX_UPLOAD_FILES
            ));
            cx.notify();
            return;
        }
        let directory = self.auxiliary.loaded_path.clone();
        let progress = self.auxiliary.progress.clone();
        self.auxiliary.file_warning = None;
        self.auxiliary.file_notice = None;
        self.file_operation(
            move |sftp, cancel| {
                let options = TransferOptions {
                    cancel: cancel.clone(),
                    ..Default::default()
                }
                .with_progress(move |bytes| {
                    progress.store(bytes, Ordering::Relaxed);
                });
                sftp.upload_files(&paths, &directory, &options)
                    .map(FileResult::Uploaded)
            },
            cx,
        );
    }

    pub(super) fn download_file(&mut self, cx: &mut Context<Self>) {
        if self.auxiliary.busy
            || self.transport.is_none()
            || !self.selected_file().is_some_and(|f| !f.directory)
        {
            return;
        }
        let generation = self.generation;
        let job = self.auxiliary.file_job;
        let Some(source) = self.selected_path(cx) else {
            return;
        };
        let name = self.auxiliary.selected.clone().unwrap_or_default();
        let picker = cx.prompt_for_new_path(&superlink_app::data_root(), Some(&name));
        cx.spawn(async move |this, cx| {
            let destination = match picker.await {
                Ok(Ok(Some(p))) => p,
                _ => return,
            };
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation
                    || this.auxiliary.file_job != job
                    || this.auxiliary.busy
                {
                    return;
                }
                let progress = this.auxiliary.progress.clone();
                progress.store(0, Ordering::Relaxed);
                this.file_operation(
                    move |sftp, cancel| {
                        let options = TransferOptions {
                            cancel: cancel.clone(),
                            ..Default::default()
                        }
                        .with_progress(move |n| {
                            progress.store(n, Ordering::Relaxed);
                        });
                        sftp.download(&source, &destination, &options).map(|n| {
                            FileResult::Done(format!("已下载 {}", file_controls::bytes(n as i64)))
                        })
                    },
                    cx,
                );
            });
        })
        .detach();
    }
}
