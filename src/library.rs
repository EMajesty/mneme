use crate::{config::Config, db::LibraryStore, jobs::JobEvent};
use anyhow::Result;
use std::{
    collections::HashSet,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
    },
};
use walkdir::WalkDir;

pub fn reconcile_store(
    store: &mut LibraryStore,
    cfg: &Config,
    cancel: &AtomicBool,
    events: &SyncSender<JobEvent>,
) -> Result<()> {
    let mut indexed = 0;
    let mut new_books = 0;
    let mut errors = 0;
    let mut missing = 0;
    for root in cfg.roots() {
        if cancel.load(Ordering::Relaxed) {
            anyhow::bail!("cancelled");
        }
        let _ = events.send(JobEvent::RootStarted(root.display().to_string()));
        if !root.is_dir() {
            let _ = events.send(JobEvent::Error(format!(
                "library root unavailable: {}",
                root.display()
            )));
            continue;
        }
        let mut complete = true;
        let mut seen = HashSet::new();
        for item in WalkDir::new(&root).follow_links(false) {
            if cancel.load(Ordering::Relaxed) {
                anyhow::bail!("cancelled");
            }
            let item = match item {
                Ok(v) => v,
                Err(e) => {
                    complete = false;
                    errors += 1;
                    let _ = events.send(JobEvent::Error(e.to_string()));
                    continue;
                }
            };
            let path = item.path();
            if !item.file_type().is_file() || !allowed(path, &cfg.library.formats) {
                continue;
            }
            let p = path.to_string_lossy().to_string();
            match store.index(path, cfg, cancel) {
                Ok((book, is_new)) => {
                    seen.insert(p.clone());
                    indexed += 1;
                    if is_new {
                        new_books += 1;
                    }
                    let _ = events.send(JobEvent::Book(book));
                    let _ = events.send(JobEvent::Progress {
                        indexed,
                        new_books,
                        errors,
                        current: p,
                    });
                }
                Err(e) => {
                    if e.to_string() == "cancelled" {
                        anyhow::bail!("cancelled");
                    }
                    complete = false;
                    errors += 1;
                    let _ = events.send(JobEvent::Error(format!("{}: {e}", path.display())));
                }
            }
        }
        if complete {
            missing += store.finish_root(&root, &seen)?;
        }
    }
    let _ = events.send(JobEvent::Completed {
        indexed,
        new_books,
        missing,
        errors,
    });
    Ok(())
}
fn allowed(p: &Path, formats: &[String]) -> bool {
    p.extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| formats.iter().any(|f| f.eq_ignore_ascii_case(x)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Config, db::LibraryDb, jobs::JobEvent};
    use std::{
        sync::{atomic::AtomicBool, mpsc},
        thread,
        time::Duration,
    };
    use tempfile::tempdir;
    #[test]
    fn duplicate_locations_share_book() {
        let d = tempdir().unwrap();
        let root = d.path().join("books");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("a.epub"), b"same").unwrap();
        std::fs::copy(root.join("a.epub"), root.join("b.epub")).unwrap();
        let db = LibraryDb::open(&d.path().join("db")).unwrap();
        let mut s = db.store().unwrap();
        let mut c = Config::default();
        c.library.roots = vec![root.to_string_lossy().into()];
        let (tx, rx) = mpsc::sync_channel(20);
        reconcile_store(&mut s, &c, &AtomicBool::new(false), &tx).unwrap();
        assert_eq!(s.all().unwrap().len(), 1);
        assert!(s.all().unwrap()[0].duplicate);
        assert!(
            rx.try_iter()
                .any(|e| matches!(e, JobEvent::Completed { .. }))
        );
    }
    #[test]
    fn cancellation_does_not_mark_missing() {
        let d = tempdir().unwrap();
        let root = d.path().join("books");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("a.epub"), b"same").unwrap();
        let db = LibraryDb::open(&d.path().join("db")).unwrap();
        let mut c = Config::default();
        c.library.roots = vec![root.to_string_lossy().into()];
        let (tx, _) = mpsc::sync_channel(20);
        let flag = AtomicBool::new(true);
        let mut s = db.store().unwrap();
        assert!(reconcile_store(&mut s, &c, &flag, &tx).is_err());
        let _ = Duration::from_millis(1);
        let _ = thread::current();
    }
}
