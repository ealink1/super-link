//! Keep only the per-install Inno Setup files. The signed ZIP supplies the
//! application and icon. Never copy old application code over a new package.
use std::{fs, io, path::Path};

fn inno_file(name: &str) -> bool {
    let Some((stem, extension)) = name.split_once('.') else {
        return false;
    };
    stem.strip_prefix("unins")
        .is_some_and(|n| n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit()))
        && matches!(extension, "exe" | "dat" | "msg")
}

pub(super) fn preserve(backup: &Path, target: &Path) -> io::Result<()> {
    for entry in fs::read_dir(backup)? {
        let entry = entry?;
        let name = entry.file_name();
        if !inno_file(&name.to_string_lossy().to_ascii_lowercase()) {
            continue;
        }
        if !entry.file_type()?.is_file() {
            return Err(io::Error::other("卸载文件不是普通文件"));
        }
        let mut source = fs::File::open(entry.path())?;
        let mut output = fs::File::create_new(target.join(name))?;
        io::copy(&mut source, &mut output)?;
        output.sync_all()?;
    }
    Ok(())
}

// Portable ZIPs must never update another installation's Settings entry.
#[cfg(windows)]
pub(super) fn record_version(target: &Path, version: &str) -> io::Result<()> {
    use winreg::{
        RegKey,
        enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE},
    };
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{D7106E93-B1AC-4CDF-B73C-A2506E7B37D1}_is1";
    let key = match RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(KEY, KEY_READ | KEY_SET_VALUE)
    {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    };
    let location: std::ffi::OsString = key.get_value("InstallLocation")?;
    if fs::canonicalize(location)? == fs::canonicalize(target)? {
        key.set_value("DisplayVersion", &version)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_only_installer_files_and_leaves_rollback_intact() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("旧版本 1");
        let new = dir.path().join("SuperLink");
        fs::create_dir(&old).unwrap();
        fs::create_dir(&new).unwrap();
        for name in [
            "unins000.exe",
            "unins000.dat",
            "unins001.msg",
            "unins000.exe.bak",
            "uninsXYZ.exe",
            "superlink.exe",
            "superlink.ico",
        ] {
            fs::write(old.join(name), "old").unwrap();
        }
        fs::write(new.join("superlink.ico"), "new").unwrap();
        preserve(&old, &new).unwrap();
        assert_eq!(fs::read_dir(&new).unwrap().count(), 4);
        assert_eq!(fs::read(new.join("superlink.ico")).unwrap(), b"new");
        assert_eq!(fs::read(old.join("unins000.exe")).unwrap(), b"old");
        assert_eq!(fs::read(new.join("unins000.dat")).unwrap(), b"old");
        assert!(preserve(&old, &new).is_err());
    }
}
