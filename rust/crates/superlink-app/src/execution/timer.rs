//! One sleeping watchdog for all operation deadlines. Driver interrupts may do
//! blocking I/O, so only expired entries get an independent cancellation task.
use crate::{QueryCancel, deadline::Deadline};
use std::{
    collections::HashMap,
    sync::{Arc, Condvar, LazyLock, Mutex, mpsc},
    time::Duration,
};

struct Entry {
    deadline: Deadline,
    cancel: QueryCancel,
    _finished: mpsc::Sender<()>,
}

#[derive(Default)]
struct State {
    next: u64,
    entries: HashMap<u64, Entry>,
}

#[derive(Default)]
struct Queue {
    state: Mutex<State>,
    wake: Condvar,
}

static QUEUE: LazyLock<Arc<Queue>> = LazyLock::new(|| {
    let queue = Arc::new(Queue::default());
    let worker = queue.clone();
    std::thread::Builder::new()
        .name("query-deadlines".into())
        .spawn(move || worker.run())
        .expect("start query deadline worker");
    queue
});

impl Queue {
    fn run(&self) {
        loop {
            let mut state = self.state.lock().unwrap();
            while state.entries.is_empty() {
                state = self.wake.wait(state).unwrap();
            }
            // All registrations have whole-second budgets >= 1s. Recheck at
            // least once a second, including wall-clock jumps on resume.
            let mut wait = Duration::from_secs(1);
            let expired: Vec<_> = state
                .entries
                .extract_if(|_, entry| {
                    let remaining = entry.deadline.remaining();
                    wait = wait.min(remaining);
                    remaining.is_zero()
                })
                .collect();
            if expired.is_empty() {
                drop(self.wake.wait_timeout(state, wait).unwrap());
                continue;
            }
            drop(state);
            for (_, entry) in expired {
                // Keep the completion sender alive through either dispatch path.
                let entry = Arc::new(entry);
                let task = entry.clone();
                if std::thread::Builder::new()
                    .name("query-interrupt".into())
                    .spawn(move || task.cancel.cancel())
                    .is_err()
                {
                    // Even on thread exhaustion a deadline must not disappear.
                    entry.cancel.cancel();
                }
            }
        }
    }
}

pub(super) struct Timer {
    deadline: Deadline,
    id: u64,
    finished: mpsc::Receiver<()>,
}

impl Timer {
    pub(super) fn start(cancel: &QueryCancel, seconds: u32) -> Self {
        debug_assert_ne!(seconds, 0);
        let deadline = Deadline::seconds(seconds);
        let (done, finished) = mpsc::channel();
        let mut state = QUEUE.state.lock().unwrap();
        let id = state.next;
        state.next += 1;
        let wake = state.entries.is_empty();
        state.entries.insert(
            id,
            Entry {
                deadline,
                cancel: cancel.clone(),
                _finished: done,
            },
        );
        drop(state);
        if wake {
            QUEUE.wake.notify_one();
        }
        Self {
            id,
            finished,
            deadline,
        }
    }

    pub(super) fn expired(&self) -> bool {
        self.deadline.expired()
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        let pending = QUEUE.state.lock().unwrap().entries.remove(&self.id);
        if pending.is_none() {
            // Expiry won the race. Preserve the old join guarantee: no late
            // interrupt after the operation clears its callback or finishes.
            let _ = self.finished.recv();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::Operation;

    #[test]
    fn expired_operation_cannot_retry_before_interrupt_dispatch() {
        let token = QueryCancel::new();
        let mut op = Operation::new(&token, 60);
        assert!(op.check().is_ok());
        op.timer.as_mut().unwrap().deadline = Deadline::seconds(0);
        assert!(!token.is_cancelled());
        assert!(matches!(op.check(), Err(crate::QueryError::Cancelled)));
    }

    #[test]
    fn completed_operations_unregister_without_cancelling_reused_token() {
        let token = QueryCancel::new();
        for _ in 0..128 {
            let timer = Timer::start(&token, 1);
            let id = timer.id;
            drop(timer);
            assert!(!QUEUE.state.lock().unwrap().entries.contains_key(&id));
        }
        let _op = Operation::new(&token, 0);
        std::thread::sleep(Duration::from_millis(1150));
        assert!(!token.is_cancelled());
    }

    #[test]
    fn slow_interrupt_does_not_block_other_deadlines_or_escape_its_guard() {
        let slow = QueryCancel::new();
        let fast = QueryCancel::new();
        let (entered, started) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let (notify, expired) = mpsc::channel();
        slow.on_cancel(move || {
            entered.send(()).unwrap();
            let _ = held.recv_timeout(Duration::from_secs(6));
        });
        let guard = Operation::new(&slow, 1);
        started.recv_timeout(Duration::from_secs(3)).unwrap();
        let joined = std::thread::spawn(move || drop(guard));
        fast.on_cancel(move || notify.send(()).unwrap());
        let _fast_guard = Operation::new(&fast, 1);
        expired.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(fast.is_cancelled());
        assert!(!slow.wait_finished(Duration::from_millis(10)));
        release.send(()).unwrap();
        joined.join().unwrap();
        assert!(slow.wait_finished(Duration::ZERO));
    }
}
