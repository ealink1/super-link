//! Bounded batches shared by native file drops and the upload picker.
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use crate::{SftpClient, TerminalError, TransferOptions, error::Result, files::remote_join};

pub const MAX_UPLOAD_FILES: usize = 100;

#[derive(Debug)]
pub struct UploadFailure {
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Default)]
pub struct UploadReport {
    pub uploaded: usize,
    pub uploaded_bytes: u64,
    pub failures: Vec<UploadFailure>,
    pub cancelled: bool,
}

impl SftpClient {
    /// Uploads ordinary files sequentially, never overwriting existing names.
    /// Each failed file is reported and other files continue; cancellation stops
    /// the batch and the existing upload implementation removes its staging file.
    pub fn upload_files(
        &self,
        sources: &[PathBuf],
        directory: &str,
        options: &TransferOptions,
    ) -> Result<UploadReport> {
        if sources.is_empty() || sources.len() > MAX_UPLOAD_FILES {
            return Err(TerminalError::Validation(format!(
                "每次请选择 1–{MAX_UPLOAD_FILES} 个文件"
            )));
        }
        if options.cancel.is_cancelled() {
            return Ok(UploadReport {
                cancelled: true,
                ..Default::default()
            });
        }
        let directory = self.absolute_path(directory, &options.cancel)?;
        let mut report = UploadReport::default();
        let mut sent = 0u64;
        for source in sources {
            if options.cancel.is_cancelled() {
                report.cancelled = true;
                break;
            }
            let name = source.file_name().and_then(|name| name.to_str());
            let Some(name) = name.filter(|name| !name.is_empty()) else {
                report.failures.push(UploadFailure {
                    name: "无效文件名称".into(),
                    reason: "文件名称必须为有效的 UTF-8 文本".into(),
                });
                continue;
            };
            let latest = Arc::new(AtomicU64::new(0));
            let latest_for_progress = latest.clone();
            let callback = options.progress.clone();
            let base = sent;
            let transfer = options.clone().with_progress(move |bytes| {
                latest_for_progress.store(bytes, Ordering::Relaxed);
                if let Some(callback) = &callback {
                    callback(base.saturating_add(bytes));
                }
            });
            let result = self.upload(source, &remote_join(&directory, name), &transfer);
            sent = sent.saturating_add(latest.load(Ordering::Relaxed));
            match result {
                Ok(bytes) => {
                    report.uploaded += 1;
                    report.uploaded_bytes = report.uploaded_bytes.saturating_add(bytes);
                }
                Err(TerminalError::Cancelled) => {
                    report.cancelled = true;
                    break;
                }
                Err(error) => report.failures.push(UploadFailure {
                    name: name.chars().take(255).collect(),
                    reason: error.to_string().chars().take(300).collect(),
                }),
            }
        }
        Ok(report)
    }
}
