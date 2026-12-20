//! First-launch health handshake between the new build and the update helper.
//!
//! After a replacement the helper launches the new bundle with `--health-file`
//! and `--health-token`; the new process writes that file once its window is up.
//! A missing or mismatched file means the update did not come up, so the helper
//! rolls back instead of trusting "the process is still alive".
use serde::{Deserialize, Serialize};
use std::path::Path;

const MAX_HEALTH_BYTES: u64 = 4096;
/// Poll interval while the helper waits for the handshake.
const POLL_MILLIS: u64 = 100;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    pub token: String,
    pub version: String,
    pub pid: u32,
}

impl Health {
    /// The running application's handshake for `token`.
    pub fn current(token: &str, version: &str) -> Self {
        Self {
            token: token.to_owned(),
            version: version.to_owned(),
            pid: std::process::id(),
        }
    }

    pub fn matches(&self, token: &str, version: &str) -> bool {
        self.token == token && self.version == version
    }
}

/// Writes the handshake atomically so the helper never reads a partial file.
/// A failure is reported to stderr by the caller but must not stop startup.
pub fn write(path: &Path, health: &Health) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "health file has no parent directory".to_string())?;
    let temporary = parent.join(format!(".health-{}", health.token));
    let raw = serde_json::to_vec(health).map_err(|error| error.to_string())?;
    std::fs::write(&temporary, raw).map_err(|error| error.to_string())?;
    std::fs::rename(&temporary, path).map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        error.to_string()
    })
}

/// Reads a handshake, rejecting anything larger than a few fields.
pub fn read(path: &Path) -> Option<Health> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_HEALTH_BYTES {
        return None;
    }
    let raw = std::fs::read(path).ok()?;
    if raw.len() as u64 > MAX_HEALTH_BYTES {
        return None;
    }
    serde_json::from_slice(&raw).ok()
}

/// Waits for a freshly launched build to confirm it came up.
///
/// Returns an error when the child exits early or the handshake does not
/// arrive within `timeout`; the caller then rolls back. A failed `try_wait`
/// also counts as failure because the child's state is unknown.
pub fn await_handshake(
    child: &mut std::process::Child,
    path: &Path,
    token: &str,
    version: &str,
    timeout: std::time::Duration,
) -> Result<(), String> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if child
            .try_wait()
            .map_err(|error| error.to_string())?
            .is_some()
        {
            return Err("新版本启动后提前退出".into());
        }
        if let Some(health) = read(path)
            && health.matches(token, version)
            && health.pid == child.id()
        {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("新版本未在限时内确认启动，已停止启动".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(POLL_MILLIS));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_matches() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("health.json");
        let health = Health::current("tok-1", "0.2.0");
        write(&path, &health).unwrap();
        let read_back = read(&path).unwrap();
        assert!(read_back.matches("tok-1", "0.2.0"));
        assert!(!read_back.matches("tok-2", "0.2.0"));
        assert!(!read_back.matches("tok-1", "0.1.0"));
        assert!(!path.with_file_name(".health-tok-1").exists());
    }

    #[test]
    fn rejects_oversized_and_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read(&dir.path().join("absent.json")).is_none());
        let path = dir.path().join("big.json");
        std::fs::write(&path, vec![b'x'; MAX_HEALTH_BYTES as usize + 1]).unwrap();
        assert!(read(&path).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn accepts_a_handshake_from_a_live_child() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("health.json");
        let mut child = std::process::Command::new("sh")
            .arg("-c")
            .arg(
                r#"printf '{"token":"tok","version":"0.3.0","pid":%s}' "$$" > "$1"; exec sleep 60"#,
            )
            .arg("health")
            .arg(&path)
            .spawn()
            .unwrap();
        let outcome = await_handshake(
            &mut child,
            &path,
            "tok",
            "0.3.0",
            std::time::Duration::from_secs(10),
        );
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(read(&path).unwrap().matches("tok", "0.3.0"));
        let _ = child.kill();
        let _ = child.wait();
    }

    #[cfg(unix)]
    #[test]
    fn rejects_a_child_that_exits_first() {
        let dir = tempfile::tempdir().unwrap();
        let mut child = std::process::Command::new("sh")
            .arg("-c")
            .arg("exit 1")
            .spawn()
            .unwrap();
        let outcome = await_handshake(
            &mut child,
            &dir.path().join("health.json"),
            "tok",
            "0.3.0",
            std::time::Duration::from_secs(2),
        );
        assert!(outcome.unwrap_err().contains("提前退出"));
    }

    #[cfg(unix)]
    #[test]
    fn ignores_handshake_from_another_process() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("health.json");
        write(&path, &Health::current("tok", "0.3.0")).unwrap();
        let mut child = std::process::Command::new("sleep")
            .arg("5")
            .spawn()
            .unwrap();
        let result = await_handshake(
            &mut child,
            &path,
            "tok",
            "0.3.0",
            std::time::Duration::from_millis(150),
        );
        assert!(result.is_err());
        assert!(child.try_wait().unwrap().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn times_out_without_a_handshake_and_kills_the_child() {
        let dir = tempfile::tempdir().unwrap();
        let mut child = std::process::Command::new("sh")
            .arg("-c")
            .arg("sleep 60")
            .spawn()
            .unwrap();
        let outcome = await_handshake(
            &mut child,
            &dir.path().join("health.json"),
            "tok",
            "0.3.0",
            std::time::Duration::from_millis(300),
        );
        assert!(outcome.unwrap_err().contains("限时"));
        assert!(child.try_wait().unwrap().is_some(), "child was not reaped");
    }
}
