//! Bounded snapshot of disposable update packages, consumed only after health confirmation.
use std::{fs, io, path::PathBuf, time::SystemTime};

use crate::{Arch, Os, Version};

const MAX_ENTRIES: usize = 4096;

struct Entry {
    path: PathBuf,
    directory: bool,
    modified: SystemTime,
    length: u64,
}

/// Captured before launching the new application, so its next download is excluded.
/// Unknown files, symlinks, helpers, reports and state backups are never selected.
pub struct CleanupPlan {
    entries: Vec<Entry>,
}

impl CleanupPlan {
    pub fn capture(updates: &std::path::Path, version: &str) -> io::Result<Self> {
        let version = Version::parse(version)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid update version"))?;
        if !fs::symlink_metadata(updates)?.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid updates directory",
            ));
        }
        let mut entries = Vec::new();
        for item in fs::read_dir(updates)?.take(MAX_ENTRIES) {
            let item = item?;
            let metadata = fs::symlink_metadata(item.path())?;
            let name = item.file_name();
            let Some(name) = name.to_str() else { continue };
            let candidate = if metadata.is_dir() {
                // Legacy extraction directories are named with a full release version.
                full_version(name)
            } else if metadata.is_file() {
                archive_version(name)
            } else {
                None
            };
            if candidate.is_none_or(|candidate| candidate > version) {
                continue;
            }
            entries.push(Entry {
                path: item.path(),
                directory: metadata.is_dir(),
                modified: metadata.modified()?,
                length: metadata.len(),
            });
        }
        Ok(Self { entries })
    }

    /// Best effort: cleanup failure must never turn a healthy upgrade into a rollback.
    /// Returns the number of removal/inspection failures, without exposing file contents.
    pub fn remove(self) -> usize {
        let mut failures = 0;
        for entry in self.entries {
            let metadata = match fs::symlink_metadata(&entry.path) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(_) => {
                    failures += 1;
                    continue;
                }
            };
            if metadata.is_dir() != entry.directory
                || (!metadata.is_dir() && !metadata.is_file())
                || metadata.modified().ok() != Some(entry.modified)
                || metadata.len() != entry.length
            {
                continue;
            }
            let result = if entry.directory {
                fs::remove_dir_all(&entry.path)
            } else {
                fs::remove_file(&entry.path)
            };
            if result.is_err() {
                failures += 1;
            }
        }
        failures
    }
}

fn full_version(name: &str) -> Option<Version> {
    let core = name
        .strip_prefix('v')
        .unwrap_or(name)
        .split(['-', '+'])
        .next()?;
    if core.split('.').count() != 3 {
        return None;
    }
    Version::parse(name)
}

fn archive_version(name: &str) -> Option<Version> {
    let name = name.strip_prefix("SuperLink_")?.strip_suffix(".zip")?;
    let mut parts = name.rsplitn(3, '_');
    Arch::parse(parts.next()?)?;
    Os::parse(parts.next()?)?;
    full_version(parts.next()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_legacy_directories_and_used_zips_but_preserves_other_data() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "0.1.5",
            "0.1.30",
            "0.2.9",
            "0.3.0",
            "helper-token",
            "drivers",
            "123",
        ] {
            fs::create_dir(dir.path().join(name)).unwrap();
            fs::write(dir.path().join(name).join("data"), b"keep or remove").unwrap();
        }
        for name in [
            "SuperLink_0.2.8_darwin_arm64.zip",
            "SuperLink_0.2.9_windows_amd64.zip",
            "SuperLink_0.3.0_linux_arm64.zip",
            "SuperLink_0.2.9_darwin_arm64.zip.part",
            "other.zip",
            "last-update.json",
            "state-token.db",
        ] {
            fs::write(dir.path().join(name), b"data").unwrap();
        }
        assert_eq!(
            CleanupPlan::capture(dir.path(), "0.2.9").unwrap().remove(),
            0
        );
        for name in [
            "0.1.5",
            "0.1.30",
            "0.2.9",
            "SuperLink_0.2.8_darwin_arm64.zip",
            "SuperLink_0.2.9_windows_amd64.zip",
        ] {
            assert!(!dir.path().join(name).exists(), "{name}");
        }
        for name in [
            "0.3.0",
            "helper-token",
            "drivers",
            "123",
            "SuperLink_0.3.0_linux_arm64.zip",
            "SuperLink_0.2.9_darwin_arm64.zip.part",
            "other.zip",
            "last-update.json",
            "state-token.db",
        ] {
            assert!(dir.path().join(name).exists(), "{name}");
        }
    }

    #[test]
    fn dropping_plan_on_failed_upgrade_preserves_packages() {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("SuperLink_0.2.9_darwin_arm64.zip");
        fs::write(&zip, b"archive").unwrap();
        drop(CleanupPlan::capture(dir.path(), "0.2.9").unwrap());
        assert!(zip.exists());
    }

    #[test]
    fn preserves_files_created_or_changed_after_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("SuperLink_0.2.9_darwin_arm64.zip");
        fs::write(&zip, b"old").unwrap();
        let plan = CleanupPlan::capture(dir.path(), "0.2.9").unwrap();
        fs::write(&zip, b"replacement download").unwrap();
        fs::create_dir(dir.path().join("0.1.5")).unwrap();
        assert_eq!(plan.remove(), 0);
        assert_eq!(fs::read(zip).unwrap(), b"replacement download");
        assert!(dir.path().join("0.1.5").exists());
    }

    #[cfg(unix)]
    #[test]
    fn never_follows_symlinks_including_replacements() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let keep = outside.path().join("keep");
        fs::write(&keep, b"data").unwrap();
        symlink(outside.path(), dir.path().join("0.1.5")).unwrap();
        let zip = dir.path().join("SuperLink_0.2.9_darwin_arm64.zip");
        fs::write(&zip, b"archive").unwrap();
        let plan = CleanupPlan::capture(dir.path(), "0.2.9").unwrap();
        fs::remove_file(&zip).unwrap();
        symlink(&keep, &zip).unwrap();
        assert_eq!(plan.remove(), 0);
        assert!(fs::symlink_metadata(zip).unwrap().is_symlink());
        assert!(
            fs::symlink_metadata(dir.path().join("0.1.5"))
                .unwrap()
                .is_symlink()
        );
        assert_eq!(fs::read(keep).unwrap(), b"data");
    }
}
