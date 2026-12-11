//! Reads the helper's `last-update.json` report once so a failed or rolled-back
//! replacement is surfaced on the next launch.
use super::QueryCancel;
use serde::Deserialize;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const MAX_REPORT_BYTES: u64 = 16 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub version: String,
    pub success: bool,
    pub rolled_back: bool,
    pub message: String,
    #[serde(default)]
    pub backup: PathBuf,
}

fn read_outcome(path: &Path) -> Option<Outcome> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_REPORT_BYTES {
        return None;
    }
    let mut raw = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_REPORT_BYTES + 1)
        .read_to_end(&mut raw)
        .ok()?;
    if raw.len() as u64 > MAX_REPORT_BYTES {
        return None;
    }
    serde_json::from_slice(&raw).ok()
}

/// New applications also clean up after older helpers. The handshake alone is
/// insufficient: wait for this exact attempt's successful replacement report.
pub(crate) fn cleanup_after_health(
    updates: &Path,
    token: &str,
    version: &str,
    cleanup: Option<superlink_update::CleanupPlan>,
    cancel: &QueryCancel,
) {
    let Some(cleanup) = cleanup else { return };
    let deadline = Instant::now() + Duration::from_secs(5);
    while !cancel.is_cancelled() {
        for name in ["last-update.json", "last-update.json.reviewed"] {
            if let Some(outcome) = read_outcome(&updates.join(name))
                && outcome.version == version
                && outcome
                    .backup
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with(&format!(".backup-{token}")))
            {
                if outcome.success {
                    let _ = cleanup.remove();
                }
                return;
            }
        }
        if Instant::now() >= deadline {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Returns the report only when the last update failed; a successful one is
/// archived silently so the next failure starts from a clean file.
pub fn failed_report(root: &Path, cancel: &QueryCancel) -> Option<Outcome> {
    let path = root.join("updates/last-update.json");
    if cancel.is_cancelled() {
        return None;
    }
    let outcome = read_outcome(&path).or_else(|| {
        // Successful reports remain usable for retrying cleanup on later launches;
        // reviewed failures must never be displayed a second time.
        read_outcome(&path.with_extension("json.reviewed")).filter(|outcome| outcome.success)
    })?;
    // Catch historical packages on an ordinary launch, including upgrades
    // completed by a helper that predates cache cleanup.
    if outcome.success
        && superlink_update::Version::parse(&outcome.version)
            .zip(superlink_update::Version::parse(
                crate::updates::current_version(),
            ))
            .is_some_and(|(reported, current)| reported <= current)
        && !cancel.is_cancelled()
        && let Ok(cleanup) =
            superlink_update::CleanupPlan::capture(&root.join("updates"), &outcome.version)
    {
        let _ = cleanup.remove();
    }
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

    fn report(version: &str, token: &str, success: bool) -> String {
        serde_json::json!({"version":version,"success":success,"rolledBack":!success,
            "backup":format!("/Applications/SuperLink.app.backup-{token}"),"message":""})
        .to_string()
    }

    #[test]
    fn normal_startup_cleans_successful_legacy_updates() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), &report("0.2.0", "old", true));
        let updates = dir.path().join("updates");
        std::fs::create_dir(updates.join("0.1.5")).unwrap();
        let zip = updates.join("SuperLink_0.2.0_darwin_arm64.zip");
        std::fs::write(&zip, b"old zip").unwrap();
        assert!(failed_report(dir.path(), &QueryCancel::new()).is_none());
        assert!(!zip.exists());
        assert!(!updates.join("0.1.5").exists());
        std::fs::write(&zip, b"leftover from interrupted cleanup").unwrap();
        assert!(failed_report(dir.path(), &QueryCancel::new()).is_none());
        assert!(!zip.exists(), "archived success supports cleanup retry");
    }

    #[test]
    fn waits_for_this_attempts_success_from_an_old_helper() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), &report("0.2.10", "previous", true));
        let updates = dir.path().join("updates");
        let zip = updates.join("SuperLink_0.2.10_darwin_arm64.zip");
        std::fs::write(&zip, b"used zip").unwrap();
        let cleanup = superlink_update::CleanupPlan::capture(&updates, "0.2.10").unwrap();
        let worker_root = dir.path().to_owned();
        let worker_zip = zip.clone();
        let helper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            assert!(
                worker_zip.exists(),
                "stale success must not authorize cleanup"
            );
            let file = write(&worker_root, &report("0.2.10", "current", true));
            // The startup report reader can archive it before the health worker polls.
            std::fs::rename(&file, file.with_extension("json.reviewed")).unwrap();
        });
        cleanup_after_health(
            &updates,
            "current",
            "0.2.10",
            Some(cleanup),
            &QueryCancel::new(),
        );
        helper.join().unwrap();
        assert!(!zip.exists());
    }

    #[test]
    fn failed_or_cancelled_attempt_keeps_its_download() {
        for cancelled in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            write(dir.path(), &report("0.2.10", "current", cancelled));
            let updates = dir.path().join("updates");
            let zip = updates.join("SuperLink_0.2.10_darwin_arm64.zip");
            std::fs::write(&zip, b"used zip").unwrap();
            let cleanup = superlink_update::CleanupPlan::capture(&updates, "0.2.10").unwrap();
            let cancel = QueryCancel::new();
            if cancelled {
                cancel.cancel();
            }
            cleanup_after_health(&updates, "current", "0.2.10", Some(cleanup), &cancel);
            assert!(zip.exists());
        }
    }
}
