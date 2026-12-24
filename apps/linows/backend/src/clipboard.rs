use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::{clipimage, clipsecret, files};

const MAX_ENTRY_BYTES: usize = 30_000;
const POLL_MS: u64 = 500;
/// Polls between image reads, at the fastest and (once the same picture keeps
/// coming back) at the slowest. Reading an image decodes it, which is not work
/// to do twice a second for as long as one sits on the clipboard.
const IMAGE_POLL_MIN_TICKS: u32 = 2;
const IMAGE_POLL_MAX_TICKS: u32 = 8;
/// How long the monitor waits before asking for a clipboard handle again, at
/// the first failure and at the slowest.
const CONNECT_RETRY_MIN: Duration = Duration::from_secs(1);
const CONNECT_RETRY_MAX: Duration = Duration::from_secs(30);

#[derive(Clone, Serialize, Deserialize)]
pub struct ClipboardEntry {
    pub text: String,
    pub timestamp: u64,
    pub char_count: usize,
    pub line_count: usize,
    /// What re-copying puts on the clipboard, when that differs from the text
    /// shown in the list: `1/1000 = 0.001` in the list, `0.001` pasted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<String>,
}

/// One copied image. The pixels live in a file named after `hash`, which is
/// also the row's identity: a re-copy lands on the row it already had.
#[derive(Clone, Serialize, Deserialize)]
pub struct ClipboardImageEntry {
    pub hash: String,
    pub timestamp: u64,
    pub width: u32,
    pub height: u32,
    pub byte_size: usize,
    /// The app the copy came from, when the session will say. Pixels have no
    /// name, so this is what the row is called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// The thumbnail path is derived rather than stored, so moving the image
/// directory cannot orphan the index.
#[derive(Serialize)]
pub struct ClipboardImageRow {
    #[serde(flatten)]
    pub entry: ClipboardImageEntry,
    pub thumb_path: String,
}

struct ClipboardState {
    entries: Vec<ClipboardEntry>,
    /// Apart from `entries`: the two share no search key and no row shape.
    images: Vec<ClipboardImageEntry>,
    last_text: String,
    /// Pixels already filed, so one left on the clipboard is read once rather
    /// than re-encoded on every poll.
    last_image_hash: String,
    max_entries: usize,
    max_images: usize,
}

static STATE: Mutex<Option<ClipboardState>> = Mutex::new(None);
/// `clipboard_history_enabled`. Off, nothing is read off the clipboard and
/// nothing is kept. Changed and checked under the `STATE` lock, so a capture
/// already under way cannot file a clip after the history was dropped.
static ENABLED: AtomicBool = AtomicBool::new(true);
/// When true, the next clipboard change is from Look itself - skip it.
static SKIP_NEXT: AtomicBool = AtomicBool::new(false);
/// The text an image copy publishes, waiting to be read back. Keyed by the
/// text, not a flag: the write may repeat what is already on the clipboard.
static PENDING_SELF_TEXT: Mutex<Option<String>> = Mutex::new(None);

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

const APP_DIR: &str = "look";
const CLIPBOARD_JSON: &str = "clipboard.json";
const CLIPBOARD_IMAGES_JSON: &str = "clipboard-images.json";
const MIGRATING_SUFFIX: &str = "migrating";

/// Where clipboard history lives: next to `look.db`. Local, not Roaming: on
/// Windows `dirs::data_dir()` is Roaming, which roaming profiles sync off the
/// machine. Same folder as before on Linux.
pub(crate) fn data_root() -> Option<&'static std::path::Path> {
    static ROOT: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        let root = dirs::data_local_dir()?.join(APP_DIR);
        if let Some(legacy) = dirs::data_dir().map(|d| d.join(APP_DIR)) {
            migrate_legacy(&legacy, &root);
        }
        Some(root)
    })
    .as_deref()
}

/// Best-effort and repeated on every launch until nothing is left behind: a
/// failed step keeps the old copy and is retried next time. Something already
/// in `to` does not mean the move finished (`clipimage` creates its folder,
/// a save writes a fresh index), so each piece is merged, never skipped.
///
/// Pictures and their index must never be split: startup drops rows whose
/// picture is missing and sweeps pictures no row names, then saves. So the
/// pictures are staged in `to` with the originals kept, the index merged,
/// and only then are the originals removed.
fn migrate_legacy(from: &std::path::Path, to: &std::path::Path) {
    if from == to || !from.exists() {
        return;
    }
    let _ = std::fs::create_dir_all(to);
    merge_index::<ClipboardEntry>(from, to, CLIPBOARD_JSON);
    let (old_pictures, new_pictures) =
        (from.join(clipimage::DIR_NAME), to.join(clipimage::DIR_NAME));
    if let Some(staged) = stage_pictures(&old_pictures, &new_pictures)
        && merge_index::<ClipboardImageEntry>(from, to, CLIPBOARD_IMAGES_JSON)
    {
        remove_pictures(&old_pictures, &staged);
    }
    // Only once empty, so later launches return early.
    let _ = std::fs::remove_dir(from);
}

/// Folds the legacy index into the one in `to`, newest first, the copy in
/// `to` winning a duplicate; the legacy file goes only once the result is
/// written. An index that does not parse is treated as empty: its rows are
/// discarded and the legacy file is removed. Limits are applied when the
/// monitor loads it.
fn merge_index<T>(from: &std::path::Path, to: &std::path::Path, name: &str) -> bool
where
    T: serde::de::DeserializeOwned + Serialize + IndexRow,
{
    let (src, dst) = (from.join(name), to.join(name));
    if !src.exists() {
        return true;
    }
    if !dst.exists() {
        return move_file(&src, &dst);
    }
    let read = |path: &std::path::Path| -> Option<Vec<T>> {
        let data = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&data).ok()
    };
    let Some(mut merged) = read(&dst) else {
        return false;
    };
    let data = match std::fs::read_to_string(&src) {
        Ok(data) => data,
        // Transient read failure: keep the legacy index for a later launch.
        Err(_) => return false,
    };
    let legacy: Vec<T> = match serde_json::from_str(&data) {
        Ok(legacy) => legacy,
        Err(_) => {
            // Persistent parse failure: discard, as documented.
            let _ = std::fs::remove_file(&src);
            return true;
        }
    };
    let mut seen: HashSet<_> = merged.iter().map(T::key).collect();
    merged.extend(legacy.into_iter().filter(|e| seen.insert(e.key())));
    merged.sort_by_key(|e| std::cmp::Reverse(e.timestamp()));
    let Ok(json) = serde_json::to_string(&merged) else {
        return false;
    };
    let tmp = temp_path(&dst);
    if files::write_private(&tmp, json).is_ok() && std::fs::rename(&tmp, &dst).is_ok() {
        let _ = std::fs::remove_file(&src);
        return true;
    }
    let _ = std::fs::remove_file(&tmp);
    false
}

/// What two index files are merged by: a row's identity, as the monitor keeps
/// one row per identity, and its age.
trait IndexRow {
    fn key(&self) -> String;
    fn timestamp(&self) -> u64;
}

/// One row per text, as [`push_entry`] keeps it.
impl IndexRow for ClipboardEntry {
    fn key(&self) -> String {
        self.text.clone()
    }
    fn timestamp(&self) -> u64 {
        self.timestamp
    }
}

/// One row per picture, as [`insert_image`] keeps it.
impl IndexRow for ClipboardImageEntry {
    fn key(&self) -> String {
        self.hash.clone()
    }
    fn timestamp(&self) -> u64 {
        self.timestamp
    }
}

/// Links or copies every legacy picture into `to`, originals kept; the ones confirmed there, or `None` if any is not.
fn stage_pictures(from: &std::path::Path, to: &std::path::Path) -> Option<Vec<std::path::PathBuf>> {
    if !from.exists() {
        return Some(Vec::new());
    }
    if std::fs::create_dir_all(to).is_err() || !to.is_dir() {
        return None;
    }
    // A copy cut short by a kill on an earlier launch.
    for entry in std::fs::read_dir(to).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().is_some_and(|ext| ext == MIGRATING_SUFFIX) {
            let _ = std::fs::remove_file(&path);
        }
    }
    let mut staged = Vec::new();
    for entry in std::fs::read_dir(from).ok()? {
        // An entry that cannot be read may be a picture: not all staged.
        let src = entry.ok()?.path();
        if !src.is_file() {
            continue;
        }
        let dst = to.join(src.file_name()?);
        if !dst.is_file() && !link_or_copy(&src, &dst) {
            return None;
        }
        staged.push(src);
    }
    Some(staged)
}

/// Drops only the legacy pictures confirmed staged, then the folder if empty.
fn remove_pictures(dir: &std::path::Path, staged: &[std::path::PathBuf]) {
    for path in staged {
        let _ = std::fs::remove_file(path);
    }
    let _ = std::fs::remove_dir(dir);
}

fn move_file(src: &std::path::Path, dst: &std::path::Path) -> bool {
    if std::fs::rename(src, dst).is_ok() {
        return true;
    }
    if link_or_copy(src, dst) {
        let _ = std::fs::remove_file(src);
        return true;
    }
    false
}

/// A second name for `src` at `dst`, so both stay; a hard link on one volume
/// (instant, no extra space), else a copy under a temporary name first, so
/// `dst` only ever appears complete.
fn link_or_copy(src: &std::path::Path, dst: &std::path::Path) -> bool {
    if std::fs::hard_link(src, dst).is_ok() {
        return true;
    }
    let tmp = temp_path(dst);
    if std::fs::copy(src, &tmp).is_ok() && std::fs::rename(&tmp, dst).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(&tmp);
    false
}

fn temp_path(path: &std::path::Path) -> std::path::PathBuf {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".");
    tmp.push(MIGRATING_SUFFIX);
    tmp.into()
}

fn data_path(name: &str) -> Option<std::path::PathBuf> {
    data_root().map(|d| d.join(name))
}

fn load_json<T: serde::de::DeserializeOwned + Default>(name: &str) -> T {
    let Some(path) = data_path(name) else {
        return T::default();
    };
    let Ok(data) = std::fs::read_to_string(&path) else {
        return T::default();
    };
    serde_json::from_str(&data).unwrap_or_default()
}

fn save_json<T: Serialize>(name: &str, value: &T) {
    let Some(path) = data_path(name) else { return };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(value) {
        let _ = files::write_private(&path, json);
    }
}

fn load_entries() -> Vec<ClipboardEntry> {
    load_json(CLIPBOARD_JSON)
}

fn save_entries(entries: &[ClipboardEntry]) {
    save_json(CLIPBOARD_JSON, &entries);
}

/// A row whose file is gone is dropped: the pixels are the clip.
fn load_images() -> Vec<ClipboardImageEntry> {
    let entries: Vec<ClipboardImageEntry> = load_json(CLIPBOARD_IMAGES_JSON);
    entries
        .into_iter()
        .filter(|entry| clipimage::existing_path(&entry.hash).is_some())
        .collect()
}

fn save_images(images: &[ClipboardImageEntry]) {
    save_json(CLIPBOARD_IMAGES_JSON, &images);
    clipimage::sweep_orphans(
        &images
            .iter()
            .map(|e| e.hash.clone())
            .collect::<HashSet<_>>(),
    );
}

/// Mark that Look is about to write to clipboard - monitor should skip the next change.
pub fn mark_self_write() {
    SKIP_NEXT.store(true, Ordering::Relaxed);
}

/// Start background clipboard polling thread.
pub fn start_monitor() {
    std::thread::spawn(|| {
        let mut entries = load_entries();
        let mut images = load_images();
        {
            // Limits read under the lock `reload_from_config` takes, so a reload
            // during the load is never lost.
            let mut lock = STATE.lock().unwrap();
            let max_entries = crate::config::clipboard_history_limit();
            let max_images = crate::config::clipboard_image_limit();
            entries.truncate(max_entries);
            images.truncate(max_images);
            let last_text = entries.first().map(|e| e.text.clone()).unwrap_or_default();
            save_images(&images);
            let mut state = ClipboardState {
                entries,
                images,
                last_text,
                last_image_hash: String::new(),
                max_entries,
                max_images,
            };
            // Switched off while Look was closed: the file was edited by hand.
            if !crate::config::clipboard_history_enabled() {
                ENABLED.store(false, Ordering::Relaxed);
                forget(&mut state);
            }
            *lock = Some(state);
        }

        let mut clipboard = connect();

        let mut image_backoff = IMAGE_POLL_MIN_TICKS;
        let mut image_wait = 0;

        loop {
            std::thread::sleep(Duration::from_millis(POLL_MS));
            if !history_enabled() {
                continue;
            }

            // A copy carrying text is not an image copy, and the cheap read
            // is the one that runs every poll.
            if let Ok(text) = clipboard.get_text() {
                image_backoff = IMAGE_POLL_MIN_TICKS;
                image_wait = 0;
                capture_text(&mut clipboard, text);
                continue;
            }

            if image_wait > 0 {
                image_wait -= 1;
                continue;
            }
            image_backoff = if capture_image(&mut clipboard) {
                IMAGE_POLL_MIN_TICKS
            } else {
                (image_backoff * 2).min(IMAGE_POLL_MAX_TICKS)
            };
            image_wait = image_backoff;
        }
    });
}

/// Waits for a clipboard handle, however long it takes. Look can be up before
/// the session's clipboard is reachable: where the compositor offers no
/// data-control protocol the handle is an X11 connection, and GNOME starts
/// XWayland on demand. One failed try used to end the history for the run.
fn connect() -> arboard::Clipboard {
    let mut wait = CONNECT_RETRY_MIN;
    let mut waited = false;
    loop {
        match arboard::Clipboard::new() {
            Ok(clipboard) => {
                if waited {
                    eprintln!("[clipboard] handle acquired, history is recording");
                }
                return clipboard;
            }
            // Said once: the retry runs for as long as the app does.
            Err(e) if !waited => {
                eprintln!("[clipboard] no handle yet, retrying: {e}");
                waited = true;
            }
            Err(_) => {}
        }
        std::thread::sleep(wait);
        wait = (wait * 2).min(CONNECT_RETRY_MAX);
    }
}

fn capture_text(clipboard: &mut arboard::Clipboard, text: String) {
    if text.is_empty() || text.len() > MAX_ENTRY_BYTES {
        return;
    }

    // Before the `last_text` check: a repeat copy publishes the same path.
    let own_write = claim_self_text(&text);

    {
        let mut lock = STATE.lock().unwrap();
        let Some(state) = lock.as_mut() else { return };

        if text == state.last_text {
            return;
        }

        // Before the marker is read: a secret is asked about once, not on
        // every poll it stays on the clipboard.
        state.last_text = text.clone();

        // Skip if this was Look's own write
        if own_write || SKIP_NEXT.swap(false, Ordering::Relaxed) {
            return;
        }
    }

    // Outside the lock: it talks to the compositor.
    if clipsecret::current_is_marked() {
        return;
    }
    // The marker was read after the text: a copy in between means it was
    // another clip's marker. The next poll files the new clip.
    if clipboard.get_text().ok().as_ref() != Some(&text) {
        // Not seen after all: copied again, it gets asked about again.
        if let Some(state) = STATE.lock().unwrap().as_mut()
            && state.last_text == text
        {
            state.last_text.clear();
        }
        return;
    }

    let mut lock = STATE.lock().unwrap();
    let Some(state) = lock.as_mut() else { return };
    if history_enabled() {
        push_entry(state, text, None);
    }
}

fn claim_self_text(text: &str) -> bool {
    let mut pending = PENDING_SELF_TEXT.lock().unwrap();
    if pending.as_deref() == Some(text) {
        *pending = None;
        return true;
    }
    false
}

/// The picture on the clipboard and the hash of its pixels, if it is one the
/// history can hold.
fn read_image(clipboard: &mut arboard::Clipboard) -> Option<(arboard::ImageData<'static>, String)> {
    let image = clipboard.get_image().ok()?;
    if image.width == 0 || image.height == 0 || image.width * image.height > clipimage::MAX_PIXELS {
        return None;
    }
    let hash = clipimage::hash_pixels(image.width as u32, image.height as u32, &image.bytes);
    Some((image, hash))
}

/// Whether a new picture was filed, which decides how soon to look again. The
/// lock is not held across the encode: that would stall a `ci"` query.
fn capture_image(clipboard: &mut arboard::Clipboard) -> bool {
    let Some((image, hash)) = read_image(clipboard) else {
        return false;
    };
    let width = image.width as u32;
    let height = image.height as u32;

    match STATE.lock().unwrap().as_ref() {
        Some(state) if state.last_image_hash == hash => return false,
        Some(_) => {}
        None => return false,
    }

    // Remembered, so the same picture is not asked about on every poll.
    if clipsecret::current_is_marked() {
        swap_last_image_hash(hash);
        return false;
    }
    // As for text: the marker has to be this picture's own.
    if read_image(clipboard).is_none_or(|(_, current)| current != hash) {
        return false;
    }

    let Some(stored) = clipimage::store(width, height, &image.bytes) else {
        return false;
    };
    // Before the lock: it talks to the compositor.
    let source = focused_app();

    let mut lock = STATE.lock().unwrap();
    let Some(state) = lock.as_mut() else {
        return false;
    };
    if !history_enabled() {
        // Switched off during the encode, after the sweep: the files just
        // written go the same way.
        save_images(&state.images);
        return false;
    }
    state.last_image_hash = stored.hash.clone();
    insert_image(
        &mut state.images,
        ClipboardImageEntry {
            hash: stored.hash,
            timestamp: now_secs(),
            width: stored.width,
            height: stored.height,
            byte_size: stored.byte_size,
            source,
        },
        state.max_images,
    );
    save_images(&state.images);
    true
}

/// `None` on a session that will not say (GNOME and KDE Wayland); the row
/// words that as "screen", as macOS does.
fn focused_app() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        crate::platform::linux::focused_app::focused_app_name()
    }

    #[cfg(target_os = "windows")]
    {
        crate::platform::windows::process::focused_app_name()
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        None
    }
}

/// Insert `text` at the head of the history, dropping any earlier copy of it.
/// `payload` overrides what re-copying the entry writes to the clipboard.
fn push_entry(state: &mut ClipboardState, text: String, payload: Option<String>) {
    state.entries.retain(|e| e.text != text);
    state.entries.insert(
        0,
        ClipboardEntry {
            char_count: text.chars().count(),
            line_count: text.lines().count(),
            text,
            timestamp: now_secs(),
            payload,
        },
    );
    state.entries.truncate(state.max_entries);
    save_entries(&state.entries);
}

/// Drops any older row for the same pixels: the file is named after them, so
/// two rows would point at one picture.
fn insert_image(images: &mut Vec<ClipboardImageEntry>, entry: ClipboardImageEntry, limit: usize) {
    images.retain(|e| e.hash != entry.hash);
    images.insert(0, entry);
    images.truncate(limit);
}

/// Re-reads the clipboard section of `~/.look/config` and applies it to the running
/// monitor (trimming and persisting any entries beyond a lowered limit), so file-only
/// clipboard settings take effect on config reload without a restart. One reload entry
/// point for the whole subsystem: adding a clipboard key means another apply line here,
/// not a new function wired into `reload_config`.
pub fn reload_from_config() {
    let mut lock = STATE.lock().unwrap();
    if let Some(state) = lock.as_mut() {
        let enabled = crate::config::clipboard_history_enabled();
        if ENABLED.swap(enabled, Ordering::Relaxed) && !enabled {
            forget(state);
        }
        state.max_entries = crate::config::clipboard_history_limit();
        if state.entries.len() > state.max_entries {
            state.entries.truncate(state.max_entries);
            save_entries(&state.entries);
        }
        state.max_images = crate::config::clipboard_image_limit();
        if state.images.len() > state.max_images {
            state.images.truncate(state.max_images);
            save_images(&state.images);
        }
    }
}

/// Whether clips are being recorded, for the empty state of `c"` and `ci"`.
pub fn history_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// History switched off: what was kept goes too, from memory and from disk.
/// Someone turning it off for privacy does not expect the old clips to stay.
fn forget(state: &mut ClipboardState) {
    state.entries.clear();
    state.images.clear();
    state.last_text.clear();
    state.last_image_hash.clear();
    save_entries(&state.entries);
    // Saving sweeps, so the pixels go with the rows.
    save_images(&state.images);
}

pub fn get_clipboard_history(query: &str) -> Vec<ClipboardEntry> {
    let lock = STATE.lock().unwrap();
    let Some(state) = lock.as_ref() else {
        return vec![];
    };
    if query.is_empty() {
        return state.entries.clone();
    }
    let q = query.to_lowercase();
    state
        .entries
        .iter()
        .filter(|e| e.text.to_lowercase().contains(&q))
        .cloned()
        .collect()
}

fn remove_clipboard_entry(entries: &mut Vec<ClipboardEntry>, timestamp: u64, text: &str) -> bool {
    let Some(index) = entries
        .iter()
        .position(|entry| entry.timestamp == timestamp && entry.text == text)
    else {
        return false;
    };
    entries.remove(index);
    true
}
pub fn delete_clipboard_entry(timestamp: u64, text: &str) -> bool {
    let mut lock = STATE.lock().unwrap();
    let Some(state) = lock.as_mut() else {
        return false;
    };
    if !remove_clipboard_entry(&mut state.entries, timestamp, text) {
        return false;
    }
    save_entries(&state.entries);
    true
}

/// Every copied image, newest first. Capped at tens of rows, so it travels
/// whole and `ci"word` filters it where the row's words are written.
pub fn get_clipboard_images() -> Vec<ClipboardImageRow> {
    let lock = STATE.lock().unwrap();
    let Some(state) = lock.as_ref() else {
        return vec![];
    };
    state
        .images
        .iter()
        .filter_map(|entry| {
            Some(ClipboardImageRow {
                thumb_path: clipimage::thumbnail_path(&entry.hash)?
                    .to_string_lossy()
                    .into_owned(),
                entry: entry.clone(),
            })
        })
        .collect()
}
pub fn delete_clipboard_image(hash: &str) -> bool {
    let mut lock = STATE.lock().unwrap();
    let Some(state) = lock.as_mut() else {
        return false;
    };
    let before = state.images.len();
    state.images.retain(|entry| entry.hash != hash);
    if state.images.len() == before {
        return false;
    }
    // Saving sweeps, so the pixels go with the row.
    save_images(&state.images);
    true
}

/// Back on the clipboard as pixels and as a file, so it pastes into an editor
/// and into a file manager alike.
pub fn copy_clipboard_image(hash: String) -> Result<(), String> {
    let path = clipimage::file_path(&hash).ok_or("no clipboard image directory")?;
    if !path.exists() {
        return Err("the image is no longer on disk".to_string());
    }
    // The pixels are filed already, so the monitor must not file them again.
    let previous = swap_last_image_hash(hash);
    // Before the write: the Linux grab publishes the path as it takes.
    set_pending_self_text(Some(path.to_string_lossy().into_owned()));

    match write_image(&path) {
        Ok(true) => Ok(()),
        // Pixels alone: nothing will ever spend the claim.
        Ok(false) => {
            set_pending_self_text(None);
            Ok(())
        }
        Err(e) => {
            set_pending_self_text(None);
            swap_last_image_hash(previous);
            Err(e)
        }
    }
}

fn set_pending_self_text(text: Option<String>) {
    *PENDING_SELF_TEXT.lock().unwrap() = text;
}

/// Whether the write published the path as text alongside the pixels.
fn write_image(path: &std::path::Path) -> Result<bool, String> {
    #[cfg(target_os = "linux")]
    {
        crate::platform::linux::clipboard::copy_image(path)
    }

    #[cfg(target_os = "windows")]
    {
        let (width, height, rgba) =
            clipimage::read_rgba(path).ok_or("the image could not be read")?;
        let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        clipboard
            .set_image(arboard::ImageData {
                width: width as usize,
                height: height as usize,
                bytes: rgba.into(),
            })
            .map_err(|e| e.to_string())?;
        // Windows replaces the clipboard with the pixels alone.
        Ok(false)
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = path;
        Err("image clipboard not supported on this platform".to_string())
    }
}

/// Hands back the previous hash, so a failed write can put it back.
fn swap_last_image_hash(hash: String) -> String {
    let mut lock = STATE.lock().unwrap();
    match lock.as_mut() {
        Some(state) => std::mem::replace(&mut state.last_image_hash, hash),
        None => String::new(),
    }
}
pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    mark_self_write();

    // The same GTK owner as a file or an image copy: arboard reaches the
    // clipboard through X11 wherever the compositor offers no data-control
    // protocol, which on GNOME means a copy fails with XWayland out of reach.
    #[cfg(target_os = "linux")]
    {
        crate::platform::linux::clipboard::copy_text(text)
    }

    #[cfg(not(target_os = "linux"))]
    {
        let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        clipboard.set_text(text).map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// Copy `text` but file it under `label` in the history. `last_text` is set so
/// the monitor doesn't race a second, unlabelled entry for the same write.
pub fn copy_to_clipboard_labeled(text: String, label: String) -> Result<(), String> {
    copy_to_clipboard(&text)?;
    let mut lock = STATE.lock().unwrap();
    if let Some(state) = lock.as_mut() {
        state.last_text = text.clone();
        // The entry is recorded here, so the monitor has nothing left to skip.
        // Leaving the flag armed would swallow the next external copy instead.
        SKIP_NEXT.store(false, Ordering::Relaxed);
        if history_enabled() {
            push_entry(state, label, Some(text));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        ClipboardEntry, ClipboardImageEntry, insert_image, migrate_legacy, remove_clipboard_entry,
    };

    fn image(hash: &str, timestamp: u64) -> ClipboardImageEntry {
        ClipboardImageEntry {
            hash: hash.to_owned(),
            timestamp,
            width: 8,
            height: 8,
            byte_size: 64,
            source: None,
        }
    }

    fn entry(text: &str, timestamp: u64) -> ClipboardEntry {
        ClipboardEntry {
            text: text.to_owned(),
            timestamp,
            char_count: text.chars().count(),
            line_count: text.lines().count(),
            payload: None,
        }
    }

    #[test]
    fn removes_the_matching_entry_instead_of_a_filtered_position() {
        let mut entries = vec![entry("unrelated", 10), entry("needle", 20)];

        assert!(remove_clipboard_entry(&mut entries, 20, "needle"));
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].text, "unrelated");
    }

    #[test]
    fn keeps_history_unchanged_when_identity_does_not_match() {
        let mut entries = vec![entry("same timestamp", 10)];

        assert!(!remove_clipboard_entry(&mut entries, 10, "different text"));
        assert_eq!(entries.len(), 1);
    }

    /// One row per picture, back on top when it returns, and the list stays
    /// within its limit: the file is named after the pixels, so two rows would
    /// point at one picture.
    #[test]
    fn an_image_list_dedupes_by_hash_and_stays_bounded() {
        let mut images = vec![image("aaaa", 10)];
        insert_image(&mut images, image("bbbb", 20), 3);
        insert_image(&mut images, image("aaaa", 30), 3);

        assert_eq!(images.len(), 2);
        assert_eq!(images[0].hash, "aaaa");
        assert_eq!(images[0].timestamp, 30);

        for i in 0..3 {
            insert_image(&mut images, image(&format!("hash{i}"), i), 3);
        }
        // The oldest went, not the newest: each row is a file on disk.
        assert_eq!(images.len(), 3);
        assert_eq!(images[0].hash, "hash2");
        assert!(!images.iter().any(|e| e.hash == "bbbb"));
    }

    fn scratch(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("look-migrate-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn migration_moves_index_and_images_together() {
        let root = scratch("ok");
        let (old, new) = (root.join("roaming"), root.join("local"));
        std::fs::create_dir_all(old.join("clipboard-images").join("not-a-picture")).unwrap();
        std::fs::write(old.join("clipboard-images").join("aaaa.png"), b"px").unwrap();
        std::fs::write(old.join("clipboard-images.json"), b"[]").unwrap();
        std::fs::write(old.join("clipboard.json"), b"[]").unwrap();
        std::fs::create_dir_all(new.join("clipboard-images")).unwrap();
        std::fs::write(
            new.join("clipboard-images").join("bbbb.png.migrating"),
            b"p",
        )
        .unwrap();

        migrate_legacy(&old, &new);

        assert!(new.join("clipboard-images").join("aaaa.png").exists());
        assert!(
            !new.join("clipboard-images")
                .join("bbbb.png.migrating")
                .exists()
        );
        assert!(new.join("clipboard-images.json").exists());
        assert!(new.join("clipboard.json").exists());
        // A stray folder neither blocks the index nor is deleted.
        assert!(!old.join("clipboard-images.json").exists());
        assert!(!old.join("clipboard-images").join("aaaa.png").exists());
        assert!(old.join("clipboard-images").join("not-a-picture").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_full_migration_removes_the_legacy_folder() {
        let root = scratch("empty");
        let (old, new) = (root.join("roaming"), root.join("local"));
        std::fs::create_dir_all(old.join("clipboard-images")).unwrap();
        std::fs::write(old.join("clipboard-images").join("aaaa.png"), b"px").unwrap();
        std::fs::write(old.join("clipboard-images.json"), b"[]").unwrap();

        migrate_legacy(&old, &new);

        assert!(!old.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A file where the image folder must go makes staging fail.
    #[test]
    fn a_failed_image_move_keeps_the_legacy_index() {
        let root = scratch("fail");
        let (old, new) = (root.join("roaming"), root.join("local"));
        std::fs::create_dir_all(old.join("clipboard-images")).unwrap();
        std::fs::write(old.join("clipboard-images").join("aaaa.png"), b"px").unwrap();
        std::fs::write(old.join("clipboard-images.json"), b"[]").unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("clipboard-images"), b"not a folder").unwrap();

        migrate_legacy(&old, &new);

        assert!(old.join("clipboard-images.json").exists());
        assert!(old.join("clipboard-images").join("aaaa.png").exists());
        assert!(!new.join("clipboard-images.json").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A folder named like Local's index makes the merge fail; the staged copies may be swept, the originals must survive.
    #[test]
    fn a_failed_index_merge_keeps_the_legacy_pictures() {
        let root = scratch("index");
        let (old, new) = (root.join("roaming"), root.join("local"));
        std::fs::create_dir_all(old.join("clipboard-images")).unwrap();
        std::fs::write(old.join("clipboard-images").join("aaaa.png"), b"px").unwrap();
        std::fs::write(old.join("clipboard-images.json"), b"[]").unwrap();
        std::fs::create_dir_all(new.join("clipboard-images.json")).unwrap();

        migrate_legacy(&old, &new);

        assert!(new.join("clipboard-images").join("aaaa.png").exists());
        assert!(old.join("clipboard-images").join("aaaa.png").exists());
        assert!(old.join("clipboard-images.json").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_legacy_index_that_does_not_parse_is_dropped() {
        let root = scratch("corrupt");
        let (old, new) = (root.join("roaming"), root.join("local"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(old.join("clipboard.json"), b"[{\"text\": \"cut sh").unwrap();
        let local = serde_json::to_string(&vec![entry("new", 30)]).unwrap();
        std::fs::write(new.join("clipboard.json"), &local).unwrap();

        migrate_legacy(&old, &new);

        // Legacy broken → deleted; Local stays intact.
        assert!(!old.join("clipboard.json").exists());
        assert_eq!(
            std::fs::read_to_string(new.join("clipboard.json")).unwrap(),
            local
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A legacy index that cannot be read (here: a folder) is kept for a retry.
    #[test]
    fn a_legacy_index_that_cannot_be_read_is_kept() {
        let root = scratch("unreadable");
        let (old, new) = (root.join("roaming"), root.join("local"));
        std::fs::create_dir_all(old.join("clipboard.json")).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        let local = serde_json::to_string(&vec![entry("new", 30)]).unwrap();
        std::fs::write(new.join("clipboard.json"), &local).unwrap();

        migrate_legacy(&old, &new);

        assert!(old.join("clipboard.json").is_dir());
        assert_eq!(
            std::fs::read_to_string(new.join("clipboard.json")).unwrap(),
            local
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Local already has an index and some pictures, as after a failed launch; on a duplicate, Local's row wins.
    #[test]
    fn a_retry_merges_into_what_local_already_has() {
        let root = scratch("retry");
        let (old, new) = (root.join("roaming"), root.join("local"));
        std::fs::create_dir_all(old.join("clipboard-images")).unwrap();
        std::fs::write(old.join("clipboard-images").join("aaaa.png"), b"px").unwrap();
        std::fs::write(old.join("clipboard-images").join("bbbb.png"), b"px").unwrap();
        fn write<T: serde::Serialize>(path: std::path::PathBuf, value: &T) {
            std::fs::write(path, serde_json::to_string(value).unwrap()).unwrap();
        }
        write(
            old.join("clipboard-images.json"),
            &vec![image("aaaa", 10), image("bbbb", 5)],
        );
        write(
            old.join("clipboard.json"),
            &vec![entry("old", 10), entry("both", 5)],
        );
        std::fs::create_dir_all(new.join("clipboard-images")).unwrap();
        std::fs::write(new.join("clipboard-images").join("bbbb.png"), b"px").unwrap();
        write(new.join("clipboard-images.json"), &vec![image("bbbb", 30)]);
        write(
            new.join("clipboard.json"),
            &vec![entry("new", 30), entry("both", 20)],
        );

        migrate_legacy(&old, &new);

        let read = |name: &str| std::fs::read_to_string(new.join(name)).unwrap();
        let texts: Vec<ClipboardEntry> = serde_json::from_str(&read("clipboard.json")).unwrap();
        let texts: Vec<_> = texts
            .iter()
            .map(|e| (e.text.as_str(), e.timestamp))
            .collect();
        assert_eq!(texts, [("new", 30), ("both", 20), ("old", 10)]);
        let images: Vec<ClipboardImageEntry> =
            serde_json::from_str(&read("clipboard-images.json")).unwrap();
        let hashes: Vec<_> = images
            .iter()
            .map(|e| (e.hash.as_str(), e.timestamp))
            .collect();
        assert_eq!(hashes, [("bbbb", 30), ("aaaa", 10)]);
        assert!(new.join("clipboard-images").join("aaaa.png").exists());
        assert!(!old.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
