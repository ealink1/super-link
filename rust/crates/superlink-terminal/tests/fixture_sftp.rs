//! SFTP transfers against the in-process fixture.

mod support;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use superlink_terminal::{
    CancelToken, HostKeyPolicy, SshClient, TerminalError, TerminalGeometry, TransferOptions,
};
use support::FixtureServer;

fn connect(fixture: &FixtureServer) -> superlink_terminal::ConnectOutcome {
    SshClient::connect(
        &fixture.host(),
        HostKeyPolicy::TrustOnce(FixtureServer::pin()),
        TerminalGeometry::default(),
        &CancelToken::new(),
        None,
    )
    .expect("fixture accepts the connection")
}

#[test]
fn uploads_lists_downloads_and_manages_files() {
    let fixture = FixtureServer::start_with_sftp();
    let outcome = connect(&fixture);
    let sftp = outcome.client.open_sftp().expect("sftp opens");
    let cancel = CancelToken::new();
    let options = TransferOptions::default();

    let source = fixture.root().join("source.bin");
    std::fs::write(&source, b"payload").expect("local source");
    assert_eq!(
        sftp.upload(&source, "/uploaded.bin", &options)
            .expect("upload"),
        7
    );
    let stored = fixture.root().join("uploaded.bin");
    assert_eq!(std::fs::read(&stored).expect("stored file"), b"payload");

    match sftp.upload(&source, "/uploaded.bin", &options) {
        Err(TerminalError::RemoteExists) => {}
        Err(error) => panic!("unexpected error: {error}"),
        Ok(_) => panic!("remote files must never be overwritten"),
    }

    let files = sftp.list("/", &cancel).expect("list");
    let entry = files
        .iter()
        .find(|file| file.name == "uploaded.bin")
        .expect("uploaded file is listed");
    assert_eq!(entry.size, 7);
    assert!(!entry.directory);
    assert!(entry.mode.starts_with('-'));

    let stat = sftp.stat("/uploaded.bin", &cancel).expect("stat");
    assert_eq!(stat.size, 7);
    assert!(!stat.directory);

    let destination = fixture.root().join("downloaded.bin");
    assert_eq!(
        sftp.download("/uploaded.bin", &destination, &options)
            .expect("download"),
        7
    );
    assert_eq!(
        std::fs::read(&destination).expect("downloaded file"),
        b"payload"
    );
    match sftp.download("/uploaded.bin", &destination, &options) {
        Err(TerminalError::LocalExists) => {}
        Err(error) => panic!("unexpected error: {error}"),
        Ok(_) => panic!("local files must never be overwritten"),
    }

    #[cfg(unix)]
    {
        sftp.set_permissions("/uploaded.bin", 0o640, &cancel)
            .expect("chmod");
        let mode = std::fs::metadata(&stored)
            .expect("stored metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o640);
    }
    assert!(
        sftp.set_permissions("/uploaded.bin", 0o1000, &cancel)
            .is_err()
    );

    std::fs::write(fixture.root().join("other.bin"), b"other").expect("other file");
    assert!(
        sftp.rename_file("/uploaded.bin", "/other.bin", &cancel)
            .is_err(),
        "rename must refuse an existing target"
    );
    sftp.rename_file("/uploaded.bin", "/moved.bin", &cancel)
        .expect("rename");
    assert!(!stored.exists());
    assert!(fixture.root().join("moved.bin").exists());

    sftp.remove("/moved.bin", &cancel).expect("remove");
    assert!(!fixture.root().join("moved.bin").exists());

    let absolute = sftp.absolute_path("/", &cancel).expect("realpath");
    assert!(absolute.starts_with('/'));
    assert!(matches!(
        sftp.remove("/missing.bin", &cancel),
        Err(TerminalError::Sftp(_))
    ));

    sftp.close().expect("close sftp");
    outcome.client.disconnect().expect("disconnect");
}

#[test]
fn transfer_limits_and_cancellation_leave_no_partial_files() {
    let fixture = FixtureServer::start_with_sftp();
    let outcome = connect(&fixture);
    let sftp = outcome.client.open_sftp().expect("sftp opens");
    let cancel = CancelToken::new();

    let source = fixture.root().join("large.bin");
    std::fs::write(&source, vec![9u8; 4096]).expect("local source");
    let limited = TransferOptions {
        max_bytes: 16,
        ..TransferOptions::default()
    };
    match sftp.upload(&source, "/limited.bin", &limited) {
        Err(TerminalError::TransferTooLarge { limit: 16 }) => {}
        Err(error) => panic!("unexpected error: {error}"),
        Ok(_) => panic!("an oversized upload must be refused"),
    }
    assert!(!fixture.root().join("limited.bin").exists());
    assert!(
        sftp.list("/", &cancel)
            .expect("list")
            .iter()
            .all(|file| !file.name.starts_with(".superlink-upload-")),
        "an interrupted upload must not leave a staging file"
    );

    std::fs::write(fixture.root().join("remote.bin"), vec![1u8; 4096]).expect("remote file");
    let destination = fixture.root().join("blocked.bin");
    let cancelled = TransferOptions {
        cancel: CancelToken::new(),
        ..TransferOptions::default()
    };
    cancelled.cancel.cancel();
    match sftp.download("/remote.bin", &destination, &cancelled) {
        Err(TerminalError::Cancelled) => {}
        Err(error) => panic!("unexpected error: {error}"),
        Ok(_) => panic!("a cancelled download must not run"),
    }
    assert!(!destination.exists());

    sftp.close().expect("close sftp");
    outcome.client.disconnect().expect("disconnect");
}

#[test]
fn resolved_directory_drives_navigation_and_distinguishes_errors_from_empty() {
    let fixture = FixtureServer::start_with_sftp();
    std::fs::create_dir_all(fixture.root().join("configs/empty")).unwrap();
    std::fs::write(fixture.root().join("configs/app.conf"), b"setting=true").unwrap();
    for index in 0..40 {
        std::fs::write(
            fixture.root().join(format!("configs/file-{index}")),
            b"value",
        )
        .unwrap();
    }
    let outcome = connect(&fixture);
    let sftp = outcome.client.open_sftp().unwrap();
    let cancel = CancelToken::new();
    let (root, _) = sftp.list_resolved(".", &cancel).unwrap();
    assert_eq!(root, "/");
    let (path, files) = sftp.list_resolved("configs", &cancel).unwrap();
    assert_eq!(path, "/configs");
    assert_eq!(
        files.len(),
        42,
        "all response batches are listed, excluding . and .."
    );
    assert!(files.iter().any(|f| f.name == "app.conf" && !f.directory));
    assert!(files.iter().any(|f| f.name == "empty" && f.directory));
    let empty = superlink_terminal::files::remote_join(&path, "empty");
    assert!(sftp.list_resolved(&empty, &cancel).unwrap().1.is_empty());
    assert!(sftp.list_resolved("/missing", &cancel).is_err());
    assert!(sftp.list_resolved("/configs/app.conf", &cancel).is_err());
    cancel.cancel();
    assert!(matches!(
        sftp.list_resolved("/", &cancel),
        Err(TerminalError::Cancelled)
    ));
    sftp.close().unwrap();
    outcome.client.disconnect().unwrap();
}

#[test]
fn download_never_publishes_a_partial_or_overwrites_a_racing_file() {
    let fixture = FixtureServer::start_with_sftp();
    let outcome = connect(&fixture);
    let cancelled = CancelToken::new();
    cancelled.cancel();
    assert!(matches!(
        superlink_terminal::SftpClient::open_cancellable(&outcome.client, &cancelled),
        Err(TerminalError::Cancelled)
    ));
    let sftp = outcome.client.open_sftp().unwrap();
    std::fs::write(fixture.root().join("src"), vec![7; 131072]).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("out");
    let options = TransferOptions::default();
    let cancel = options.cancel.clone();
    let target = path.clone();
    let options = options.with_progress(move |_| {
        assert!(!target.exists());
        cancel.cancel();
    });
    assert!(matches!(
        sftp.download("/src", &path, &options),
        Err(TerminalError::Cancelled)
    ));
    assert_eq!(directory.path().read_dir().unwrap().count(), 0);
    let target = path.clone();
    let options = TransferOptions::default().with_progress(move |_| {
        if !target.exists() {
            std::fs::write(&target, b"existing").unwrap();
        }
    });
    assert!(matches!(
        sftp.download("/src", &path, &options),
        Err(TerminalError::LocalExists)
    ));
    assert_eq!(std::fs::read(&path).unwrap(), b"existing");
    assert_eq!(directory.path().read_dir().unwrap().count(), 1);
}

#[test]
fn compare_new_connections_and_new_channels() {
    use std::time::Instant;
    let fixture = FixtureServer::start_with_sftp();
    let outcome = connect(&fixture);
    let cancel = CancelToken::new();
    let cached = outcome.client.open_sftp().unwrap();
    let mut times = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for i in 0..7 {
        for j in 0..4 {
            let mode = if i % 2 == 0 { j } else { 3 - j };
            let start = Instant::now();
            match mode {
                0 => {
                    let fresh = connect(&fixture);
                    times[mode].push(start.elapsed().as_micros());
                    drop(fresh);
                }
                1 => {
                    let session = outcome.client.spawn_shell(80, 24, &cancel).unwrap();
                    times[mode].push(start.elapsed().as_micros());
                    drop(session);
                }
                2 => {
                    let fresh = outcome.client.open_sftp().unwrap();
                    fresh.list_resolved(".", &cancel).unwrap();
                    times[mode].push(start.elapsed().as_micros());
                    fresh.close().unwrap();
                }
                _ => {
                    cached.list_resolved(".", &cancel).unwrap();
                    times[mode].push(start.elapsed().as_micros());
                }
            }
        }
    }
    assert_eq!(fixture.shared.lock().unwrap().auth_attempts, 8);
    eprintln!(
        "7 samples median us [fresh SSH, extra PTY, fresh SFTP list, reused SFTP list] {:?}",
        times.map(|mut v| {
            v.sort();
            v[3]
        })
    );
}

#[test]
fn upload_rename_race_removes_only_our_staging_file() {
    let fixture = FixtureServer::start_with_sftp();
    let connection = connect(&fixture);
    let sftp = connection.client.open_sftp().unwrap();
    let data = tempfile::tempdir().unwrap();
    let source = data.path().join("src");
    std::fs::write(&source, vec![7; 128 << 10]).unwrap();
    let path = fixture.root().join("out");
    let other = path.clone();
    let options = TransferOptions::default().with_progress(move |_| {
        if !other.exists() {
            std::fs::write(&other, b"existing").unwrap();
        }
    });
    assert!(sftp.upload(&source, "/out", &options).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"existing");
    assert_eq!(fixture.root().read_dir().unwrap().count(), 1);
}
