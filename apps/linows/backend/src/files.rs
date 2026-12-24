use serde::Serialize;

#[derive(Serialize)]
pub struct FileMeta {
    pub size: Option<u64>,
    pub modified: Option<String>,
    pub is_image: bool,
    /// A block's row says nothing about what it points at (`format = "json"`
    /// carries a path and no kind), so the panel asks the filesystem which
    /// preview to draw.
    pub is_dir: bool,
}

const IMAGE_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "bmp", "tiff", "tif", "webp", "svg", "ico", "heic",
];
pub fn get_file_meta(path: &str) -> FileMeta {
    let p = std::path::Path::new(path);
    let meta = std::fs::metadata(p).ok();

    // A directory's own length is its entry table (4 KB on ext4, 0 on NTFS),
    // not its contents; folders show item counts instead.
    let size = meta.as_ref().filter(|m| !m.is_dir()).map(|m| m.len());

    let modified = meta.as_ref().and_then(|m| {
        let local = chrono::DateTime::<chrono::Local>::from(m.modified().ok()?);
        Some(local.format(MODIFIED_FORMAT).to_string())
    });

    let is_image = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| IMAGE_EXTENSIONS.contains(&e.to_lowercase().as_str()))
        .unwrap_or(false);

    FileMeta {
        size,
        modified,
        is_image,
        is_dir: meta.as_ref().map(|m| m.is_dir()).unwrap_or(false),
    }
}
pub fn get_app_version(path: &str) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        crate::platform::linux::version::read(path)
    }
    #[cfg(target_os = "windows")]
    {
        crate::platform::windows::version::read(path)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = path;
        None
    }
}
pub fn is_dev_build() -> bool {
    cfg!(debug_assertions)
}

pub fn copy_files_to_clipboard(paths: &[String]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    crate::clipboard::mark_self_write();

    #[cfg(target_os = "linux")]
    {
        crate::platform::linux::clipboard::copy_files(paths)
    }

    #[cfg(target_os = "windows")]
    {
        crate::platform::windows::clipboard::copy_files(paths)
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = paths;
        Err("file clipboard not supported on this platform".to_string())
    }
}
/// Look's folder under the user's data directory.
const DATA_DIR_NAME: &str = "look";

/// The user alone: the clipboard history, the databases and the control
/// socket live in the data dir.
#[cfg(unix)]
const PRIVATE_DIR_MODE: u32 = 0o700;
#[cfg(unix)]
const PRIVATE_FILE_MODE: u32 = 0o600;

/// Where Look keeps what it writes for itself: `~/.local/share/look`,
/// `%APPDATA%\look`.
pub fn data_dir() -> Option<std::path::PathBuf> {
    dirs::data_dir().map(|dir| dir.join(DATA_DIR_NAME))
}

/// Where Look keeps what stays on this machine: `~/.local/share/look`,
/// `%LOCALAPPDATA%\look`.
pub fn local_data_dir() -> Option<std::path::PathBuf> {
    dirs::data_local_dir().map(|dir| dir.join(DATA_DIR_NAME))
}

/// Closes the data dir to other users, one from an older Look included.
/// Windows keeps both of its folders inside the profile, which already is.
pub fn make_data_dir_private() {
    #[cfg(unix)]
    for dir in [data_dir(), local_data_dir()].into_iter().flatten() {
        make_private(&dir);
    }
}

#[cfg(unix)]
fn make_private(dir: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;

    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(PRIVATE_DIR_MODE));
}

/// Writes a file only the user can read. The mode is for a file made here;
/// an older one keeps its own, behind the private dir.
pub fn write_private(path: &std::path::Path, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    use std::io::Write;

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(PRIVATE_FILE_MODE);
    }
    options.open(path)?.write_all(contents.as_ref())
}

pub fn get_home_dir() -> Option<String> {
    // Windows has USERPROFILE, not HOME - prefer it there so JS-side quick
    // folders (Desktop/Documents/…) resolve. Fall back to HOME for Linux/macOS.
    #[cfg(target_os = "windows")]
    {
        std::env::var("USERPROFILE")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| std::env::var("HOME").ok())
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var("HOME").ok()
    }
}

#[derive(Serialize)]
pub struct QuickFolder {
    pub title: String,
    pub path: String,
}

/// Resolve the user's "quick" home folders for the search-time pin list.
/// On Windows, uses `SHGetKnownFolderPath` because Desktop/Documents/etc.
/// are routinely redirected (OneDrive, Group Policy) and the `~\Desktop`
/// guess is unreliable. On Linux/macOS, falls back to `$HOME/<name>` and
/// drops folders that don't exist.
pub fn get_quick_folders() -> Vec<QuickFolder> {
    #[cfg(target_os = "windows")]
    {
        let mut folders: Vec<QuickFolder> = crate::platform::windows::known_folders::list()
            .into_iter()
            .map(|(title, path)| QuickFolder { title, path })
            .collect();
        // The Recycle Bin is a shell namespace, not a real directory, so it's
        // pinned with a `shell:` location that `open_path` hands to Explorer -
        // the Windows analogue of Linux's pinned Trash (Ctrl+D empties it).
        folders.push(QuickFolder {
            title: "Recycle Bin".to_string(),
            path: "shell:RecycleBinFolder".to_string(),
        });
        folders
    }
    #[cfg(not(target_os = "windows"))]
    {
        let Some(home) = std::env::var("HOME").ok().filter(|v| !v.is_empty()) else {
            return Vec::new();
        };
        // macOS uses "Movies" where Windows/Linux use "Videos"; pick the one
        // the platform's native file manager shows so typing what the user
        // sees pins it.
        #[cfg(target_os = "macos")]
        let names: &[&str] = &[
            "Desktop",
            "Documents",
            "Downloads",
            "Pictures",
            "Movies",
            "Music",
        ];
        #[cfg(not(target_os = "macos"))]
        let names: &[&str] = &[
            "Desktop",
            "Documents",
            "Downloads",
            "Pictures",
            "Videos",
            "Music",
        ];

        let mut folders: Vec<QuickFolder> = names
            .iter()
            .filter_map(|n| {
                let path = format!("{home}/{n}");
                std::path::Path::new(&path).is_dir().then(|| QuickFolder {
                    title: (*n).to_string(),
                    path,
                })
            })
            .collect();

        #[cfg(target_os = "linux")]
        if let Some(trash_dir) = crate::trash::linux_trash_dir() {
            let files_dir = trash_dir.join("files");
            if files_dir.is_dir() {
                folders.push(QuickFolder {
                    title: "Trash".to_string(),
                    path: files_dir.to_string_lossy().into_owned(),
                });
            }
        }

        folders
    }
}

const AUDIO_EXTENSIONS: &[&str] = &["mp3", "m4a", "wav", "aac", "flac", "ogg", "aiff", "alac"];
pub fn scan_music_folder(folder: &str) -> Vec<String> {
    let dir = std::path::Path::new(folder);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return vec![];
    };
    let mut files: Vec<String> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if !path.is_file() {
                return None;
            }
            let ext = path.extension()?.to_str()?.to_lowercase();
            if AUDIO_EXTENSIONS.contains(&ext.as_str()) {
                Some(path.to_string_lossy().to_string())
            } else {
                None
            }
        })
        .collect();
    files.sort();
    files
}

pub fn list_fonts() -> Vec<String> {
    #[cfg(target_os = "linux")]
    {
        crate::platform::linux::fonts::list()
    }
    #[cfg(target_os = "windows")]
    {
        crate::platform::windows::fonts::list()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Vec::new()
    }
}
/// List the contents of a directory for folder preview.
/// Returns items (folders first, then files, alphabetically), capped at 30.
pub const LIST_FOLDER_CAP: usize = 30;

#[derive(Serialize)]
pub struct FolderEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: Option<u64>,
}

#[derive(Serialize)]
pub struct FolderListing {
    pub items: Vec<FolderEntry>,
    pub file_count: usize,
    pub folder_count: usize,
    pub truncated: bool,
}
pub fn list_folder(path: &str) -> Option<FolderListing> {
    let entries = std::fs::read_dir(path).ok()?;

    let mut folders: Vec<String> = Vec::new();
    let mut files: Vec<String> = Vec::new();

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            folders.push(name);
        } else {
            files.push(name);
        }
    }

    folders.sort_by_key(|a| a.to_ascii_lowercase());
    files.sort_by_key(|a| a.to_ascii_lowercase());

    let folder_count = folders.len();
    let file_count = files.len();
    let total = folder_count + file_count;

    let mut items: Vec<FolderEntry> = Vec::with_capacity(total.min(LIST_FOLDER_CAP));
    for name in &folders {
        if items.len() >= LIST_FOLDER_CAP {
            break;
        }
        items.push(FolderEntry {
            name: name.clone(),
            is_dir: true,
            size: None,
        });
    }
    for name in &files {
        if items.len() >= LIST_FOLDER_CAP {
            break;
        }
        let file_size = std::fs::metadata(std::path::Path::new(path).join(name))
            .ok()
            .map(|m| m.len());
        items.push(FolderEntry {
            name: name.clone(),
            is_dir: false,
            size: file_size,
        });
    }

    Some(FolderListing {
        truncated: total > LIST_FOLDER_CAP,
        items,
        file_count,
        folder_count,
    })
}

/// The preview's "Modified", in the user's own time zone.
const MODIFIED_FORMAT: &str = "%Y-%m-%d %H:%M";

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    const MODE_BITS: u32 = 0o777;
    const OPEN_DIR_MODE: u32 = 0o755;

    fn mode(path: &std::path::Path) -> u32 {
        std::fs::metadata(path)
            .expect("metadata")
            .permissions()
            .mode()
            & MODE_BITS
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("look-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_data_dir_from_an_older_look_is_closed() {
        let dir = scratch("dir");
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(OPEN_DIR_MODE))
            .expect("chmod");

        make_private(&dir);

        assert_eq!(mode(&dir), PRIVATE_DIR_MODE);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_private_file_is_readable_by_its_owner_alone() {
        let dir = scratch("file");
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("clipboard.json");

        write_private(&path, "[]").expect("write");
        assert_eq!(mode(&path), PRIVATE_FILE_MODE);
        // A second write replaces the contents, it does not append.
        write_private(&path, "{}").expect("rewrite");
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "{}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
