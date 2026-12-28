//! Where the index database lives. The shells and the CLI read the same file,
//! so they all ask here.

use std::env;
use std::path::PathBuf;

/// Overrides everything, for tests and for a second instance beside the real one.
pub const ENV_DB_PATH: &str = "LOOK_DB_PATH";

const APP_DIR: &str = "look";
const DB_FILE: &str = "look.db";
const FALLBACK_DIR: &str = ".look";

pub fn default_db_path() -> PathBuf {
    if let Some(custom) = set_var(ENV_DB_PATH) {
        return PathBuf::from(custom);
    }
    if let Some(dir) = platform_data_dir() {
        return dir.join(APP_DIR).join(DB_FILE);
    }
    let home = env::var("HOME")
        .or_else(|_| env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(FALLBACK_DIR).join(DB_FILE)
}

/// A variable that is set to something; set but blank counts as unset.
fn set_var(name: &str) -> Option<String> {
    let value = env::var(name).ok()?;
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

#[cfg(target_os = "macos")]
fn platform_data_dir() -> Option<PathBuf> {
    let home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
    Some(
        PathBuf::from(home)
            .join("Library")
            .join("Application Support"),
    )
}

#[cfg(target_os = "windows")]
fn platform_data_dir() -> Option<PathBuf> {
    set_var("LOCALAPPDATA").map(PathBuf::from)
}

#[cfg(target_os = "linux")]
fn platform_data_dir() -> Option<PathBuf> {
    set_var("XDG_DATA_HOME").map(PathBuf::from).or_else(|| {
        env::var("HOME")
            .ok()
            .map(|home| PathBuf::from(home).join(".local").join("share"))
    })
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn platform_data_dir() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_platform_dir_holds_the_app_folder() {
        let Some(dir) = platform_data_dir() else {
            return;
        };
        let path = dir.join(APP_DIR).join(DB_FILE);
        assert!(path.ends_with("look/look.db"));
        #[cfg(target_os = "macos")]
        assert!(
            path.to_string_lossy()
                .contains("Library/Application Support")
        );
    }
}
