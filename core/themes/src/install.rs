//! Puts a downloaded theme in place. The shell downloads it into a folder of
//! its own first, so it is checked with its images beside it.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use crate::catalog::{
    HASH_FILE_NAME, THEME_FILE_NAME, canonical_id, installed, is_builtin, plain_id,
};
use crate::layer::{self, ThemeFile};

/// Installs of one theme share its staging folders.
static INSTALLING: Mutex<()> = Mutex::new(());

/// What is wrong with the theme in `folder`, for its author. Stricter than
/// installing, which only leaves out what it cannot use.
pub fn check(folder: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    match read(folder, &mut problems) {
        Err(problem) => problems.push(problem),
        Ok((_, file)) => {
            if file.name.is_none() {
                problems.push("a theme needs a name".to_string());
            }
            if let Some(base) = file.extends
                && !is_builtin(&canonical_id(&base))
            {
                problems.push(format!("extends {base}, which is not a built-in theme"));
            }
        }
    }
    problems
}

/// Copies the theme in `from` to `dir/<id>`, replacing the one there. Only its
/// file and the images it names are copied, with the `hash` its catalog gave it.
/// Returns what it left out.
pub fn install(from: &Path, id: &str, hash: &str, dir: &Path) -> Result<Vec<String>, String> {
    if !plain_id(id) {
        return Err(format!("'{id}' cannot be a theme folder name"));
    }
    if is_builtin(&canonical_id(id)) {
        return Err(format!("{id} is a built-in theme"));
    }
    let mut warnings = Vec::new();
    let (contents, file) = read(from, &mut warnings)?;

    let _installing = INSTALLING.lock().unwrap_or_else(PoisonError::into_inner);
    let target = dir.join(id);
    // Nobody was asked about a folder the listing leaves out.
    if target.exists()
        && !installed(dir, &mut Vec::new())
            .iter()
            .any(|theme| theme == id)
    {
        return Err(format!(
            "{} is in the way; move or rename it first",
            target.display()
        ));
    }
    let fresh = dir.join(format!(".{id}.new"));
    write(from, &contents, &file, &fresh)
        .and_then(|()| fs::write(fresh.join(HASH_FILE_NAME), hash))
        .and_then(|()| swap(&fresh, &target, &dir.join(format!(".{id}.old"))))
        .map_err(|err| {
            let _ = fs::remove_dir_all(&fresh);
            format!("{id}: {err}")
        })?;
    Ok(warnings)
}

fn read(folder: &Path, warnings: &mut Vec<String>) -> Result<(String, ThemeFile), String> {
    let contents = fs::read_to_string(folder.join(THEME_FILE_NAME))
        .map_err(|err| format!("{THEME_FILE_NAME}: {err}"))?;
    let file = layer::parse(&contents, Some(folder), warnings)?;
    Ok((contents, file))
}

fn write(from: &Path, contents: &str, file: &ThemeFile, to: &Path) -> io::Result<()> {
    clear(to)?;
    fs::create_dir_all(to)?;
    fs::write(to.join(THEME_FILE_NAME), contents)?;
    let from = from.canonicalize()?;
    for image in file.images() {
        let inside = image.strip_prefix(&from).map_err(io::Error::other)?;
        let copy = to.join(inside);
        if let Some(parent) = copy.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(image, copy)?;
    }
    Ok(())
}

/// Keeps the old theme until the new one is in place.
fn swap(fresh: &Path, target: &Path, old: &Path) -> io::Result<()> {
    clear(old)?;
    let replaces = target.exists();
    if replaces {
        fs::rename(target, old)?;
    }
    if let Err(err) = fs::rename(fresh, target) {
        if replaces {
            fs::rename(old, target)?;
        }
        return Err(err);
    }
    // The new theme is in place, so a leftover is not a failed install.
    let _ = clear(old);
    Ok(())
}

fn clear(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Platform, list};
    use std::collections::HashMap;
    use std::path::PathBuf;

    const HASH: &str = "sha256:1";

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "look-themes-install-{label}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(path.join("from/icons")).expect("temp dir");
            Self(path)
        }

        fn from(&self) -> PathBuf {
            self.0.join("from")
        }

        fn themes(&self) -> PathBuf {
            self.0.join("themes")
        }

        fn download(&self, theme: &str) {
            fs::write(self.from().join(THEME_FILE_NAME), theme).expect("theme file");
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn an_install_brings_named_images_and_replaces_the_old_theme_whole() {
        let dir = TempDir::new("images");
        for image in ["search.png", "finder.png", "unused.png"] {
            fs::write(dir.from().join("icons").join(image), "image").expect("image");
        }
        dir.download(
            "name = \"Mine\"\n[icons]\nsearch = \"icons/search.png\"\n[dark.icons.apps]\n\"com.apple.finder\" = \"icons/finder.png\"\n",
        );
        assert_eq!(
            install(&dir.from(), "mine", HASH, &dir.themes()),
            Ok(Vec::new())
        );
        let icons = dir.themes().join("mine/icons");
        assert!(icons.join("search.png").is_file());
        assert!(icons.join("finder.png").is_file());
        assert!(!icons.join("unused.png").exists());

        dir.download("name = \"Mine 2\"\n");
        assert_eq!(
            install(&dir.from(), "mine", HASH, &dir.themes()),
            Ok(Vec::new())
        );
        assert!(!icons.exists());
        let left: Vec<_> = fs::read_dir(dir.themes())
            .expect("themes")
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(left, ["mine"]);

        let listing = list(&HashMap::new(), Platform::MacOs, &dir.themes());
        let mine = listing.themes.iter().find(|theme| theme.id == "mine");
        assert_eq!(mine.and_then(|theme| theme.hash.as_deref()), Some(HASH));
    }

    #[test]
    fn a_refused_install_leaves_the_old_theme_alone() {
        let dir = TempDir::new("refused");
        dir.download("name = \"Mine\"\n");
        install(&dir.from(), "mine", HASH, &dir.themes()).expect("first install");

        dir.download("name = ");
        assert!(install(&dir.from(), "mine", HASH, &dir.themes()).is_err());
        let kept = fs::read_to_string(dir.themes().join("mine").join(THEME_FILE_NAME));
        assert_eq!(kept.expect("theme"), "name = \"Mine\"\n");

        dir.download("name = \"Mine\"\n");
        for id in ["../mine", "", "Mine", "dracula", "tokyonight", "custom"] {
            assert!(
                install(&dir.from(), id, HASH, &dir.themes()).is_err(),
                "{id}"
            );
        }
    }

    #[test]
    fn an_install_keeps_a_folder_that_is_not_a_theme() {
        let dir = TempDir::new("unlisted");
        dir.download("name = \"Mine\"\n");
        let notes = dir.themes().join("mine/notes.txt");
        fs::create_dir_all(dir.themes().join("mine")).expect("folder");
        fs::write(&notes, "keep").expect("notes");
        assert!(install(&dir.from(), "mine", HASH, &dir.themes()).is_err());
        assert!(notes.is_file());
    }

    #[test]
    fn a_check_fails_on_what_an_install_only_leaves_out() {
        let dir = TempDir::new("check");
        dir.download("extends = \"someone-elses\"\n[colors]\ntnit = \"#000000\"\n");
        assert_eq!(check(&dir.from()).len(), 3);
        assert_eq!(
            install(&dir.from(), "mine", HASH, &dir.themes()).map(|warnings| warnings.len()),
            Ok(1)
        );

        dir.download("name = \"Mine\"\nextends = \"dracula\"\n");
        assert_eq!(check(&dir.from()), Vec::<String>::new());
    }
}
