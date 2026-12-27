//! Reusable SQLite connection slot for frequent small reads and writes (URL
//! history, usage events, clipboard history). Opening SQLite also runs
//! migrations, so keeping a connection open avoids repeating that work on every
//! keystroke or pick.

use crate::{SqliteStore, StorageResult};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// One kept SQLite connection, opened on first use and reopened when the
/// database path changes, a call returns an error, or (on Unix) the underlying
/// file is deleted or replaced.
pub struct KeptStore {
    slot: Mutex<Slot>,
    #[cfg(test)]
    opens: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    open_error_logs: std::sync::atomic::AtomicUsize,
}

struct Slot {
    opened: Option<Opened>,
    last_open_error: Option<String>,
}

struct Opened {
    path: PathBuf,
    #[cfg(unix)]
    file_id: Option<(u64, u64)>,
    store: SqliteStore,
}

#[cfg(unix)]
fn file_id(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.dev(), meta.ino()))
}

impl Opened {
    fn is_valid(&self, path: &Path) -> bool {
        if self.path.as_path() != path {
            return false;
        }
        #[cfg(unix)]
        {
            match (self.file_id, file_id(path)) {
                (Some(opened_id), Some(current_id)) => opened_id == current_id,
                _ => false,
            }
        }
        #[cfg(not(unix))]
        {
            true
        }
    }
}

impl Slot {
    const fn new() -> Self {
        Self {
            opened: None,
            last_open_error: None,
        }
    }

    fn should_log_open_error(&mut self, msg: String) -> Option<&str> {
        if self.last_open_error.as_deref() == Some(msg.as_str()) {
            None
        } else {
            Some(self.last_open_error.insert(msg).as_str())
        }
    }
}

impl Default for KeptStore {
    fn default() -> Self {
        Self::new()
    }
}

impl KeptStore {
    pub const fn new() -> Self {
        Self {
            slot: Mutex::new(Slot::new()),
            #[cfg(test)]
            opens: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            open_error_logs: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    /// Runs `f` against the kept connection for `path`. Returns `None` when
    /// the database cannot be opened or `f` returns an error.
    pub fn with<R>(
        &self,
        path: impl AsRef<Path>,
        f: impl FnOnce(&SqliteStore) -> StorageResult<R>,
    ) -> Option<R> {
        let path = path.as_ref();
        let mut slot = self
            .slot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if slot.opened.as_ref().is_none_or(|o| !o.is_valid(path)) {
            slot.opened = None;
            let store = match SqliteStore::open(path) {
                Ok(store) => {
                    slot.last_open_error = None;
                    store
                }
                Err(e) => {
                    let msg = format!("[kept_store] open {} failed: {e}", path.display());
                    if let Some(line) = slot.should_log_open_error(msg) {
                        eprintln!("{line}");
                        #[cfg(test)]
                        self.open_error_logs
                            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                    return None;
                }
            };
            #[cfg(test)]
            self.opens
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            slot.opened = Some(Opened {
                path: path.to_path_buf(),
                #[cfg(unix)]
                file_id: file_id(path),
                store,
            });
        }

        let result = f(&slot.opened.as_ref()?.store);
        // A failed call may have left the connection in a bad state, so the
        // next one opens the file again.
        if result.is_err() {
            slot.opened = None;
        }
        result.ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StorageError;
    use std::sync::atomic::Ordering;

    fn test_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("look-kept-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_kept_connection_is_reused_and_follows_a_new_path() {
        let dir = test_dir("path");
        let first = dir.join("first.db");
        let second = dir.join("second.db");
        {
            let (reads, writes) = (KeptStore::new(), KeptStore::new());
            assert_eq!(
                writes.with(&first, |s| s.record_url_hit("https://a.example")),
                Some(())
            );
            let hits = |path: &Path| {
                reads
                    .with(path, |s| s.recent_urls("example", 5))
                    .map(|rows| rows.len())
                    .unwrap_or_default()
            };
            assert_eq!(hits(&first), 1, "the read connection sees the write");
            assert_eq!(hits(&first), 1);
            assert_eq!(reads.opens.load(Ordering::Relaxed), 1, "one open, reused");
            assert_eq!(hits(&second), 0, "a new path opens its own database");
            assert_eq!(hits(&first), 1, "and the first is still there");
            assert_eq!(reads.opens.load(Ordering::Relaxed), 3);
        }
        // Both connections are closed here, so Windows can delete the files.
        std::fs::remove_dir_all(&dir).expect("the test databases are closed");
    }

    #[test]
    fn a_failed_call_drops_the_connection_and_the_next_one_reopens() {
        let dir = test_dir("fail");
        let path = dir.join("look.db");
        {
            let kept = KeptStore::new();
            let failed: Option<()> = kept.with(&path, |_| {
                Err(StorageError::Data("simulated failure".to_string()))
            });
            assert_eq!(failed, None);
            assert!(kept.slot.lock().unwrap().opened.is_none());
            assert_eq!(
                kept.with(&path, |s| s.record_url_hit("https://b.example")),
                Some(())
            );
            assert_eq!(kept.opens.load(Ordering::Relaxed), 2);
        }
        std::fs::remove_dir_all(&dir).expect("the test database is closed");
    }

    #[test]
    fn open_errors_are_deduplicated_and_reset_after_success() {
        let dir = test_dir("open-err");
        std::fs::create_dir_all(&dir).expect("create test dir");
        // Regular files used as parent directories so `SqliteStore::open` fails
        // consistently on both Windows and Unix.
        let blocker_a = dir.join("blocker-a");
        let blocker_b = dir.join("blocker-b");
        std::fs::write(&blocker_a, b"x").expect("write blocker_a");
        std::fs::write(&blocker_b, b"x").expect("write blocker_b");
        let bad_a = blocker_a.join("look.db");
        let bad_b = blocker_b.join("look.db");
        let good = dir.join("good.db");

        {
            let kept = KeptStore::new();
            assert_eq!(kept.with(&bad_a, |s| s.recent_urls("", 5)), None);
            assert_eq!(kept.open_error_logs.load(Ordering::Relaxed), 1);

            // Same error again: suppressed.
            assert_eq!(kept.with(&bad_a, |s| s.recent_urls("", 5)), None);
            assert_eq!(kept.open_error_logs.load(Ordering::Relaxed), 1);

            // Different path -> different error message: logged.
            assert_eq!(kept.with(&bad_b, |s| s.recent_urls("", 5)), None);
            assert_eq!(kept.open_error_logs.load(Ordering::Relaxed), 2);

            // Successful open resets the error cache.
            assert!(kept.with(&good, |s| s.recent_urls("", 5)).is_some());
            assert!(kept.slot.lock().unwrap().last_open_error.is_none());

            // Same error as before now logs again.
            assert_eq!(kept.with(&bad_b, |s| s.recent_urls("", 5)), None);
            assert_eq!(kept.open_error_logs.load(Ordering::Relaxed), 3);
        }
        std::fs::remove_dir_all(&dir).expect("the test dir is cleaned up");
    }

    #[cfg(unix)]
    #[test]
    fn unix_reopens_when_db_file_is_deleted_or_replaced() {
        let dir = test_dir("unix-replace");
        let path = dir.join("look.db");
        {
            let kept = KeptStore::new();
            assert_eq!(
                kept.with(&path, |s| s.record_url_hit("https://a.example")),
                Some(())
            );
            assert_eq!(kept.opens.load(Ordering::Relaxed), 1);

            // Delete the file: next call must reopen instead of writing to the unlinked inode.
            std::fs::remove_file(&path).expect("remove db");
            assert_eq!(
                kept.with(&path, |s| s.record_url_hit("https://b.example")),
                Some(())
            );
            assert_eq!(kept.opens.load(Ordering::Relaxed), 2);

            // Delete and recreate the file before the next call (different inode).
            std::fs::remove_file(&path).expect("remove db again");
            let fresh = SqliteStore::open(&path).expect("recreate db");
            fresh
                .record_url_hit("https://c.example")
                .expect("write fresh db");
            drop(fresh);

            let urls = kept
                .with(&path, |s| s.recent_urls("c.example", 5))
                .expect("read recreated db");
            assert_eq!(urls.len(), 1);
            assert_eq!(kept.opens.load(Ordering::Relaxed), 3);
        }
        std::fs::remove_dir_all(&dir).expect("the test dir is cleaned up");
    }
}
