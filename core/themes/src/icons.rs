//! The icons Look draws itself, which a theme can replace with a symbol of the
//! platform or an image kept in the theme's own folder.

use std::fs;
use std::path::{Component, Path};

use serde::Serialize;

use crate::platform::Choice;

/// Every icon a theme can name under `[icons]`.
pub const ICONS: &[&str] = &[
    // Search bar and result rows.
    "search",
    "command",
    "breadcrumb",
    "ai",
    "clipboard",
    "web",
    "action",
    "phone",
    "video",
    "chat",
    // Commands.
    "shell",
    "calculator",
    "kill",
    "system",
    "pomo",
    "todo",
    "speed",
    // Messages.
    "success",
    "info",
    "warning",
    "error",
    // Home screen.
    "clock",
    "bluetooth",
    "wifi",
    "dark_mode",
    "light_mode",
    "awake",
    "awake_off",
    "battery",
    "battery_charging",
    "uptime",
    "mic",
    "mic_muted",
    "restart",
    "shutdown",
    "screensaver",
    "music",
    "play",
    "pause",
    "previous",
    "next",
];

const IMAGE_EXTENSIONS: [&str; 3] = ["png", "jpg", "jpeg"];
const BYTES_PER_MB: u64 = 1024 * 1024;
const MAX_IMAGE_MB: u64 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Icon {
    /// A name in the platform's own set (SF Symbols on macOS). Only the shell
    /// can tell whether it exists.
    Symbol(String),
    /// Absolute path of an image inside the theme's folder.
    Image(String),
}

impl Icon {
    /// `folder` is the theme's own; None for a built-in, which has no files.
    pub(crate) fn parse(raw: &str, folder: Option<&Path>) -> Result<Icon, String> {
        let is_image = Path::new(raw)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|found| {
                IMAGE_EXTENSIONS
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(found))
            });
        if is_image {
            image_in(folder, raw).map(Icon::Image)
        } else if raw.contains(['/', '\\']) {
            Err(format!(
                "expected a symbol name or an image ({})",
                IMAGE_EXTENSIONS.join(", ")
            ))
        } else {
            Ok(Icon::Symbol(raw.to_string()))
        }
    }
}

/// An installed theme is someone else's file, so it may only point at images it
/// brought along. Links are followed before that is decided.
fn image_in(folder: Option<&Path>, raw: &str) -> Result<String, String> {
    let outside = || "an image must be inside the theme's folder".to_string();
    let missing = |_| format!("image '{raw}' not found");
    let relative = Path::new(raw);
    if !relative
        .components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
    {
        return Err(outside());
    }
    let folder = folder.ok_or_else(outside)?;
    let file = folder.join(relative).canonicalize().map_err(missing)?;
    if !file.starts_with(folder.canonicalize().map_err(missing)?) {
        return Err(outside());
    }
    let about = fs::metadata(&file).map_err(missing)?;
    if !about.is_file() {
        return Err(format!("'{raw}' is not a file"));
    }
    if about.len() > MAX_IMAGE_MB * BYTES_PER_MB {
        return Err(format!("image '{raw}' is over {MAX_IMAGE_MB} MB"));
    }
    file.to_str()
        .map(str::to_string)
        .ok_or_else(|| format!("image '{raw}' has an unreadable path"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IconWeight {
    Thin,
    Light,
    Regular,
    Medium,
    Semibold,
    Bold,
}

impl Choice for IconWeight {
    const ALL: &'static [Self] = &[
        IconWeight::Thin,
        IconWeight::Light,
        IconWeight::Regular,
        IconWeight::Medium,
        IconWeight::Semibold,
        IconWeight::Bold,
    ];

    fn key(self) -> &'static str {
        match self {
            IconWeight::Thin => "thin",
            IconWeight::Light => "light",
            IconWeight::Regular => "regular",
            IconWeight::Medium => "medium",
            IconWeight::Semibold => "semibold",
            IconWeight::Bold => "bold",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_is_read_only_from_the_themes_own_folder() {
        let root = std::env::temp_dir().join(format!("look-theme-icons-{}", std::process::id()));
        let theme = root.join("mine");
        fs::create_dir_all(theme.join("icons")).expect("theme dir");
        fs::write(theme.join("icons/clip.png"), "x").expect("image");
        fs::write(root.join("secret.png"), "x").expect("outside image");
        let too_big = vec![0; (MAX_IMAGE_MB * BYTES_PER_MB + 1) as usize];
        fs::write(theme.join("big.png"), too_big).expect("big image");
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("secret.png"), theme.join("link.png")).expect("link");

        let absolute = root.join("secret.png").display().to_string();
        let parse = |raw: &str| Icon::parse(raw, Some(&theme));
        let good = parse("icons/clip.png");
        let bad: Vec<_> = [
            "../secret.png",
            absolute.as_str(),
            "link.png",
            "big.png",
            "gone.png",
            "icons/clip.svg",
        ]
        .into_iter()
        .map(|raw| (raw.to_string(), parse(raw)))
        .collect();
        let builtin = Icon::parse("icons/clip.png", None);
        let _ = fs::remove_dir_all(&root);

        assert!(matches!(good, Ok(Icon::Image(path)) if path.ends_with("clip.png")));
        for (raw, parsed) in bad {
            assert!(parsed.is_err(), "{raw}: {parsed:?}");
        }
        assert!(builtin.is_err());
        assert_eq!(
            parse("doc.on.clipboard"),
            Ok(Icon::Symbol("doc.on.clipboard".to_string()))
        );
    }
}
