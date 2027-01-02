//! C-ABI wrappers over `look_storage`'s clipboard history. Mirrors
//! `url_history_api`; panic-safe at `lib.rs`.
//!
//! The concealed/transient gate is NOT here and cannot be: only the shell sees
//! the pasteboard markers. This layer trusts what it is handed.

use crate::state::{cstr_to_string, default_db_path, store_json_allocation};
use look_storage::{CLIPBOARD_KIND_TEXT, ClipboardEntry, SqliteStore};
use serde::Serialize;
use std::collections::HashSet;
use std::ffi::CString;
use std::os::raw::c_char;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

const JSON_EMPTY_ARRAY: &str = "[]";
/// Beside the database, not in it: SQLite is the wrong place for megabytes of
/// pixels.
const IMAGE_DIR_NAME: &str = "clipboard-images";

/// One connection, opened once: `record` runs on every copy made anywhere in
/// the OS, and `SqliteStore::open` re-runs the whole migration each time.
/// Keyed on the path: `set_db_path_for_test` can repoint the database, and an
/// unkeyed cache would keep writing to the old file.
static CLIPBOARD_STORE: OnceLock<Mutex<Option<(PathBuf, SqliteStore)>>> = OnceLock::new();

fn store() -> MutexGuard<'static, Option<(PathBuf, SqliteStore)>> {
    let path = default_db_path();
    let cell = CLIPBOARD_STORE.get_or_init(|| Mutex::new(None));
    let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
    let matches_path = guard.as_ref().is_some_and(|(cached, _)| *cached == path);
    if !matches_path {
        // A failed open is retried on the next call rather than cached.
        *guard = SqliteStore::open(&path).ok().map(|store| (path, store));
    }
    guard
}

#[derive(Serialize)]
struct ClipboardEntryJSON {
    id: i64,
    content: String,
    #[serde(rename = "contentHash")]
    content_hash: String,
    #[serde(rename = "appBundleID", skip_serializing_if = "Option::is_none")]
    app_bundle_id: Option<String>,
    #[serde(rename = "copiedAtUnixS")]
    copied_at_unix_s: i64,
}

impl From<ClipboardEntry> for ClipboardEntryJSON {
    fn from(entry: ClipboardEntry) -> Self {
        Self {
            id: entry.id,
            content: entry.content,
            content_hash: entry.content_hash,
            app_bundle_id: entry.app_bundle_id,
            copied_at_unix_s: entry.copied_at_unix_s,
        }
    }
}

/// The one place the location is decided; created on demand.
fn image_dir() -> PathBuf {
    let dir = default_db_path()
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join(IMAGE_DIR_NAME);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Deletes every image file the table no longer refers to. Unlinking at each
/// deletion site instead leaves megabytes behind whenever a prune, a crash or a
/// failed write gets in between; sweeping self-heals, and the directory holds
/// tens of files.
///
/// The shell's one obligation: a file here is named starting with the hash of
/// the row that owns it. Anything after that is the shell's business.
fn sweep_orphan_images() -> Option<()> {
    let guard = store();
    let (_, store) = guard.as_ref()?;
    let live = store.clipboard_image_hashes().ok()?;
    let live: HashSet<String> = live.into_iter().collect();
    drop(guard);

    let mut complete = true;
    for entry in std::fs::read_dir(image_dir()).ok()? {
        let Ok(entry) = entry else {
            complete = false;
            continue;
        };
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !live.iter().any(|hash| name.starts_with(hash.as_str()))
            && let Err(err) = std::fs::remove_file(&path)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            complete = false;
        }
    }
    complete.then_some(())
}

/// Remembers a clip, returning its row id (0 on failure). The id is what lets
/// the shell delete this clip later.
pub(crate) fn look_clipboard_record_impl(
    content: *const c_char,
    app_bundle_id: *const c_char,
) -> i64 {
    let content = cstr_to_string(content);
    if content.trim().is_empty() {
        return 0;
    }
    let app = optional_string(app_bundle_id);
    let guard = store();
    let Some((_, store)) = guard.as_ref() else {
        return 0;
    };
    store
        .record_clipboard_entry(&content, app.as_deref())
        .ok()
        .flatten()
        .unwrap_or(0)
}

/// Returns the row id (0 on failure). `image_hash` names the file the shell
/// already wrote under `look_clipboard_images_dir`.
pub(crate) fn look_clipboard_record_image_impl(
    label: *const c_char,
    image_hash: *const c_char,
    app_bundle_id: *const c_char,
) -> i64 {
    let label = cstr_to_string(label);
    let image_hash = cstr_to_string(image_hash);
    if label.trim().is_empty() || image_hash.trim().is_empty() {
        return 0;
    }
    let app = optional_string(app_bundle_id);
    let row_id = {
        let guard = store();
        let Some((_, store)) = guard.as_ref() else {
            return 0;
        };
        store
            .record_clipboard_image(&label, &image_hash, app.as_deref())
            .ok()
            .flatten()
            .unwrap_or(0)
    };
    // A record can prune, and a prune leaves bytes behind.
    let _ = sweep_orphan_images();
    row_id
}

/// Where the shell writes an image's bytes before recording its row.
pub(crate) fn look_clipboard_images_dir_impl() -> *mut c_char {
    let _ = sweep_orphan_images();
    let path = image_dir().to_string_lossy().into_owned();
    let cstring = CString::new(path).unwrap_or_else(|_| CString::new("").expect("valid"));
    store_json_allocation(cstring)
}

/// JSON array of up to `limit` clips of `kind` matching `query` (newest first),
/// or `[]`.
pub(crate) fn look_clipboard_list_json_impl(
    kind: *const c_char,
    query: *const c_char,
    limit: u32,
) -> *mut c_char {
    let kind = cstr_to_string(kind);
    let kind = if kind.is_empty() {
        CLIPBOARD_KIND_TEXT.to_string()
    } else {
        kind
    };
    let query = cstr_to_string(query);
    let json = store()
        .as_ref()
        .and_then(|(_, store)| store.clipboard_entries(&kind, &query, limit as usize).ok())
        .map(|entries| {
            entries
                .into_iter()
                .map(ClipboardEntryJSON::from)
                .collect::<Vec<_>>()
        })
        .and_then(|entries| serde_json::to_string(&entries).ok())
        .unwrap_or_else(|| JSON_EMPTY_ARRAY.to_string());
    let cstring =
        CString::new(json).unwrap_or_else(|_| CString::new(JSON_EMPTY_ARRAY).expect("valid"));
    store_json_allocation(cstring)
}

pub(crate) fn look_clipboard_delete_impl(id: i64) -> bool {
    let deleted = store()
        .as_ref()
        .and_then(|(_, store)| store.delete_clipboard_entry(id).ok())
        .unwrap_or(false);
    if deleted {
        let _ = sweep_orphan_images();
    }
    deleted
}

/// Even an empty table needs a sweep: an earlier attempt may have removed
/// the rows but failed to remove their files.
pub(crate) fn look_clipboard_clear_impl() -> Option<u32> {
    let removed = store().as_ref()?.1.clear_clipboard_entries().ok()?;
    sweep_orphan_images()?;
    u32::try_from(removed).ok()
}

fn optional_string(raw: *const c_char) -> Option<String> {
    let value = cstr_to_string(raw);
    if value.is_empty() { None } else { Some(value) }
}
