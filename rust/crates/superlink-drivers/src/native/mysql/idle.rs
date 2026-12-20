//! Winsock TCP probe. The lease owns the socket exclusively and restores
//! blocking mode before the connector reads any bytes (including TLS).
use std::{io, net::TcpStream};

pub(super) fn needs_ping(socket: &TcpStream) -> io::Result<bool> {
    socket.set_nonblocking(true)?;
    let result = socket.peek(&mut [0]);
    socket.set_nonblocking(false)?;
    Ok(!matches!(result, Err(ref e) if e.kind()==io::ErrorKind::WouldBlock))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    #[test]
    fn idle_probe_preserves_bytes_and_reports_eof() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let mut socket = listener.accept().unwrap().0;
        socket
            .set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .unwrap();
        assert!(!needs_ping(&socket).unwrap());
        peer.write_all(b"x").unwrap();
        assert_eq!(socket.peek(&mut [0]).unwrap(), 1);
        assert!(needs_ping(&socket).unwrap());
        let mut byte = [0];
        socket.read_exact(&mut byte).unwrap();
        assert_eq!(byte, *b"x");
        drop(peer);
        assert_eq!(socket.peek(&mut [0]).unwrap(), 0);
        assert!(needs_ping(&socket).unwrap());
    }
}
