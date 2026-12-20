//! One ordered writer per terminal. Geometry is replaceable, keystrokes are not.
use super::*;
use std::sync::atomic::AtomicU32;

pub(super) struct Outbound {
    sender: SyncSender<Vec<u8>>,
    size: Arc<AtomicU32>,
}

impl Outbound {
    pub(super) fn start(handle: SessionHandle, running: Arc<AtomicBool>) -> Self {
        let (sender, receiver) = mpsc::sync_channel::<Vec<u8>>(64);
        let size = Arc::new(AtomicU32::new(0));
        let pending = size.clone();
        std::thread::spawn(move || {
            while let Ok(bytes) = receiver.recv() {
                if !running.load(Ordering::Acquire) {
                    break;
                }
                let geometry = pending.swap(0, Ordering::AcqRel);
                if geometry != 0 {
                    let _ = handle.resize((geometry >> 16) as u16, geometry as u16);
                }
                if !bytes.is_empty()
                    && running.load(Ordering::Acquire)
                    && handle.write(&bytes).is_err()
                {
                    let _ = handle.close();
                    break;
                }
            }
        });
        Self { sender, size }
    }

    pub(super) fn resize(&self, cols: u16, rows: u16) {
        let size = u32::from(cols) << 16 | u32::from(rows);
        if self.size.swap(size, Ordering::AcqRel) == 0 {
            // A full queue already guarantees a wakeup. Never wait during layout.
            let _ = self.sender.try_send(Vec::new());
        }
    }

    pub(super) fn write(&self, bytes: &[u8]) -> Result<(), &'static str> {
        self.sender
            .try_send(bytes.to_vec())
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => "终端输入队列已满，请稍后重试",
                mpsc::TrySendError::Disconnected(_) => "终端连接已断开，输入未发送",
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_burst_keeps_last_geometry_and_input_order() {
        let (tx, rx) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let wait = std::sync::Mutex::new(wait);
        let resized = tx.clone();
        let writer = SessionHandle::new(
            move |bytes| {
                tx.send(bytes.to_vec()).unwrap();
                if bytes == b"a" {
                    wait.lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(2))
                        .unwrap();
                }
                Ok(())
            },
            move |cols, rows| {
                resized.send(format!("{cols}x{rows}").into_bytes()).unwrap();
                Ok(())
            },
            || Ok(()),
        );
        let queue = Outbound::start(writer, Arc::new(AtomicBool::new(true)));
        let next = || rx.recv_timeout(Duration::from_secs(2)).unwrap();
        queue.write(b"a").unwrap();
        assert_eq!(next(), b"a");
        for cols in 80..=500 {
            queue.resize(cols, 35);
        }
        queue.write(b"b").unwrap();
        release.send(()).unwrap();
        assert_eq!(next(), b"500x35");
        assert_eq!(next(), b"b");
    }
}
