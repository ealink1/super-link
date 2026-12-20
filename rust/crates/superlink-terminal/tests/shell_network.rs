//! Short native tests with the real SSH/SFTP protocol on an impaired local link.
#[path = "support/link.rs"]
mod link;
mod support;
use link::Link;
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use superlink_terminal::{
    CancelToken, ConnectOutcome, HostKeyPolicy, Session, ShellSession, SshClient, TerminalGeometry,
    TransferOptions,
};
use support::FixtureServer;

fn connect(f: &FixtureServer, l: &Link) -> ConnectOutcome {
    let mut host = f.host();
    host.port = l.port;
    SshClient::connect(
        &host,
        HostKeyPolicy::Pinned(FixtureServer::pin()),
        TerminalGeometry::default(),
        &CancelToken::new(),
        None,
    )
    .unwrap()
}

fn echo(mut session: ShellSession, id: u8) {
    let payload = [id; 1024];
    session.write(&payload).unwrap();
    let mut received = [0u8; 1024];
    let mut pos = 0;
    while pos < received.len() {
        let n = session.read(&mut received[pos..]).unwrap();
        assert_ne!(n, 0);
        pos += n;
    }
    assert_eq!(received, payload);
    session.close().unwrap();
}

#[test]
fn high_latency_reuse_concurrency_and_reset() {
    let f = FixtureServer::start();
    let link = Link::start(f.host().port, 35, false);
    let first = connect(&f, &link);
    let mut fresh = Vec::new();
    let mut reused = Vec::new();
    for i in 0..3 {
        for fresh_first in [i % 2 == 0, i % 2 != 0] {
            let start = Instant::now();
            if fresh_first {
                let conn = connect(&f, &link);
                fresh.push(start.elapsed().as_millis());
                drop(conn);
            } else {
                let s = first
                    .client
                    .spawn_shell(80, 24, &CancelToken::new())
                    .unwrap();
                reused.push(start.elapsed().as_millis());
                drop(s);
            }
        }
    }
    fresh.sort();
    reused.sort();
    let start = Instant::now();
    thread::scope(|scope| {
        for id in 1..=8 {
            let c = &first.client;
            scope.spawn(move || echo(c.spawn_shell(80, 24, &CancelToken::new()).unwrap(), id));
        }
    });
    eprintln!(
        "70ms RTT median fresh={}ms reused={}ms 8 parallel PTYs with echo={:?}",
        fresh[1],
        reused[1],
        start.elapsed()
    );
    assert_eq!(f.shared.lock().unwrap().auth_attempts, 4);
    let mut old = first.session;
    let (tx, rx) = mpsc::channel();
    let reader = thread::spawn(move || {
        let mut buf = [0; 1];
        tx.send(!matches!(old.read(&mut buf), Ok(1..))).unwrap();
    });
    link.cut.send_replace(1);
    assert!(rx.recv_timeout(Duration::from_secs(3)).unwrap());
    reader.join().unwrap();
    assert!(
        first
            .client
            .spawn_shell(80, 24, &CancelToken::new())
            .is_err()
    );
    let start = Instant::now();
    echo(connect(&f, &link).session, 23);
    eprintln!("pinned reconnect including echo={:?}", start.elapsed());
    assert_eq!(f.shared.lock().unwrap().auth_attempts, 5);
}

#[test]
fn jitter_large_file_and_interrupted_download() {
    let f = FixtureServer::start_with_sftp();
    let link = Link::start(f.host().port, 12, true);
    let first = connect(&f, &link);
    let sftp = first.client.open_sftp().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("in");
    let output = temp.path().join("out");
    let bytes: Vec<_> = (0..8 << 20).map(|i| (i * 31 + i / 733) as u8).collect();
    std::fs::write(&input, &bytes).unwrap();
    let options = TransferOptions::default();
    let start = Instant::now();
    assert_eq!(
        sftp.upload(&input, "/remote", &options).unwrap(),
        bytes.len() as u64
    );
    let upload = start.elapsed();
    let start = Instant::now();
    assert_eq!(
        sftp.download("/remote", &output, &options).unwrap(),
        bytes.len() as u64
    );
    eprintln!(
        "24ms RTT plus stalls 8MiB upload={upload:?} download={:?}",
        start.elapsed()
    );
    assert_eq!(std::fs::read(&output).unwrap(), bytes);
    std::fs::remove_file(&output).unwrap();
    let cut = link.cut.clone();
    let interrupted = TransferOptions::default().with_progress(move |n| {
        if n >= 256 << 10 {
            cut.send_replace(1);
        }
    });
    let start = Instant::now();
    assert!(sftp.download("/remote", &output, &interrupted).is_err());
    assert!(!output.exists());
    assert_eq!(temp.path().read_dir().unwrap().count(), 1);
    eprintln!(
        "transfer drop detected and cleaned in {:?}",
        start.elapsed()
    );
    let restored = connect(&f, &link);
    restored
        .client
        .open_sftp()
        .unwrap()
        .download("/remote", &output, &options)
        .unwrap();
    assert_eq!(std::fs::read(output).unwrap(), bytes);
}

#[test]
fn cancelled_channel_does_not_close_the_authenticated_transport() {
    let fixture = FixtureServer::start();
    let link = Link::start(fixture.host().port, 30, false);
    let connected = connect(&fixture, &link);
    let cancel = CancelToken::new();
    thread::scope(|scope| {
        let job = scope.spawn(|| connected.client.spawn_shell(80, 24, &cancel));
        thread::sleep(Duration::from_millis(20));
        cancel.cancel();
        assert!(matches!(
            job.join().unwrap(),
            Err(superlink_terminal::TerminalError::Cancelled)
        ));
    });
    echo(connected.session, 31);
    assert_eq!(fixture.shared.lock().unwrap().auth_attempts, 1);
}

#[test]
fn handshake_eof_is_a_retryable_interruption() {
    use std::net::TcpListener;
    let fixture = FixtureServer::start();
    let mut host = fixture.host();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    host.port = listener.local_addr().unwrap().port();
    let close = thread::spawn(move || drop(listener.accept().unwrap()));
    let Err(error) = SshClient::connect(
        &host,
        HostKeyPolicy::Pinned(FixtureServer::pin()),
        TerminalGeometry::default(),
        &CancelToken::new(),
        None,
    ) else {
        panic!("closed handshake succeeded")
    };
    close.join().unwrap();
    assert!(error.is_transport_interruption(), "{error:?}");
}

#[test]
#[ignore = "explicit 64 MiB native transfer with concurrent PTYs"]
fn bulk_transfer_with_interactive_channels() {
    use std::io::{Read, Write};
    let fixture = FixtureServer::start_with_sftp();
    let link = Link::start(fixture.host().port, 12, true);
    let connected = connect(&fixture, &link);
    let sftp = connected.client.open_sftp().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("in");
    let output = temp.path().join("out");
    let mut writer = std::fs::File::create(&input).unwrap();
    for i in 0..64 {
        writer.write_all(&vec![i; 1 << 20]).unwrap();
    }
    drop(writer);
    let (tx, rx) = mpsc::sync_channel(1);
    let options = TransferOptions::default().with_progress(move |count| {
        if count == 1 << 20 {
            let _ = tx.try_send(());
        }
    });
    let start = Instant::now();
    thread::scope(|scope| {
        let upload = scope.spawn(|| sftp.upload(&input, "/bulk", &options));
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        for id in 1..=4 {
            let client = &connected.client;
            scope.spawn(move || echo(client.spawn_shell(80, 24, &CancelToken::new()).unwrap(), id));
        }
        assert_eq!(upload.join().unwrap().unwrap(), 64 << 20);
    });
    let up = start.elapsed();
    let start = Instant::now();
    assert_eq!(
        sftp.download("/bulk", &output, &TransferOptions::default())
            .unwrap(),
        64 << 20
    );
    eprintln!(
        "64 MiB with 4 interactive channels upload phase={up:?} download={:?}",
        start.elapsed()
    );
    let mut reader = std::fs::File::open(output).unwrap();
    let mut block = vec![0; 1 << 20];
    for i in 0..64 {
        reader.read_exact(&mut block).unwrap();
        assert!(block.iter().all(|b| *b == i));
    }
    assert_eq!(fixture.shared.lock().unwrap().auth_attempts, 1);
}
