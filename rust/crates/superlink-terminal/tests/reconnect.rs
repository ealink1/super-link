//! Reconnecting after a transport drop, using the in-process SSH fixture.
//!
//! The UI schedules retries with a backoff; this test covers the part that
//! actually has to work underneath it: a fresh connect after the previous
//! session is gone, with the same pinned host key.

mod support;

use superlink_terminal::{CancelToken, HostKeyPolicy, Session as _, SshClient, TerminalGeometry};
use support::FixtureServer;

fn read_expected(session: &mut impl superlink_terminal::Session, expected: &[u8]) {
    let mut collected = Vec::new();
    let mut buffer = [0u8; 64];
    while collected.len() < expected.len() {
        let read = session.read(&mut buffer).expect("read terminal");
        assert!(read > 0, "EOF before the expected output arrived");
        collected.extend_from_slice(&buffer[..read]);
    }
    assert_eq!(collected, expected);
}

#[test]
fn reconnects_after_the_session_is_closed() {
    let fixture = FixtureServer::start();
    let host = fixture.host();
    let cancel = CancelToken::new();
    let policy = HostKeyPolicy::Pinned(FixtureServer::pin());

    let first = SshClient::connect(
        &host,
        policy.clone(),
        TerminalGeometry::default(),
        &cancel,
        None,
    )
    .expect("first connect");
    let mut session = first.session;
    session.write(b"first").expect("write");
    read_expected(&mut session, b"first");
    session.close().expect("close");
    drop(session);

    // Exactly what the terminal page does after an unexpected drop.
    let second = SshClient::connect(&host, policy, TerminalGeometry::default(), &cancel, None)
        .expect("reconnect");
    let mut session = second.session;
    session.write(b"second").expect("write");
    read_expected(&mut session, b"second");
}

#[test]
fn a_pinned_key_still_blocks_a_changed_server() {
    let fixture = FixtureServer::start();
    let host = fixture.host();
    let cancel = CancelToken::new();

    let error = SshClient::connect(
        &host,
        HostKeyPolicy::Pinned("SHA256:not-the-real-key".into()),
        TerminalGeometry::default(),
        &cancel,
        None,
    )
    .err()
    .expect("changed pin must fail");
    assert!(matches!(
        error,
        superlink_terminal::TerminalError::HostKeyChanged { .. }
    ));
}

#[test]
fn stalled_output_still_allows_resize_and_close() {
    use std::{sync::mpsc, thread, time::Duration};
    let fixture = FixtureServer::start();
    let connected = SshClient::connect(
        &fixture.host(),
        HostKeyPolicy::Pinned(FixtureServer::pin()),
        TerminalGeometry::default(),
        &CancelToken::new(),
        None,
    )
    .unwrap();
    let mut session = connected.session;
    let control = session.handle().unwrap();
    let writer = control.clone();
    let (tx, rx) = mpsc::channel();
    // Leave the read side idle. The echo server returns more than the 64
    // output slots and the 64 input slots, but less than the SSH window.
    let worker = thread::spawn(move || {
        for _ in 0..192 {
            writer.write(&[b'x'; 1024]).unwrap();
        }
        writer.resize(121, 39).unwrap();
        tx.send(()).unwrap();
    });
    rx.recv_timeout(Duration::from_secs(5))
        .expect("input stalled behind output");
    fixture.wait_for_resize((121, 39));
    worker.join().unwrap();
    control.close().unwrap();
    assert!(control.write(b"late").is_err());
    let (done, result) = mpsc::channel();
    let reader = thread::spawn(move || {
        let mut buf = [0; 8192];
        while session.read(&mut buf).unwrap() != 0 {}
        done.send(()).unwrap();
    });
    result
        .recv_timeout(Duration::from_secs(3))
        .expect("reader remained blocked");
    reader.join().unwrap();
}

#[test]
fn burst_preserves_every_byte_in_order() {
    use std::{sync::mpsc, thread, time::Duration};
    let fixture = FixtureServer::start();
    let connected = SshClient::connect(
        &fixture.host(),
        HostKeyPolicy::Pinned(FixtureServer::pin()),
        TerminalGeometry::default(),
        &CancelToken::new(),
        None,
    )
    .unwrap();
    let mut session = connected.session;
    let control = session.handle().unwrap();
    let (done, result) = mpsc::channel();
    let worker = thread::spawn(move || {
        for i in 0..192u8 {
            session.write(&[i; 1024]).unwrap();
        }
        let mut offset = 0;
        let mut buffer = [0; 4093];
        while offset < 192 * 1024 {
            let n = session.read(&mut buffer).unwrap();
            assert_ne!(n, 0);
            for &byte in &buffer[..n] {
                assert_eq!(byte, (offset / 1024) as u8);
                offset += 1;
            }
        }
        done.send(offset).unwrap();
    });
    let count = result.recv_timeout(Duration::from_secs(5));
    control.close().unwrap();
    assert_eq!(count.unwrap(), 192 * 1024);
    worker.join().unwrap();
}

#[test]
fn shared_transport_keeps_input_and_close_isolated() {
    let fixture = FixtureServer::start();
    let cancel = CancelToken::new();
    let connected = SshClient::connect(
        &fixture.host(),
        HostKeyPolicy::Pinned(FixtureServer::pin()),
        TerminalGeometry::default(),
        &cancel,
        None,
    )
    .unwrap();
    let mut a = connected.session;
    let mut b = connected.client.spawn_shell(100, 30, &cancel).unwrap();
    a.write(b"alpha").unwrap();
    b.write(b"bravo").unwrap();
    read_expected(&mut b, b"bravo");
    read_expected(&mut a, b"alpha");
    a.close().unwrap();
    drop(a);
    drop(connected.client);
    b.write(b"alive").unwrap();
    read_expected(&mut b, b"alive");
    b.close().unwrap();
    assert_eq!(fixture.shared.lock().unwrap().auth_attempts, 1);
}
