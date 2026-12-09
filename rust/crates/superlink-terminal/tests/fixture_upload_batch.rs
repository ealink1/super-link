//! File-drop uploads exercise the same batch API used by the native picker.
mod support;

use std::sync::{Arc, Mutex};
use superlink_terminal::{
    CancelToken, HostKeyPolicy, MAX_UPLOAD_FILES, SshClient, TerminalError, TerminalGeometry,
    TransferOptions,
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
    .unwrap()
}

#[test]
fn uploads_multiple_files_to_the_loaded_directory_with_cumulative_progress() {
    let fixture = FixtureServer::start_with_sftp();
    std::fs::create_dir(fixture.root().join("remote")).unwrap();
    let first = fixture.root().join("first.txt");
    let second = fixture.root().join("第二个.txt");
    std::fs::write(&first, b"one").unwrap();
    std::fs::write(&second, b"12345").unwrap();
    let outcome = connect(&fixture);
    let sftp = outcome.client.open_sftp().unwrap();
    let progress = Arc::new(Mutex::new(Vec::new()));
    let sink = progress.clone();
    let options =
        TransferOptions::default().with_progress(move |bytes| sink.lock().unwrap().push(bytes));
    let report = sftp
        .upload_files(&[first, second], "/remote", &options)
        .unwrap();
    assert_eq!(report.uploaded, 2);
    assert_eq!(report.uploaded_bytes, 8);
    assert!(report.failures.is_empty());
    assert!(!report.cancelled);
    let progress = progress.lock().unwrap();
    assert_eq!(progress.last(), Some(&8));
    assert!(progress.windows(2).all(|pair| pair[0] <= pair[1]));
    assert_eq!(
        std::fs::read(fixture.root().join("remote/first.txt")).unwrap(),
        b"one"
    );
    assert_eq!(
        std::fs::read(fixture.root().join("remote/第二个.txt")).unwrap(),
        b"12345"
    );
    sftp.close().unwrap();
    outcome.client.disconnect().unwrap();
}

#[test]
fn reports_existing_files_folders_and_missing_sources_without_losing_other_files() {
    let fixture = FixtureServer::start_with_sftp();
    std::fs::create_dir(fixture.root().join("remote")).unwrap();
    std::fs::create_dir(fixture.root().join("folder")).unwrap();
    let first = fixture.root().join("exists.txt");
    let second = fixture.root().join("new.txt");
    std::fs::write(&first, b"replacement").unwrap();
    std::fs::write(&second, b"new").unwrap();
    std::fs::write(fixture.root().join("remote/exists.txt"), b"original").unwrap();
    let outcome = connect(&fixture);
    let sftp = outcome.client.open_sftp().unwrap();
    let report = sftp
        .upload_files(
            &[
                first,
                fixture.root().join("folder"),
                fixture.root().join("missing"),
                second,
            ],
            "/remote",
            &TransferOptions::default(),
        )
        .unwrap();
    assert_eq!(report.uploaded, 1);
    assert_eq!(report.failures.len(), 3);
    assert!(report.failures[0].reason.contains("已存在"));
    assert!(report.failures[1].reason.contains("普通文件"));
    assert_eq!(
        std::fs::read(fixture.root().join("remote/exists.txt")).unwrap(),
        b"original"
    );
    let (_, files) = sftp.list_resolved("/remote", &CancelToken::new()).unwrap();
    assert_eq!(files.len(), 2);
    assert!(files.iter().any(|file| file.name == "new.txt"));
    sftp.close().unwrap();
    outcome.client.disconnect().unwrap();
}

#[test]
fn cancellation_stops_remaining_files_and_removes_partial_uploads() {
    let fixture = FixtureServer::start_with_sftp();
    std::fs::create_dir(fixture.root().join("remote")).unwrap();
    let first = fixture.root().join("first");
    let second = fixture.root().join("second");
    let third = fixture.root().join("third");
    std::fs::write(&first, b"one").unwrap();
    std::fs::write(&second, vec![1; 256 * 1024]).unwrap();
    std::fs::write(&third, b"three").unwrap();
    let outcome = connect(&fixture);
    let sftp = outcome.client.open_sftp().unwrap();
    let cancel = CancelToken::new();
    let stop = cancel.clone();
    let options = TransferOptions {
        cancel,
        ..Default::default()
    }
    .with_progress(move |bytes| {
        if bytes > 3 {
            stop.cancel();
        }
    });
    let report = sftp
        .upload_files(&[first, second, third], "/remote", &options)
        .unwrap();
    assert_eq!(report.uploaded, 1);
    assert!(report.cancelled);
    let files = sftp.list("/remote", &CancelToken::new()).unwrap();
    assert_eq!(
        files.len(),
        1,
        "no partial, staging or subsequent files survive"
    );
    assert_eq!(files[0].name, "first");
    sftp.close().unwrap();
    outcome.client.disconnect().unwrap();
}

#[test]
fn rejects_empty_or_oversized_batches_and_honors_precancellation() {
    let fixture = FixtureServer::start_with_sftp();
    let outcome = connect(&fixture);
    let sftp = outcome.client.open_sftp().unwrap();
    let options = TransferOptions::default();
    assert!(matches!(
        sftp.upload_files(&[], "/", &options),
        Err(TerminalError::Validation(_))
    ));
    let paths = vec![fixture.root().join("missing"); MAX_UPLOAD_FILES + 1];
    assert!(matches!(
        sftp.upload_files(&paths, "/", &options),
        Err(TerminalError::Validation(_))
    ));
    options.cancel.cancel();
    let report = sftp.upload_files(&paths[..1], "/", &options).unwrap();
    assert!(report.cancelled);
    assert_eq!(report.uploaded, 0);
    sftp.close().unwrap();
    outcome.client.disconnect().unwrap();
}
