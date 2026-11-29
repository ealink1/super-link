//! Reads the helper's `last-update.json` report once so a failed or rolled-back
//! replacement is surfaced on the next launch.
use super::QueryCancel;
use serde::Deserialize;
use std::path::Path;

const MAX_REPORT_BYTES: u64 = 16 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub version: String,
    pub success: bool,
    pub rolled_back: bool,
    pub message: String,
}

/// Returns the report only when the last update failed; a successful one is
/// archived silently so the next failure starts from a clean file.
pub fn failed_report(root: &Path, cancel: &QueryCancel) -> Option<Outcome> {
    let path = root.join("updates/last-update.json");
    let metadata = std::fs::metadata(&path).ok()?;
    if metadata.len() > MAX_REPORT_BYTES || cancel.is_cancelled() {
        return None;
    }
    let raw = std::fs::read(&path).ok()?;
    let outcome: Outcome = serde_json::from_slice(&raw).ok()?;
    let _ = std::fs::rename(&path, path.with_extension("json.reviewed"));
    (!outcome.success).then_some(outcome)
}

impl Outcome {
    pub fn summary(&self) -> String {
        let mut text = format!("应用更新未成功。目标版本：{}。", self.version);
        if self.rolled_back {
            text.push_str("已恢复旧版本。");
        }
        if !self.message.is_empty() {
            text.push_str("原因：");
            text.push_str(&self.message);
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, raw: &str) -> std::path::PathBuf {
        let path = dir.join("updates");
        std::fs::create_dir_all(&path).unwrap();
        let file = path.join("last-update.json");
        std::fs::write(&file, raw).unwrap();
        file
    }

    #[test]
    fn reports_failures_and_archives_them() {
        let dir = tempfile::tempdir().unwrap();
        let file = write(
            dir.path(),
            r#"{"version":"0.3.0","success":false,"rolledBack":true,"backup":"/b","message":"locked","time":"2026-11-29T00:00:00Z"}"#,
        );
        let report = failed_report(dir.path(), &QueryCancel::new()).unwrap();
        assert!(report.rolled_back);
        assert!(report.summary().contains("已恢复旧版本"));
        assert!(!file.exists());
        assert!(file.with_extension("json.reviewed").exists());
    }

    #[test]
    fn skips_successful_and_missing_reports() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            r#"{"version":"0.3.0","success":true,"rolledBack":false,"backup":"/b","message":"","time":"2026-11-29T00:00:00Z"}"#,
        );
        assert!(failed_report(dir.path(), &QueryCancel::new()).is_none());
        assert!(failed_report(dir.path().join("absent").as_path(), &QueryCancel::new()).is_none());
    }

    #[test]
    fn rejects_oversized_reports() {
        let dir = tempfile::tempdir().unwrap();
        let padding = "x".repeat(MAX_REPORT_BYTES as usize);
        write(
            dir.path(),
            &format!(
                r#"{{"version":"0.3.0","success":false,"rolledBack":false,"backup":"/b","message":"{padding}","time":"2026-11-29T00:00:00Z"}}"#
            ),
        );
        assert!(failed_report(dir.path(), &QueryCancel::new()).is_none());
    }
}
