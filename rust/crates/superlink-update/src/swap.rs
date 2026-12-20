//! Keep a complete bundle reachable at the installation path during a swap.
use std::{io, path::Path};

#[cfg(any(target_os = "macos", target_os = "linux"))]
use rustix::fs::{CWD, RenameFlags, renameat_with};

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) fn move_directory(from: &Path, to: &Path) -> io::Result<()> {
    Ok(renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) fn replace(
    target: &Path,
    incoming: &Path,
    aside: &Path,
) -> Result<(), (io::Error, bool)> {
    let exchange = || renameat_with(CWD, target, CWD, incoming, RenameFlags::EXCHANGE);
    exchange().map_err(|e| (e.into(), false))?;
    // The previous bundle remains intact at incoming until its final rename.
    move_directory(incoming, aside).map_err(|e| (e, exchange().is_ok()))
}

// Windows scanners and exiting processes may still hold handles.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(super) fn move_directory(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    for delay in [50, 100, 200, 400, 800, 1000] {
        match std::fs::rename(from, to) {
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                std::thread::sleep(std::time::Duration::from_millis(delay))
            }
            result => return result,
        }
    }
    std::fs::rename(from, to)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(super) fn replace(
    target: &Path,
    incoming: &Path,
    aside: &Path,
) -> Result<(), (io::Error, bool)> {
    move_directory(target, aside).map_err(|e| (e, false))?;
    move_directory(incoming, target).map_err(|e| (e, move_directory(aside, target).is_ok()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn occupied_destination_keeps_both_bundles_and_existing_backup() {
        let dir = tempfile::tempdir().unwrap();
        let [current, candidate, occupied] = ["current", "candidate", "occupied"].map(|name| {
            let path = dir.path().join(name);
            fs::create_dir(&path).unwrap();
            fs::write(path.join("id"), name).unwrap();
            path
        });
        assert!(replace(&current, &candidate, &occupied).is_err());
        for path in [current, candidate, occupied] {
            assert_eq!(
                fs::read_to_string(path.join("id")).unwrap(),
                path.file_name().unwrap().to_str().unwrap()
            );
        }
    }
}
