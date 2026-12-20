//! Single-writer autosave. Failed keys survive unrelated successful batches.
use std::{
    collections::HashMap,
    sync::{Arc, Condvar, Mutex},
    thread::JoinHandle,
};

#[derive(Default)]
struct Queue<T> {
    pending: HashMap<String, T>,
    failed: HashMap<String, (T, String)>,
    busy: bool,
    stopping: bool,
}

pub(crate) struct Autosave<T> {
    state: Arc<(Mutex<Queue<T>>, Condvar)>,
    worker: Option<JoinHandle<()>>,
}

impl<T: Default + Send + 'static> Autosave<T> {
    pub fn new(write: impl Fn(&str, &T) -> Result<(), String> + Send + 'static) -> Self {
        let state = Arc::new((Mutex::new(Queue::<T>::default()), Condvar::new()));
        let work = state.clone();
        let worker = std::thread::spawn(move || {
            let (lock, ready) = &*work;
            loop {
                let mut queue = lock.lock().unwrap_or_else(|e| e.into_inner());
                while queue.pending.is_empty() && !queue.stopping {
                    queue = ready.wait(queue).unwrap_or_else(|e| e.into_inner());
                }
                let stopping = queue.stopping;
                let batch = std::mem::take(&mut queue.pending);
                queue.busy = true;
                drop(queue);
                for (key, value) in batch {
                    if let Err(error) = write(&key, &value) {
                        let mut queue = lock.lock().unwrap_or_else(|e| e.into_inner());
                        // A newer edit or deletion supersedes this write.
                        if !queue.pending.contains_key(&key) {
                            queue.failed.insert(key, (value, error));
                        }
                    }
                }
                lock.lock().unwrap_or_else(|e| e.into_inner()).busy = false;
                ready.notify_all();
                if stopping {
                    break;
                }
            }
        });
        Self {
            state,
            worker: Some(worker),
        }
    }

    pub fn enqueue(&self, key: String, value: T) {
        let (lock, ready) = &*self.state;
        let mut queue = lock.lock().unwrap_or_else(|e| e.into_inner());
        queue.failed.remove(&key);
        queue.pending.insert(key, value);
        ready.notify_all();
    }

    pub fn error(&self) -> Option<String> {
        self.state
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .failed
            .values()
            .next()
            .map(|(_, e)| e.clone())
    }

    pub fn flush(&self) -> Result<(), String> {
        let (lock, ready) = &*self.state;
        let mut queue = lock.lock().unwrap_or_else(|e| e.into_inner());
        // Retry once per explicit flush. A persistent disk error must not spin.
        for retry in [true, false] {
            while queue.busy || !queue.pending.is_empty() {
                queue = ready.wait(queue).unwrap_or_else(|e| e.into_inner());
            }
            if queue.failed.is_empty() {
                return Ok(());
            }
            if retry {
                queue.retry();
                ready.notify_all();
            }
        }
        Err(queue.failed.values().next().unwrap().1.clone())
    }
}

impl<T> Queue<T> {
    fn retry(&mut self) {
        for (key, (value, _)) in self.failed.drain() {
            self.pending.entry(key).or_insert(value);
        }
    }
}

impl<T> Drop for Autosave<T> {
    fn drop(&mut self) {
        let (lock, ready) = &*self.state;
        let mut queue = lock.lock().unwrap_or_else(|e| e.into_inner());
        queue.retry();
        queue.stopping = true;
        ready.notify_all();
        drop(queue);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn recovery_keeps_newest_value_and_retry_is_bounded() {
        let denied = Arc::new(AtomicBool::new(true));
        let writes = Arc::new(Mutex::new(Vec::new()));
        let writer = {
            let denied = Arc::clone(&denied);
            let writes = Arc::clone(&writes);
            Autosave::new(move |key, value: &usize| {
                writes.lock().unwrap().push((key.to_owned(), *value));
                if denied.load(Ordering::SeqCst) {
                    Err("read only".into())
                } else {
                    Ok(())
                }
            })
        };
        writer.enqueue("order".into(), 1);
        assert!(writer.flush().is_err());
        assert_eq!(writes.lock().unwrap().len(), 2);
        denied.store(false, Ordering::SeqCst);
        for i in 2..=10000 {
            writer.enqueue("order".into(), i);
        }
        writer.flush().unwrap();
        assert_eq!(writes.lock().unwrap().last().unwrap().1, 10000);
        assert!(writer.error().is_none());
    }
}
