//! SQLite connections kept for the small reads and writes the shell makes
//! while someone types or picks a row: URL history and usage. Opening the
//! database also runs its migrations, so opening it afresh on every keystroke
//! cost many times the query it served.
//!
//! Reads and writes keep separate connections. The database is in WAL mode,
//! so a URL lookup never waits behind a usage write that is itself waiting
//! for the index to finish writing.

use crate::state::default_db_path;
use look_storage::{SqliteStore, StorageResult};
use std::path::PathBuf;
use std::sync::Mutex;

static READS: Kept = Kept::new();
static WRITES: Kept = Kept::new();

/// Runs a read on the kept read connection. `None` when the store can't be
/// opened or the read failed.
pub(crate) fn read<R>(f: impl FnOnce(&SqliteStore) -> StorageResult<R>) -> Option<R> {
    READS.with(default_db_path(), f)
}

/// Runs a write on the kept write connection. `None` when the store can't be
/// opened or the write failed.
pub(crate) fn write<R>(f: impl FnOnce(&SqliteStore) -> StorageResult<R>) -> Option<R> {
    WRITES.with(default_db_path(), f)
}

/// One kept connection, opened on first use and again when the database path
/// changes (`LOOK_DB_PATH`) or a call fails.
struct Kept {
    slot: Mutex<Option<(PathBuf, SqliteStore)>>,
    #[cfg(test)]
    opens: std::sync::atomic::AtomicUsize,
}

impl Kept {
    const fn new() -> Self {
        Self {
            slot: Mutex::new(None),
            #[cfg(test)]
            opens: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    fn with<R>(
        &self,
        path: PathBuf,
        f: impl FnOnce(&SqliteStore) -> StorageResult<R>,
    ) -> Option<R> {
        let mut slot = self
            .slot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if slot.as_ref().is_none_or(|(at, _)| *at != path) {
            *slot = None;
            let store = SqliteStore::open(&path).ok()?;
            #[cfg(test)]
            self.opens
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            *slot = Some((path, store));
        }
        let result = f(&slot.as_ref()?.1);
        // A failed call may have left the connection in a bad state, so the
        // next one opens the file again.
        if result.is_err() {
            *slot = None;
        }
        result.ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use look_storage::StorageError;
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
            let (reads, writes) = (Kept::new(), Kept::new());
            assert_eq!(
                writes.with(first.clone(), |s| s.record_url_hit("https://a.example")),
                Some(())
            );
            let hits = |path: &PathBuf| {
                reads
                    .with(path.clone(), |s| s.recent_urls("example", 5))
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
            let kept = Kept::new();
            let failed: Option<()> = kept.with(path.clone(), |_| {
                Err(StorageError::Data("simulated failure".to_string()))
            });
            assert_eq!(failed, None);
            assert!(kept.slot.lock().unwrap().is_none());
            assert_eq!(
                kept.with(path.clone(), |s| s.record_url_hit("https://b.example")),
                Some(())
            );
            assert_eq!(kept.opens.load(Ordering::Relaxed), 2);
        }
        std::fs::remove_dir_all(&dir).expect("the test database is closed");
    }
}
