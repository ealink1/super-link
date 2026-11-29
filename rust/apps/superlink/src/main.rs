use std::path::PathBuf;
use std::sync::Arc;

use superlink_app::{
    DraftService, GroupService, HistoryService, HostService, NotebookService, ProfileService,
    QueryService, SavedQueryService, SettingsService, StructureService,
};
use superlink_infra::{LocalVault, Store};

fn main() {
    // 更新助手替换安装包后会用这两个参数启动新版本，并等待握手文件。
    let health = arg_value("--health-file")
        .zip(arg_value("--health-token"))
        .and_then(|(file, token)| {
            superlink_ui::HealthHandshake::new(Some(file.into()), Some(token))
        });
    // 原生驱动通过 rustls 建立 TLS，需要先选定加密 provider。
    superlink_app::install_crypto_provider();
    let root = data_root();
    if let Err(err) = std::fs::create_dir_all(&root) {
        eprintln!("无法创建本地工作区 {}: {err}", root.display());
        std::process::exit(1);
    }
    let _lease = match superlink_infra::WorkspaceLease::acquire(&root) {
        Ok(lease) => lease,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    };
    let store = match Store::open(superlink_infra::state::workspace_path(&root)) {
        Ok(store) => store,
        Err(err) => {
            eprintln!("无法打开本地工作区 {}: {err}", root.display());
            std::process::exit(1);
        }
    };
    let store = Arc::new(store);
    let vault = Arc::new(LocalVault::new(&root));
    let service = Arc::new(ProfileService::new(store.clone(), vault.clone()));
    let queries = Arc::new(QueryService::with_directories(vec![
        superlink_app::drivers_dir(),
        drivers_dir(),
    ]));
    let history = Arc::new(HistoryService::new(store.clone()));
    let structure = Arc::new(StructureService::with_queries(queries.clone()));
    let drafts = Arc::new(DraftService::new(store.clone()));
    let hosts = Arc::new(HostService::new(store.clone(), vault.clone()));
    let settings = Arc::new(SettingsService::new(store.clone()));
    let saved = Arc::new(SavedQueryService::new(store.clone()));
    let groups = Arc::new(GroupService::new(service.clone(), settings.clone()));
    let notebook = Arc::new(NotebookService::new(store, vault));
    superlink_ui::run(
        service, queries, drafts, history, saved, structure, groups, notebook, hosts, settings,
        health,
    );
}

/// Reads `--flag value` or `--flag=value`; unknown flags are ignored.
fn arg_value(flag: &str) -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if let Some(value) = arg
            .strip_prefix(flag)
            .and_then(|rest| rest.strip_prefix('='))
        {
            return Some(value.to_string());
        }
        if arg == flag {
            return args.next();
        }
    }
    None
}

/// Agent binaries live beside the application in release builds and in the
/// repository during development.
fn drivers_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("SUPERLINK_DRIVERS_DIR") {
        return PathBuf::from(dir);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        for candidate in [
            "../Resources/drivers",
            "drivers",
            "../../../bin/drivers",
            "../../bin/drivers",
        ] {
            let dir = parent.join(candidate);
            if dir.is_dir() {
                return dir;
            }
        }
    }
    PathBuf::from("bin/drivers")
}

/// Same precedence as the Go build: an explicit root wins, otherwise the
/// platform application-data directory.
fn data_root() -> PathBuf {
    if let Some(root) = std::env::var_os("SUPERLINK_DATA_ROOT") {
        return PathBuf::from(root);
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/SuperLink")
    } else if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or(home)
            .join("SuperLink")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"))
            .join("superlink")
    }
}
