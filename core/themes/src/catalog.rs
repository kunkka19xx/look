//! Which themes exist: the built-ins compiled in, and the ones installed
//! under `~/.look/themes/<id>/theme.toml`.

use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::layer::{self, Layer, ThemeFile};
use crate::platform::{Appearance, CUSTOM, Platform, SURFACE, Surface};

pub const THEME_KEY: &str = "ui_theme";
pub const HIDDEN_THEMES_KEY: &str = "hidden_themes";
const HIDDEN_THEMES_SEPARATOR: char = ',';
const THEMES_DIR_NAME: &str = ".look/themes";
pub(crate) const THEME_FILE_NAME: &str = "theme.toml";
/// Beside a theme from lookbook: the hash its catalog gave it.
pub(crate) const HASH_FILE_NAME: &str = ".lookbook";
const CUSTOM_NAME: &str = "Custom";
/// How many themes an `extends` chain may load, counting the theme itself.
const MAX_EXTENDS_DEPTH: usize = 8;

const BUILTIN: &[(&str, &str)] = &[
    ("catppuccin", include_str!("../builtin/catppuccin.toml")),
    ("tokyo-night", include_str!("../builtin/tokyo-night.toml")),
    ("rose-pine", include_str!("../builtin/rose-pine.toml")),
    ("gruvbox", include_str!("../builtin/gruvbox.toml")),
    ("dracula", include_str!("../builtin/dracula.toml")),
    ("kanagawa", include_str!("../builtin/kanagawa.toml")),
    ("kindle", include_str!("../builtin/kindle.toml")),
    ("liquid", include_str!("../builtin/liquid.toml")),
];

/// Where installed themes live: `~/.look/themes`.
pub fn themes_dir(home: &Path) -> PathBuf {
    home.join(THEMES_DIR_NAME)
}

/// Spellings the macOS config has written, compared lowercased.
const ALIASES: &[(&str, &str)] = &[("tokyonight", "tokyo-night"), ("rosepine", "rose-pine")];

/// The id `raw` names: trimmed, lowercased, an old spelling mapped.
pub fn canonical_id(raw: &str) -> String {
    let id = raw.trim().to_ascii_lowercase();
    ALIASES
        .iter()
        .find(|(alias, _)| *alias == id)
        .map_or(id, |(_, canonical)| canonical.to_string())
}

pub(crate) fn is_builtin(id: &str) -> bool {
    id == CUSTOM || BUILTIN.iter().any(|(builtin, _)| *builtin == id)
}

/// A folder name that can be an id: lowercase letters, digits, - and _.
/// Lowercase only, so an id names one folder on every filesystem.
pub(crate) fn plain_id(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '-' | '_'))
}

/// Installed theme ids, sorted, with warnings for folders that cannot be one.
pub(crate) fn installed(dir: &Path, warnings: &mut Vec<String>) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.path().join(THEME_FILE_NAME).is_file())
        .filter_map(|entry| {
            let id = entry.file_name().to_string_lossy().into_owned();
            if !plain_id(&id) {
                warnings.push(format!(
                    "themes/{id}: a theme folder name is lowercase letters, digits, - and _"
                ));
                None
            } else if is_builtin(&canonical_id(&id)) {
                warnings.push(format!(
                    "themes/{id}: {id} is a built-in theme; extend it under another name"
                ));
                None
            } else {
                Some(id)
            }
        })
        .collect();
    ids.sort();
    ids
}

fn exists(id: &str, dir: &Path) -> bool {
    is_builtin(id) || (plain_id(id) && dir.join(id).join(THEME_FILE_NAME).is_file())
}

/// The file behind `id`, read. None for Custom, which has no file, and for a
/// theme that is not there, or unreadable or not TOML (with a warning).
fn load(id: &str, dir: &Path, warnings: &mut Vec<String>) -> Option<ThemeFile> {
    let folder = dir.join(id);
    let (contents, folder) = match BUILTIN.iter().find(|(builtin, _)| *builtin == id) {
        Some((_, contents)) => (contents.to_string(), None),
        None if id == CUSTOM || !plain_id(id) => return None,
        None => match fs::read_to_string(folder.join(THEME_FILE_NAME)) {
            Ok(contents) => (contents, Some(folder.as_path())),
            Err(err) => {
                if err.kind() != ErrorKind::NotFound {
                    warnings.push(format!("{id}: {err}"));
                }
                return None;
            }
        },
    };
    let mut found = Vec::new();
    let parsed = layer::parse(&contents, folder, &mut found);
    warnings.extend(found.into_iter().map(|warning| format!("{id}: {warning}")));
    match parsed {
        Ok(file) => Some(file),
        Err(err) => {
            warnings.push(format!("{id}: {err}"));
            None
        }
    }
}

/// The theme the config asks for, or the platform's fallback when it names
/// none or one that is not there.
pub(crate) fn active_id(
    entries: &HashMap<String, String>,
    platform: Platform,
    dir: &Path,
    warnings: &mut Vec<String>,
) -> String {
    let fallback = platform.defaults().theme.to_string();
    let Some(raw) = entries
        .get(THEME_KEY)
        .map(|raw| raw.trim())
        .filter(|raw| !raw.is_empty())
    else {
        return fallback;
    };
    let id = canonical_id(raw);
    if exists(&id, dir) {
        id
    } else {
        warnings.push(format!("theme '{raw}' not found"));
        fallback
    }
}

/// `id` and everything it extends, merged for `platform`, with its name. What
/// they say for `system` goes over all of it, so a theme's own dark colours
/// never cover the light ones of the theme it extends.
pub(crate) fn merged(
    id: &str,
    platform: Platform,
    system: Option<Appearance>,
    dir: &Path,
    warnings: &mut Vec<String>,
) -> (Layer, Option<String>) {
    let mut files: Vec<ThemeFile> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut next = Some(id.to_string());
    while let Some(current) = next.take() {
        if seen.contains(&current) {
            warnings.push(format!("{id}: extends {current} again, stopped there"));
            break;
        }
        if seen.len() == MAX_EXTENDS_DEPTH {
            warnings.push(format!(
                "{id}: extends more than {MAX_EXTENDS_DEPTH} themes deep, stopped there"
            ));
            break;
        }
        let Some(file) = load(&current, dir, warnings) else {
            if !seen.is_empty() && !exists(&current, dir) {
                warnings.push(format!("{id}: extends {current}, which is not there"));
            }
            break;
        };
        next = file.extends.as_deref().map(canonical_id);
        seen.push(current);
        files.push(file);
    }

    let name = files.first().and_then(|file| file.name.clone());
    let mut layer = Layer::default();
    for file in files.iter().rev() {
        layer.cover(&file.layer_for(platform));
    }
    if let Some(system) = system {
        for variant in files.iter().rev().filter_map(|file| file.variant(system)) {
            layer.cover(variant);
        }
    }
    (layer, name)
}

/// One theme as a picker lists it.
#[derive(Clone, Debug, Serialize)]
pub struct ThemeInfo {
    pub id: String,
    pub name: String,
    pub appearance: Appearance,
    /// So a picker can mark one this system cannot draw.
    pub surface: Surface,
    pub builtin: bool,
    /// Where an installed theme lives; None for a built-in.
    pub folder: Option<String>,
    /// What lookbook called this version, None for a theme from elsewhere.
    pub hash: Option<String>,
    /// Named in `hidden_themes`. A picker leaves it out unless it is active.
    pub hidden: bool,
    pub active: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Listing {
    pub themes: Vec<ThemeInfo>,
    pub warnings: Vec<String>,
}

/// Custom, the built-ins, then installed themes by id.
pub fn list(entries: &HashMap<String, String>, platform: Platform, dir: &Path) -> Listing {
    let mut warnings = Vec::new();
    let active = active_id(entries, platform, dir, &mut warnings);
    let hidden: Vec<String> = entries
        .get(HIDDEN_THEMES_KEY)
        .map(|list| {
            list.split(HIDDEN_THEMES_SEPARATOR)
                .map(canonical_id)
                .filter(|id| !id.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let builtin = std::iter::once(CUSTOM)
        .chain(BUILTIN.iter().map(|(id, _)| *id))
        .map(|id| (id.to_string(), true));
    let installed = installed(dir, &mut warnings)
        .into_iter()
        .map(|id| (id, false));
    let themes = builtin
        .chain(installed)
        .map(|(id, builtin)| {
            let (layer, name) = merged(&id, platform, None, dir, &mut warnings);
            ThemeInfo {
                name: name.unwrap_or_else(|| {
                    if id == CUSTOM {
                        CUSTOM_NAME.to_string()
                    } else {
                        id.clone()
                    }
                }),
                appearance: layer.appearance.unwrap_or_default(),
                surface: layer.surface.unwrap_or(SURFACE),
                builtin,
                hash: fs::read_to_string(dir.join(&id).join(HASH_FILE_NAME)).ok(),
                folder: (!builtin).then(|| dir.join(&id).to_string_lossy().into_owned()),
                hidden: hidden.contains(&id),
                active: id == active,
                id,
            }
        })
        .collect();
    Listing { themes, warnings }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("look-themes-{label}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("temp dir");
            Self(path)
        }

        fn theme(&self, id: &str, contents: impl AsRef<[u8]>) {
            fs::create_dir_all(self.0.join(id)).expect("theme dir");
            fs::write(self.0.join(id).join(THEME_FILE_NAME), contents).expect("theme file");
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn entries(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn installed_themes_list_after_the_builtins_and_a_hidden_active_one_stays_marked() {
        let dir = TempDir::new("list");
        dir.theme("mine", "name = \"Mine\"\nappearance = \"light\"\n");
        dir.theme(CUSTOM, "name = \"Not Custom\"\n");
        dir.theme("Loud", "name = \"Loud\"\n");
        dir.theme("broken", [0xff]);

        let listing = list(
            &entries(&[(THEME_KEY, "Mine"), (HIDDEN_THEMES_KEY, "mine, CUSTOM")]),
            Platform::Linux,
            &dir.0,
        );

        let ids: Vec<&str> = listing.themes.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids.first(), Some(&CUSTOM));
        assert_eq!(ids.last(), Some(&"mine"));
        assert_eq!(ids.iter().filter(|id| **id == CUSTOM).count(), 1);
        assert!(
            [
                "built-in",
                "themes/Loud: a theme folder name is lowercase",
                "broken: "
            ]
            .iter()
            .all(|expected| listing.warnings.iter().any(|w| w.contains(expected))),
            "{:?}",
            listing.warnings
        );

        let mine = listing
            .themes
            .iter()
            .find(|t| t.id == "mine")
            .expect("installed");
        assert!(mine.hidden && mine.active && !mine.builtin);
        assert_eq!(mine.appearance, Appearance::Light);
        assert!(
            listing
                .themes
                .iter()
                .any(|t| t.id == CUSTOM && t.name == CUSTOM_NAME && t.hidden)
        );
    }

    #[test]
    fn an_extends_cycle_stops_with_a_warning() {
        let dir = TempDir::new("cycle");
        dir.theme("a", "extends = \"b\"\n[colors]\ntext = \"#ffffff\"\n");
        dir.theme(
            "b",
            "extends = \"a\"\n[colors]\ntext = \"#000000\"\naccent = \"#ff0000\"\n",
        );

        let mut warnings = Vec::new();
        let (layer, _) = merged("a", Platform::Linux, None, &dir.0, &mut warnings);

        assert!(warnings.iter().any(|w| w.contains("again")), "{warnings:?}");
        let text = layer.paints[&crate::layer::Slot::Text].rgb;
        assert_eq!(text, [1.0; 3], "the theme itself wins over what it extends");
        assert!(layer.paints.contains_key(&crate::layer::Slot::Accent));
    }
}
