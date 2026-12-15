use crate::{
    config::Config,
    db::{Book, LibraryDb},
    library,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, SyncSender},
};

#[derive(Debug)]
pub enum JobEvent {
    Loaded(Vec<Book>),
    ScanStarted,
    RootStarted(String),
    Book(Book),
    Progress {
        indexed: usize,
        new_books: usize,
        errors: usize,
        current: String,
    },
    Error(String),
    Completed {
        indexed: usize,
        new_books: usize,
        missing: usize,
        errors: usize,
    },
    Cancelled,
}
enum Command {
    Sync { refresh: bool },
}
pub struct Worker {
    commands: SyncSender<Command>,
    pub events: Receiver<JobEvent>,
    cancel: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
}
impl Worker {
    pub fn start(db: LibraryDb, cfg: Config) -> Self {
        let (commands, crx) = mpsc::sync_channel(1);
        let (etx, events) = mpsc::sync_channel(128);
        let cancel = Arc::new(AtomicBool::new(false));
        let busy = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let worker_busy = busy.clone();
        std::thread::spawn(move || {
            let mut store = match db.store() {
                Ok(s) => s,
                Err(e) => {
                    let _ = etx.send(JobEvent::Error(e.to_string()));
                    return;
                }
            };
            match store.all() {
                Ok(b) => {
                    let _ = etx.send(JobEvent::Loaded(b));
                }
                Err(e) => {
                    let _ = etx.send(JobEvent::Error(e.to_string()));
                }
            }
            while let Ok(Command::Sync { refresh }) = crx.recv() {
                flag.store(false, Ordering::Relaxed);
                let _ = etx.send(JobEvent::ScanStarted);
                if let Err(e) = library::reconcile_store(&mut store, &cfg, &flag, &etx, refresh) {
                    if e.to_string() == "cancelled" {
                        let _ = etx.send(JobEvent::Cancelled);
                    } else {
                        let _ = etx.send(JobEvent::Error(e.to_string()));
                    }
                }
                worker_busy.store(false, Ordering::Release);
            }
        });
        Self {
            commands,
            events,
            cancel,
            busy,
        }
    }
    pub fn sync(&self, refresh: bool) -> bool {
        if self
            .busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return false;
        }
        if self.commands.try_send(Command::Sync { refresh }).is_ok() {
            true
        } else {
            self.busy.store(false, Ordering::Release);
            false
        }
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed)
    }
}
pub fn sync_once(db: &LibraryDb, cfg: &Config, refresh: bool) -> anyhow::Result<()> {
    let mut s = db.store()?;
    let (tx, rx) = mpsc::sync_channel(128);
    let drain = std::thread::spawn(move || while rx.recv().is_ok() {});
    let result = library::reconcile_store(&mut s, cfg, &AtomicBool::new(false), &tx, refresh);
    drop(tx);
    let _ = drain.join();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tempfile::tempdir;
    #[test]
    fn worker_publishes_incremental_books_and_rejects_overlap() {
        let d = tempdir().unwrap();
        let root = d.path().join("books");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("one.epub"), b"one").unwrap();
        std::fs::write(root.join("two.epub"), b"two").unwrap();
        let db = LibraryDb::open(&d.path().join("db")).unwrap();
        let mut cfg = Config::default();
        cfg.library.roots = vec![root.to_string_lossy().into()];
        let worker = Worker::start(db, cfg);
        assert!(worker.sync(false));
        assert!(!worker.sync(false));
        let mut saw_book = false;
        let mut saw_done = false;
        while let Ok(event) = worker.events.recv_timeout(Duration::from_secs(3)) {
            match event {
                JobEvent::Book(_) => saw_book = true,
                JobEvent::Completed { .. } => {
                    saw_done = true;
                    break;
                }
                _ => {}
            }
        }
        assert!(saw_book);
        assert!(saw_done);
    }
}
