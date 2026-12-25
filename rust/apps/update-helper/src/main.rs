#[cfg(any(windows, test))]
mod installer;

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use superlink_update::{ApplyRequest, UpdateError};

/// How an older (Fyne) build launches its helper. The request file already
/// carries `parentPid`, `dataRoot`, `healthFile` and `report`, so no extra
/// arguments are needed; accepting it lets 0.1.x installs upgrade in place.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoRequest {
    target: PathBuf,
    stage: PathBuf,
    backup: PathBuf,
    token: String,
    version: String,
    parent_pid: i64,
    data_root: PathBuf,
    health_file: PathBuf,
    report: PathBuf,
    #[serde(default)]
    state_backup: Option<PathBuf>,
}

/// Both invocation styles, normalised to the one this helper implements.
struct Invocation {
    path: PathBuf,
    request: ApplyRequest,
    pid: usize,
    root: PathBuf,
    health: PathBuf,
    report: PathBuf,
}

fn invocation(args: &[std::ffi::OsString]) -> Result<Invocation, String> {
    match args {
        // Current: update-helper REQUEST PARENT_PID DATA_ROOT
        [path, pid, root] if !path.to_string_lossy().starts_with("--") => {
            let path = PathBuf::from(path);
            let request: ApplyRequest = read_request(&path)?;
            let pid = pid
                .to_str()
                .ok_or("父进程编号无效")?
                .parse::<usize>()
                .map_err(|_| "父进程编号无效".to_string())?;
            let root = std::fs::canonicalize(PathBuf::from(root)).map_err(|e| e.to_string())?;
            let health = root
                .join("updates")
                .join(format!("health-{}.json", request.token));
            let report = root.join("updates/last-update.json");
            Ok(Invocation {
                path,
                request,
                pid,
                root,
                health,
                report,
            })
        }
        // Fyne 0.1.x: update-helper --request REQUEST
        [flag, path] if flag == "--request" => {
            let path = PathBuf::from(path);
            let raw = read_raw(&path)?;
            let go: GoRequest = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
            let request = ApplyRequest {
                target: go.target,
                stage: go.stage,
                backup: go.backup,
                token: go.token,
                version: go.version,
                state: go
                    .state_backup
                    .map(|backup| superlink_update::StateRestore {
                        source: go.data_root.join("state.sqlite"),
                        backup,
                    }),
            };
            let pid = usize::try_from(go.parent_pid).map_err(|_| "父进程编号无效".to_string())?;
            let root = std::fs::canonicalize(&go.data_root).map_err(|e| e.to_string())?;
            Ok(Invocation {
                path,
                request,
                pid,
                root,
                health: go.health_file,
                report: go.report,
            })
        }
        _ => Err("usage: update-helper --request REQUEST | REQUEST PARENT_PID DATA_ROOT".into()),
    }
}

fn read_raw(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let metadata = std::fs::metadata(path)
        .map_err(|e| format!("读取更新请求 {} 失败：{e}", path.display()))?;
    if metadata.len() > 64 << 10 {
        return Err("更新请求超过大小限制".into());
    }
    std::fs::read(path).map_err(|e| format!("读取更新请求 {} 失败：{e}", path.display()))
}

fn read_request(path: &std::path::Path) -> Result<ApplyRequest, String> {
    serde_json::from_slice(&read_raw(path)?).map_err(|e| e.to_string())
}

fn run() -> Result<(), String> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let Invocation {
        path,
        mut request,
        pid,
        root,
        health: health_file,
        report: report_path,
    } = invocation(&args)?;

    // `root` is canonical while the request path may still traverse a symlink
    // (e.g. /tmp on macOS), so compare canonical forms.
    let canonical = std::fs::canonicalize(&path).map_err(|e| e.to_string())?;
    if !canonical.starts_with(root.join("updates")) {
        return Err("更新请求不在当前工作区".into());
    }
    // Older launchers inherit the installation directory as their working
    // directory. Release its Windows directory handle before the swap.
    #[cfg(windows)]
    std::env::set_current_dir(&root).map_err(|e| e.to_string())?;
    let mut system = sysinfo::System::new();
    let parent = sysinfo::Pid::from(pid);
    let started = Instant::now();
    loop {
        if system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[parent])) == 0 {
            break;
        }
        match system.process(parent) {
            None => break,
            Some(process) => {
                if process
                    .exe()
                    .and_then(|exe| std::fs::canonicalize(exe).ok())
                    .is_none_or(|exe| !exe.starts_with(&request.target))
                {
                    return Err("父进程不属于更新目标".into());
                }
            }
        }
        if started.elapsed() > Duration::from_secs(120) {
            return Err("等待应用退出超时，未替换安装包".into());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let lease = superlink_infra::WorkspaceLease::acquire(&root)?;
    if let Some(report) =
        superlink_update::recover_interrupted(&request).map_err(|e| e.to_string())?
    {
        report.write(&report_path).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(path);
        return Err(report.message);
    }
    superlink_update::validate_request(&request).map_err(|e| e.to_string())?;
    let state = superlink_infra::state::workspace_path(&root);
    // Older launchers supply their own destination, but their WAL needs the
    // same checkpoint as a current installation, including after a crash.
    if state.try_exists().map_err(|e| e.to_string())? {
        let connection = rusqlite::Connection::open_with_flags(
            &state,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
        )
        .map_err(|e| e.to_string())?;
        let busy: i64 = connection
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))
            .map_err(|e| e.to_string())?;
        if busy != 0 {
            return Err("工作区仍被其他进程占用，更新已停止".into());
        }
        drop(connection);
        let backup = request.state.take().map(|s| s.backup).unwrap_or_else(|| {
            root.join("updates")
                .join(format!("state-{}.db", request.token))
        });
        request = request.with_state(&state, backup);
    } else {
        request.state = None;
    }
    match std::fs::remove_file(&health_file) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("无法清理旧启动确认文件：{e}")),
    }
    // Snapshot before the new process can initiate another download. Consume
    // only after the health check and success report have both completed.
    let cleanup = superlink_update::CleanupPlan::capture(&root.join("updates"), &request.version);
    let report = superlink_update::apply_staged_guarded(
        &request,
        |request| {
            // Failure here follows the same rollback path as a failed handshake.
            #[cfg(windows)]
            installer::preserve(&request.backup, &request.target)
                .map_err(|e| UpdateError::Request(format!("无法保留卸载文件：{e}")))?;
            let package = superlink_update::read_package(&request.target)?;
            let executable = request.target.join(package.executable);
            drop(lease);
            let mut child = std::process::Command::new(executable)
                .current_dir(&request.target)
                .env("SUPERLINK_DATA_ROOT", &root)
                .arg("--data-root")
                .arg(&root)
                .arg("--health-file")
                .arg(&health_file)
                .arg("--health-token")
                .arg(&request.token)
                .spawn()
                .map_err(|e| UpdateError::Request(format!("启动更新应用失败：{e}")))?;
            // Wait for the new build's handshake rather than a fixed delay: a version
            // that dies after the swap, before its window is up, must roll back.
            superlink_update::health::await_handshake(
                &mut child,
                &health_file,
                &request.token,
                &request.version,
                Duration::from_secs(60),
            )
            .map_err(UpdateError::Request)?;
            let _ = std::fs::remove_file(&health_file);
            Ok(())
        },
        || superlink_infra::WorkspaceLease::acquire(&root).map_err(UpdateError::Request),
    );
    report.write(&report_path).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(path);
    if !report.success {
        return Err(report.message);
    }
    if report.remove_previous_bundle(&request).is_err() {
        eprintln!("SuperLink 更新成功，旧版本应用备份未能清理");
    }
    #[cfg(windows)]
    if installer::record_version(&request.target, &request.version).is_err() {
        eprintln!("系统应用列表中的版本号未同步");
    }
    match cleanup {
        Ok(plan) => {
            let failures = plan.remove();
            if failures > 0 {
                eprintln!("SuperLink 更新成功，{failures} 项更新缓存未能清理");
            }
        }
        Err(_) => eprintln!("SuperLink 更新成功，更新缓存清理暂未完成"),
    }
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("SuperLink 更新未完成：{error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &std::path::Path, name: &str, raw: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&path, raw).unwrap();
        path
    }

    /// A 0.1.x install launches the helper from the *staged* package, so the
    /// new helper must understand the old `--request` contract or the upgrade
    /// silently stops after the app has already quit.
    #[test]
    fn accepts_the_fyne_request_contract() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("data");
        std::fs::create_dir_all(root.join("updates")).unwrap();
        let path = write(
            &root.join("updates"),
            "request.json",
            &serde_json::json!({
                "target": dir.path().join("App"), "stage":dir.path().join(".superlink-stage-tok"),
                "backup": dir.path().join("App.backup-tok"), "parentPid":42,"version":"0.2.1",
                "dataRoot":root,"healthFile":root.join("updates/health-tok.json"),
                "token":"tok","report":root.join("updates/last-update.json"),
                "stateBackup":root.join("updates/state-tok.sqlite")
            })
            .to_string(),
        );
        let invocation = invocation(&["--request".into(), path.clone().into_os_string()])
            .expect("fyne invocation accepted");
        assert_eq!(invocation.pid, 42);
        assert_eq!(invocation.request.token, "tok");
        assert_eq!(invocation.request.version, "0.2.1");
        assert!(invocation.request.state.is_some());
        assert_eq!(invocation.health, root.join("updates/health-tok.json"));
        assert_eq!(invocation.report, root.join("updates/last-update.json"));
    }

    #[test]
    fn keeps_the_positional_contract() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("data");
        std::fs::create_dir_all(root.join("updates")).unwrap();
        let path = write(
            &root.join("updates"),
            "request.json",
            &serde_json::json!({
                "target":dir.path().join("App"),"stage":dir.path().join(".superlink-stage-tok"),
                "backup":dir.path().join("App.backup-tok"),"token":"tok","version":"0.2.1","state":null
            }).to_string(),
        );
        let invocation = invocation(&[
            path.clone().into_os_string(),
            "7".into(),
            root.clone().into_os_string(),
        ])
        .expect("positional invocation accepted");
        assert_eq!(invocation.pid, 7);
        assert_eq!(invocation.request.token, "tok");
        let canonical = std::fs::canonicalize(&root).unwrap();
        assert_eq!(
            invocation.report,
            canonical.join("updates/last-update.json")
        );
    }

    #[test]
    fn rejects_unknown_argument_shapes() {
        assert!(invocation(&[]).is_err());
        assert!(invocation(&["--request".into()]).is_err());
        assert!(invocation(&["--bogus".into(), "x".into()]).is_err());
    }
}
