use crate::hotkey::{LAUNCHER_HOTKEY_CONFIG_KEY, LauncherHotkey};
use crate::normalize::normalize_for_search;
use crate::platform;
#[cfg(test)]
use crate::platform::paths::compile_ignore_matcher;
use crate::platform::paths::expand_with_home;
use globset::GlobBuilder;
use look_tools::Tools;
use std::collections::{HashMap, HashSet};
use std::env;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub const APP_SCAN_DEPTH: usize = 3;
pub const APP_EXCLUDE_PATHS: [&str; 0] = [];
pub const APP_EXCLUDE_NAMES: [&str; 0] = [];

pub const FILE_SCAN_DEPTH: usize = 4;
pub const FILE_SCAN_DEPTH_MIN: usize = 1;
pub const FILE_SCAN_DEPTH_MAX: usize = 12;
pub const FILE_SCAN_LIMIT: usize = 8000;
pub const FILE_SCAN_LIMIT_MIN: usize = 500;
pub const FILE_SCAN_LIMIT_MAX: usize = 50_000;
pub const FILE_EXCLUDE_PATHS: [&str; 0] = [];
pub const LAZY_INDEXING_ENABLED: bool = true;

pub const SCORE_TITLE_CONTAINS: i64 = 1200;
pub const SCORE_SUBTITLE_CONTAINS: i64 = 900;
pub const SCORE_TOKEN_ALL_MATCH: i64 = 850;
pub const SCORE_REGEX_TITLE_AND_PATH: i64 = 1500;
pub const SCORE_REGEX_TITLE_ONLY: i64 = 1300;
pub const SCORE_REGEX_PATH_ONLY: i64 = 1100;
pub const SCORE_REGEX_SUBTITLE_ONLY: i64 = 1000;

pub const BIAS_APP: i64 = 220;
pub const BIAS_FOLDER: i64 = 0;
pub const BIAS_FILE: i64 = -20;
/// A user declared this row by hand and named it, so a match on that name is
/// deliberate in a way a file path match is not. Sits with apps, not below them.
pub const BIAS_ACTION: i64 = 200;
/// Score for the row the typed line explicitly named, as in `newnote <title>`.
/// Above every ranked row, because nothing it competes with was named at all.
pub const PIN_ARG_ROW: i64 = i64::MAX / 2;
/// On an empty query the launchpad already covers routines, so bundles sit
/// between apps and folders rather than leading the browse list.
pub const BROWSE_BOOST_ACTION: i64 = 300;

pub const BIAS_SETTINGS_MATCH: i64 = 420;
pub const BIAS_APP_ON_SETTINGS_QUERY: i64 = 120;
pub const BIAS_NON_APP_ON_SETTINGS_QUERY: i64 = -260;

pub const QUERY_SETTINGS_HINTS: [&str; 7] = [
    "setting",
    "display",
    "network",
    "bluetooth",
    "privacy",
    "sound",
    // macOS 26 folded the Screen Saver pane into Wallpaper, so "screen saver"
    // no longer matches any pane title and only the aliases can carry it.
    "screensaver",
];

pub const SKIP_DIR_NAMES: [&str; 18] = [
    "node_modules",
    "target",
    "build",
    "dist",
    "library",
    "applications",
    "old firefox data",
    "deriveddata",
    "pods",
    "vendor",
    "out",
    "coverage",
    "tmp",
    "cache",
    "venv",
    // Win7-era junctions inside %USERPROFILE%\Documents that redirect to
    // %USERPROFILE%\<name>. The ACL on these denies enumeration, so the
    // walker hits "Access denied" on every entry - and even when it didn't,
    // listing them would duplicate the real Pictures/Videos/Music roots.
    "my pictures",
    "my videos",
    "my music",
];

#[derive(Clone, Debug)]
pub struct RuntimeConfig {
    pub app_scan_roots: Vec<String>,
    pub app_scan_depth: usize,
    pub app_exclude_paths: Vec<String>,
    pub app_exclude_names: Vec<String>,
    pub file_scan_roots: Vec<String>,
    pub file_scan_extra_roots: Vec<String>,
    pub file_scan_depth: usize,
    pub file_scan_limit: usize,
    pub file_exclude_paths: Vec<String>,
    pub skip_dir_names: Vec<String>,
    pub ignored_file_patterns: Vec<String>,
    pub lazy_indexing_enabled: bool,
    pub localized_app_names: bool,
    pub pinyin_search_enabled: bool,
    pub launcher_hotkey: LauncherHotkey,
    pub search_aliases: HashMap<String, Vec<String>>,
    pub tools: Tools,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            app_scan_roots: default_app_scan_roots(),
            app_scan_depth: APP_SCAN_DEPTH,
            app_exclude_paths: APP_EXCLUDE_PATHS
                .iter()
                .map(|value| value.to_string())
                .collect(),
            app_exclude_names: APP_EXCLUDE_NAMES
                .iter()
                .map(|value| value.to_string())
                .collect(),
            file_scan_roots: default_file_scan_roots(),
            file_scan_extra_roots: Vec::new(),
            file_scan_depth: FILE_SCAN_DEPTH,
            file_scan_limit: FILE_SCAN_LIMIT,
            file_exclude_paths: FILE_EXCLUDE_PATHS
                .iter()
                .map(|value| value.to_string())
                .collect(),
            skip_dir_names: SKIP_DIR_NAMES
                .iter()
                .map(|value| value.to_string())
                .collect(),
            ignored_file_patterns: Vec::new(),
            lazy_indexing_enabled: LAZY_INDEXING_ENABLED,
            localized_app_names: false,
            pinyin_search_enabled: true,
            launcher_hotkey: LauncherHotkey::default(),
            search_aliases: default_search_aliases(),
            tools: Tools::default(),
        }
    }
}

/// Process-wide cache of the parsed `~/.look/config`. Filled lazily by
/// `RuntimeConfig::load_cached()`, cleared by `RuntimeConfig::invalidate_cache()`.
/// Reading the config from disk is cheap (< 1 KB file) but happens on every
/// `bootstrap_sqlite_scoped` / `from_sqlite` - including watcher-triggered
/// refreshes - so caching removes a stat + read per refresh.
static CACHED_CONFIG: OnceLock<Mutex<Option<RuntimeConfig>>> = OnceLock::new();

fn cached_config_slot() -> &'static Mutex<Option<RuntimeConfig>> {
    CACHED_CONFIG.get_or_init(|| Mutex::new(None))
}

/// Why a directory cannot join `file_scan_extra_roots`. The wording is the
/// macOS settings panel's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtraRootProblem {
    NotDirectory,
    RiskySystemRoot,
    /// Inside a regular scan root, or holding one.
    CoveredByScanRoots,
    /// Inside another extra root, or holding it.
    OverlapsExtraRoot(String),
}

impl ExtraRootProblem {
    pub fn message(&self) -> String {
        match self {
            Self::NotDirectory => "Please select a directory".to_string(),
            Self::RiskySystemRoot => "Refusing a risky system root".to_string(),
            Self::CoveredByScanRoots => "Directory is already covered by scan roots".to_string(),
            Self::OverlapsExtraRoot(root) => format!("Overlaps with existing root: {root}"),
        }
    }
}

impl RuntimeConfig {
    /// Whether `path` may join the extra scan roots next to `extra_roots`
    /// (the caller's, which may not be saved yet). Nested roots would walk
    /// the same files twice and spend the scan limit on them.
    pub fn check_extra_root(
        &self,
        path: &str,
        extra_roots: &[String],
    ) -> Result<(), ExtraRootProblem> {
        if !Path::new(path).is_dir() {
            return Err(ExtraRootProblem::NotDirectory);
        }
        if platform::risky_scan_roots()
            .iter()
            .any(|risky| platform::paths::same_path(path, risky))
        {
            return Err(ExtraRootProblem::RiskySystemRoot);
        }
        let overlaps = |root: &str| {
            platform::paths::path_is_same_or_child(path, root)
                || platform::paths::path_is_same_or_child(root, path)
        };
        if self.file_scan_roots.iter().any(|root| overlaps(root)) {
            return Err(ExtraRootProblem::CoveredByScanRoots);
        }
        let home = user_home_dir();
        match extra_roots
            .iter()
            .find(|root| overlaps(&expand_path(root, home.as_deref())))
        {
            Some(root) => Err(ExtraRootProblem::OverlapsExtraRoot(root.clone())),
            None => Ok(()),
        }
    }

    /// Reads `~/.look/config` from disk and parses it. Always touches the file.
    /// Most callers should use [`load_cached`](Self::load_cached) instead.
    pub fn load() -> Self {
        let mut config = Self::default();
        if let Some(path) = config_path() {
            ensure_default_config_file(&path);
            config.apply_from_file(&path);
            config.ensure_default_file_scan_roots_present();
        }
        // The launchpad layout is its own file and no part of RuntimeConfig,
        // but this is the first-run hook. Seeding it here means a fresh install
        // has a commented super-actions.toml sitting beside the config before the
        // launcher is ever opened, which is what makes the layout editable
        // without a docs page to find first.
        crate::launchpad::ensure_default_file();
        config
    }

    /// Union the current platform defaults into the user's saved
    /// `file_scan_roots`, preserving any custom entries they added.
    /// Idempotent: re-running with no missing defaults is a no-op.
    ///
    /// Trade-off: removing a default by deleting it from the config file
    /// won't stick - the next load adds it back. That's intentional; the
    /// schema treats defaults as a guaranteed minimum, with
    /// `file_exclude_paths` as the supported opt-out for specific dirs.
    fn ensure_default_file_scan_roots_present(&mut self) {
        for default_root in default_file_scan_roots() {
            if !self.file_scan_roots.contains(&default_root) {
                self.file_scan_roots.push(default_root);
            }
        }
    }

    /// Returns the cached `RuntimeConfig`, reading from disk on first call only.
    /// Subsequent calls clone the cached value (cheap - the struct is plain
    /// data). Callers that mutate `~/.look/config` at runtime must call
    /// [`invalidate_cache`](Self::invalidate_cache) afterwards.
    pub fn load_cached() -> Self {
        let slot = cached_config_slot();
        {
            let guard = slot.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(cfg) = guard.as_ref() {
                return cfg.clone();
            }
        }
        // Drop the lock before the disk read so concurrent callers don't queue.
        // First-arrival wins; the others will see the populated cache and clone.
        let fresh = Self::load();
        let mut guard = slot.lock().unwrap_or_else(|p| p.into_inner());
        if guard.is_none() {
            *guard = Some(fresh.clone());
        }
        fresh
    }

    /// The declared tools alone, without cloning everything else.
    ///
    /// `load_cached` clones ~120 strings and rebuilds the alias map; resolving
    /// one row action needs three `Option<String>` and nothing else, and both
    /// shells do it once per action per menu.
    pub fn tools_cached() -> Tools {
        let slot = cached_config_slot();
        {
            let guard = slot.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(cfg) = guard.as_ref() {
                return cfg.tools.clone();
            }
        }
        Self::load_cached().tools
    }

    /// Drops the cached config. Call after `~/.look/config` is edited so the
    /// next `load_cached()` re-reads from disk.
    pub fn invalidate_cache() {
        let mut guard = cached_config_slot()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        *guard = None;
    }

    fn apply_from_file(&mut self, path: &Path) {
        let Ok(contents) = std::fs::read_to_string(path) else {
            return;
        };

        let home = user_home_dir();
        for raw_line in contents.lines() {
            let line = strip_comments(raw_line).trim();
            if line.is_empty() {
                continue;
            }

            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();

            match key {
                LAUNCHER_HOTKEY_CONFIG_KEY => {
                    self.launcher_hotkey = LauncherHotkey::from_config_value(Some(value));
                }
                "app_scan_roots" => {
                    let parsed = parse_csv(value)
                        .into_iter()
                        .map(|entry| expand_path(&entry, home.as_deref()))
                        .collect::<Vec<_>>();
                    if !parsed.is_empty() {
                        self.app_scan_roots = parsed;
                    }
                }
                "app_scan_depth" => {
                    if let Some(parsed) = parse_positive_usize(value) {
                        self.app_scan_depth = parsed;
                    }
                }
                "app_exclude_paths" => {
                    self.app_exclude_paths = parse_csv(value)
                        .into_iter()
                        .map(|entry| expand_path(&entry, home.as_deref()))
                        .collect::<Vec<_>>();
                }
                "app_exclude_names" => {
                    self.app_exclude_names = parse_csv(value)
                        .into_iter()
                        .map(|entry| normalize_app_name(&entry))
                        .collect::<Vec<_>>();
                }
                "file_scan_roots" => {
                    let parsed = parse_csv(value)
                        .into_iter()
                        .map(|entry| expand_path(&entry, home.as_deref()))
                        .collect::<Vec<_>>();
                    if !parsed.is_empty() {
                        self.file_scan_roots = parsed;
                    }
                }
                "file_scan_extra_roots" => {
                    self.file_scan_extra_roots = parse_csv(value)
                        .into_iter()
                        .map(|entry| expand_path(&entry, home.as_deref()))
                        .collect::<Vec<_>>();
                }
                "file_scan_depth" => {
                    if let Some(parsed) = parse_positive_usize(value) {
                        self.file_scan_depth =
                            parsed.clamp(FILE_SCAN_DEPTH_MIN, FILE_SCAN_DEPTH_MAX);
                    }
                }
                "file_scan_limit" => {
                    if let Some(parsed) = parse_positive_usize(value) {
                        self.file_scan_limit =
                            parsed.clamp(FILE_SCAN_LIMIT_MIN, FILE_SCAN_LIMIT_MAX);
                    }
                }
                "file_exclude_paths" => {
                    self.file_exclude_paths = parse_csv(value)
                        .into_iter()
                        .map(|entry| expand_path(&entry, home.as_deref()))
                        .collect::<Vec<_>>();
                }
                "skip_dir_names" => {
                    let parsed = parse_csv(value)
                        .into_iter()
                        .map(|entry| entry.to_lowercase())
                        .collect::<Vec<_>>();
                    if !parsed.is_empty() {
                        for entry in parsed {
                            if !self
                                .skip_dir_names
                                .iter()
                                .any(|existing| existing == &entry)
                            {
                                self.skip_dir_names.push(entry);
                            }
                        }
                    }
                }
                "lazy_indexing_enabled" => {
                    if let Some(parsed) = parse_bool(value) {
                        self.lazy_indexing_enabled = parsed;
                    }
                }
                _ if key.strip_prefix("ignored_patterns_").is_some() => {
                    let parsed = parse_pattern_values(value);
                    for pattern in parsed {
                        let expanded = expand_path(&pattern, home.as_deref());
                        let mut builder = GlobBuilder::new(&expanded);
                        builder.literal_separator(true);
                        if builder.build().is_err() {
                            continue;
                        }
                        if !self
                            .ignored_file_patterns
                            .iter()
                            .any(|existing| existing == &expanded)
                        {
                            self.ignored_file_patterns.push(expanded);
                        }
                    }
                }
                "localized_app_names" => {
                    if let Some(parsed) = parse_bool(value) {
                        self.localized_app_names = parsed;
                    }
                }
                "pinyin_search_enabled" => {
                    if let Some(parsed) = parse_bool(value) {
                        self.pinyin_search_enabled = parsed;
                    }
                }
                _ if key.strip_prefix("alias_").is_some() => {
                    if let Some(alias_key) = key.strip_prefix("alias_") {
                        apply_alias_override(alias_key, value, &mut self.search_aliases);
                    }
                }
                _ if look_tools::key::ALL.contains(&key) => self.tools.set(key, value),
                _ => {}
            }
        }
    }
}

/// Where the config lives, migrating a legacy `~/.look.config` into `~/.look/`
/// the first time. One resolver for every caller: see `crate::config_path`.
fn config_path() -> Option<PathBuf> {
    crate::config_path::current().map(|resolved| resolved.path)
}

fn ensure_default_config_file(path: &Path) {
    if path.exists() {
        append_missing_default_config_entries(path);
        return;
    }

    let _ = std::fs::write(path, default_config_contents());
}

const UPDATE_MARKER: &str = "# Added by look update";
const UPDATE_TEMP_SUFFIX: &str = "tmp";

fn append_missing_default_config_entries(path: &Path) {
    let Ok(contents) = std::fs::read_to_string(path) else {
        return;
    };
    if contents.trim().is_empty() {
        let _ = replace_file(path, &default_config_contents());
        return;
    }

    let mut updated = without_repeated_markers(&contents);
    let missing = missing_default_entries(&updated, &default_config_contents());
    if !missing.is_empty() {
        if !updated.ends_with('\n') {
            updated.push('\n');
        }
        updated.push('\n');
        if !updated.lines().any(|line| line.trim() == UPDATE_MARKER) {
            updated.push_str(UPDATE_MARKER);
            updated.push('\n');
        }
        updated.push_str(&missing);
    }

    if updated != contents {
        let _ = replace_file(path, &updated);
    }
}

/// Temp file then rename, so a failed write keeps the old config. Like an
/// in-place write, it follows symlinks, keeps permissions, and skips a file the
/// user cannot write.
fn replace_file(path: &Path, contents: &str) -> std::io::Result<()> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let target = std::fs::canonicalize(path)?;
    std::fs::OpenOptions::new().write(true).open(&target)?;
    let mut temp_name = target.file_name().unwrap_or_default().to_os_string();
    temp_name.push(format!(
        ".{}.{}.{UPDATE_TEMP_SUFFIX}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let temp = target.with_file_name(temp_name);

    let written = std::fs::write(&temp, contents)
        .and_then(|()| std::fs::metadata(&target))
        .and_then(|metadata| std::fs::set_permissions(&temp, metadata.permissions()))
        .and_then(|()| std::fs::rename(&temp, &target));
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

/// Older versions wrote a marker per update.
fn without_repeated_markers(contents: &str) -> String {
    let mut seen = false;
    contents
        .split_inclusive('\n')
        .filter(|line| {
            let is_marker = line.trim() == UPDATE_MARKER;
            let repeated = is_marker && seen;
            seen |= is_marker;
            !repeated
        })
        .collect()
}

/// The default entries `contents` lacks, under template comments it lacks. The
/// comment opening a blank-line group goes to the group's first missing key.
fn missing_default_entries(contents: &str, defaults: &str) -> String {
    let existing_keys = parse_config_keys(contents);
    let existing_lines: HashSet<&str> = contents.lines().map(str::trim).collect();
    let mut missing = String::new();
    let mut comments = Vec::new();
    let mut group_comments = Vec::new();
    let mut in_group = false;

    for default_line in defaults.lines() {
        let line = default_line.trim();
        if line.starts_with('#') {
            comments.push(line);
            continue;
        }

        let entry = strip_comments(line).trim();
        let Some(key) = assigned_key(entry) else {
            comments.clear();
            group_comments.clear();
            in_group = false;
            continue;
        };
        if !in_group {
            in_group = true;
            group_comments = std::mem::take(&mut comments);
        }
        let key_comments = std::mem::take(&mut comments);
        if existing_keys.contains(key) {
            continue;
        }

        let mut new_comments = std::mem::take(&mut group_comments)
            .into_iter()
            .chain(key_comments)
            .filter(|comment| !existing_lines.contains(comment))
            .peekable();
        if new_comments.peek().is_some() && !missing.is_empty() {
            missing.push('\n');
        }
        for line in new_comments.chain([entry]) {
            missing.push_str(line);
            missing.push('\n');
        }
    }

    missing
}

/// The cosmetic `ui_*` block. Never read back into `RuntimeConfig`: it seeds
/// whichever frontend paints the window, and only macOS wants that here, since
/// linows owns its defaults in `apps/linows/gpui/src/theme.rs`. Gated
/// rather than left out of the linows template because
/// `append_missing_default_config_entries` adds back any key the file lacks.
fn theme_config_section() -> String {
    if !cfg!(target_os = "macos") {
        return String::new();
    }

    String::from(
        "# UI theme\n\
         ui_tint_red=0.08\n\
         ui_tint_green=0.10\n\
         ui_tint_blue=0.12\n\
         ui_tint_opacity=0.55\n\
         ui_blur_material=hudWindow\n\
         ui_blur_opacity=0.95\n\
         ui_font_name=SF Pro Text\n\
         ui_font_size=14\n\
         ui_font_red=0.96\n\
         ui_font_green=0.96\n\
         ui_font_blue=0.98\n\
         ui_font_opacity=0.96\n\
         ui_border_thickness=1.0\n\
         ui_border_red=1.0\n\
         ui_border_green=1.0\n\
         ui_border_blue=1.0\n\
         ui_border_opacity=0.12\n\
         \n",
    )
}

/// The first-launch template, and the source of every backfilled key.
pub fn default_config_contents() -> String {
    let app_roots = default_app_scan_roots().join(",");
    let file_roots = platform::file_scan_root_suffixes().join(",");
    let theme_section = theme_config_section();
    let launcher_hotkey_section = launcher_hotkey_config_section();
    format!(
        "# look configuration\n\
# Generated on first launch. Edit values, then reload with Cmd+Shift+;\n\
# (Ctrl+Shift+; on Linux and Windows).\n\
\n\
# Backend indexing (file_scan_depth: 1-12, file_scan_limit: 500-50000)\n\
app_scan_roots={app_roots}\n\
app_scan_depth=3\n\
app_exclude_paths=\n\
app_exclude_names=\n\
file_scan_roots={file_roots}\n\
file_scan_extra_roots=\n\
file_scan_depth=4\n\
file_scan_limit=8000\n\
file_exclude_paths=\n\
ignored_patterns_sample=\n\
# File ignore patterns. Gitignore-style path globs: *, **, ?, [abc].\n\
# Format: ignored_patterns_<group>=Pattern1|Pattern2|Pattern3\n\
# macOS/Linux usually use ~/... or /... ; on Windows, C:\\... is the safest documented form and ~ expands to your home dir.\n\
# ignored_patterns_browser=~/AppData/Local/BraveSoftware/**/*.log|~/AppData/Local/Google/Chrome/**/*.tmp\n\
# ignored_patterns_sqlite=~/Documents/git/project/**/*.db-wal|~/Documents/git/project/**/*.db-shm\n\
# ignored_patterns_temp=~/Downloads/*.tmp|~/Downloads/**/*.part\n\
\n\
lazy_indexing_enabled=true\n\
# Super actions: empty-state launchpad of quick toggles / actions. Hidden by\n\
# default; set true to show it (Settings > Appearance).\n\
super_actions_enabled=false\n\
# Localized app and System Settings names. macOS 15.4+ only. Slows the first\n\
# index pass (~3ms -> ~35ms on a 134-app machine) and caches bundle metadata\n\
# for the process lifetime.\n\
localized_app_names=false\n\
# Match Chinese (Han) titles by pinyin (full pinyin and initials). Set false\n\
# to disable pinyin indexing and matching while keeping Han search.\n\
pinyin_search_enabled=true\n\
skip_dir_names=node_modules,target,build,dist,library,applications,old firefox data,deriveddata,pods,vendor,out,coverage,tmp,cache,venv\n\
\n\
# Clipboard history size (10-100). Out-of-range values fall back to 10.\n\
clipboard_history_limit=10\n\
\n\
# Unfinished tasks a day in /todo accepts (1-20). Completing one frees a slot.\n\
# Out-of-range values fall back to 3.\n\
todo_task_limit=3\n\
\n\
# How long the main query survives while Look is hidden, in seconds. 0 clears\n\
# it on every hide; a negative value keeps it indefinitely.\n\
query_retention_seconds=5\n\
\n\
# Target languages for the t\" translation panel, comma-separated BCP-47 codes,\n\
# shown in this order, at most 3. Unknown or duplicate codes are dropped and\n\
# extras past the third; an empty list falls back to vi,en,ja.\n\
translate_languages=vi,en,ja\n\
\n\
# The hint line along the bottom and the author link. false hides both.\n\
hints_enabled=true\n\
\n\
# Search bar placeholder. Empty shows none.\n\
search_placeholder=Type whatever you want\n\
\n\
# Search engine for Cmd+Enter / Ctrl+Enter and web suggestion rows: google,\n\
# duckduckgo, bing, or an http(s) URL with %s. Anything else is\n\
# marked red in Settings and searches use google.\n\
web_search_engine=google\n\
\n\
{launcher_hotkey_section}\
# Preferred tools, by name (nvim, zed, ghostty, nautilus), not a command.\n\
# Empty changes nothing. Editing uses text_editor on a file and code_editor on\n\
# a folder; one of the two covers both. Used by the row's action menu and by\n\
# Cmd+E / Cmd+T (Ctrl elsewhere).\n\
text_editor=\n\
code_editor=\n\
terminal=\n\
file_manager=\n\
\n\
{theme_section}\
# Search aliases (apps + System Settings). Format: alias_<keyword>=Term1|Term2|Term3\n\
# The defaults below cover both macOS and Windows app catalogs; entries that don't\n\
# exist on the current host simply won't match, so cross-platform lists are harmless.\n\
alias_note=Notion|Obsidian|Notes|Apple Notes|Bear|Logseq|OneNote|Microsoft OneNote|Sticky Notes|Joplin\n\
alias_code=Visual Studio Code|VSCode|Cursor|Windsurf|IntelliJ IDEA|PyCharm|WebStorm|Neovim|Xcode|Zed|Visual Studio|Notepad++|Sublime Text\n\
alias_term=Terminal|iTerm|iTerm2|Ghostty|WezTerm|Alacritty|Kitty|Warp|Windows Terminal|PowerShell|Command Prompt|wsl\n\
alias_chat=Slack|Discord|Telegram|Messages|Microsoft Teams|Teams|WhatsApp|Signal|Zoom\n\
alias_music=Spotify|Apple Music|Music|YouTube Music|VLC|Windows Media Player|foobar2000\n\
alias_brow=Safari|Arc|Google Chrome|Chrome|Firefox|Brave|Microsoft Edge|Edge|Brave Browser|Vivaldi|Opera\n"
    )
}

/// Commented out on Linux, where only `none` applies, so the missing-key
/// migration leaves existing files alone.
fn launcher_hotkey_config_section() -> String {
    if cfg!(target_os = "linux") {
        return format!(
            "# Look binds Alt+Space itself. Uncomment to stop that (restart Look),\n\
# then bind `lookapp --toggle` to any key in your desktop settings.\n\
# {LAUNCHER_HOTKEY_CONFIG_KEY}={}\n\
\n",
            crate::hotkey::DISABLED_SPEC
        );
    }
    let modifier_names = if cfg!(target_os = "macos") {
        "cmd, ctrl, option, shift"
    } else {
        "win, ctrl, alt, shift"
    };
    format!(
        "# Global shortcut that shows and hides Look: modifiers ({modifier_names}) plus one key\n\
# (a letter, digit, space, enter, tab, esc, f1-f20, or a symbol like `), or none\n\
# to bind `lookapp --toggle` elsewhere. Examples: ctrl+space, alt+shift+space, f13.\n\
{LAUNCHER_HOTKEY_CONFIG_KEY}={}\n\
\n\
# In-app shortcuts, same grammar. Only the ones you rebind are written here;\n\
# everything else keeps its default. Rebind them in Settings > Shortcuts, or by\n\
# hand: shortcut_<group>_<action>, as listed in that tab. Separate several\n\
# chords for one action with |. Examples:\n\
# shortcut_main_copy=cmd+c\n\
# shortcut_main_reveal=cmd+shift+f\n\
\n",
        crate::hotkey::DEFAULT_LAUNCHER_HOTKEY
    )
}

fn default_search_aliases() -> HashMap<String, Vec<String>> {
    let mut aliases = HashMap::new();
    aliases.insert(
        "note".to_string(),
        vec![
            "notion",
            "obsidian",
            "notes",
            "apple notes",
            "bear",
            "logseq",
            "onenote",
            "microsoft onenote",
            "sticky notes",
            "joplin",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
    );
    aliases.insert(
        "code".to_string(),
        vec![
            "visual studio code",
            "vscode",
            "cursor",
            "windsurf",
            "intellij idea",
            "pycharm",
            "webstorm",
            "neovim",
            "xcode",
            "zed",
            "visual studio",
            "notepad++",
            "sublime text",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
    );
    aliases.insert(
        "term".to_string(),
        vec![
            "terminal",
            "iterm",
            "iterm2",
            "ghostty",
            "wezterm",
            "alacritty",
            "kitty",
            "warp",
            "windows terminal",
            "powershell",
            "command prompt",
            "wsl",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
    );
    aliases.insert(
        "chat".to_string(),
        vec![
            "slack",
            "discord",
            "telegram",
            "messages",
            "microsoft teams",
            "teams",
            "whatsapp",
            "signal",
            "zoom",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
    );
    aliases.insert(
        "music".to_string(),
        vec![
            "spotify",
            "apple music",
            "music",
            "youtube music",
            "vlc",
            "windows media player",
            "foobar2000",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
    );
    aliases.insert(
        "brow".to_string(),
        vec![
            "safari",
            "arc",
            "google chrome",
            "chrome",
            "firefox",
            "brave",
            "microsoft edge",
            "edge",
            "brave browser",
            "vivaldi",
            "opera",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
    );
    aliases
}

fn default_app_scan_roots() -> Vec<String> {
    platform::app_scan_roots()
        .iter()
        .map(|value| value.to_string())
        .collect()
}

fn default_file_scan_roots() -> Vec<String> {
    let home = user_home_dir().unwrap_or_else(|| ".".to_string());
    platform::file_scan_root_suffixes()
        .iter()
        .map(|suffix| {
            PathBuf::from(&home)
                .join(suffix)
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

#[cfg(target_os = "windows")]
pub(crate) fn user_home_dir() -> Option<String> {
    env::var("USERPROFILE")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            env::var("HOME")
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn user_home_dir() -> Option<String> {
    env::var("HOME")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            env::var("USERPROFILE")
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
}

/// Drops a trailing comment. `#` only starts one at the beginning of the line or after
/// whitespace, so it survives inside a value: cutting at the first `#` anywhere would
/// truncate a path like `/Users/me/pic#1.png` down to `/Users/me/pic`, silently
/// corrupting the setting. Must stay in step with the macOS reader
/// (`ConfigFileLines.stripComment`), since both parse the same file.
fn strip_comments(value: &str) -> &str {
    let mut previous_is_whitespace = true;
    for (index, character) in value.char_indices() {
        if character == '#' && previous_is_whitespace {
            return &value[..index];
        }
        previous_is_whitespace = character.is_whitespace();
    }
    value
}

/// Every key the user's config already accounts for, so the update pass knows what
/// not to append.
///
/// A key the user commented out counts as accounted for. Stripping the comment first
/// would read `# lazy_indexing_enabled=false` as a blank line, and the update would
/// helpfully append the key right back: commenting a key out would not stick. Absence
/// and a commented-out key both mean "use the default", so resurrecting it changes no
/// behaviour today, but it does rewrite a config the user deliberately arranged.
fn parse_config_keys(contents: &str) -> HashSet<String> {
    let mut keys = HashSet::new();
    for raw_line in contents.lines() {
        let key = assigned_key(strip_comments(raw_line))
            .or_else(|| commented_out_key(raw_line).filter(|key| !EXAMPLE_ONLY_KEYS.contains(key)));
        if let Some(key) = key {
            keys.insert(key.to_string());
        }
    }
    keys
}

/// Older templates commented these out themselves, so that is no user choice.
const EXAMPLE_ONLY_KEYS: &[&str] = &[
    look_tools::key::TEXT_EDITOR,
    look_tools::key::CODE_EDITOR,
    look_tools::key::TERMINAL,
    look_tools::key::FILE_MANAGER,
];

/// The key in an `key=value` assignment, if the line is one.
fn assigned_key(line: &str) -> Option<&str> {
    let (key, _) = line.trim().split_once('=')?;
    let key = key.trim();
    (!key.is_empty()).then_some(key)
}

/// The key in a commented-out assignment such as `# lazy_indexing_enabled=false`.
///
/// Prose comments can contain `=` too. The generated config ships
/// `# Search aliases ... Format: alias_<keyword>=Term1|Term2|Term3`, whose left side is
/// a sentence, not a key. So the candidate only counts when it looks like a key.
fn commented_out_key(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    if !trimmed.starts_with('#') {
        return None;
    }

    let key = assigned_key(trimmed.trim_start_matches('#'))?;
    is_config_key_shaped(key).then_some(key)
}

fn is_config_key_shaped(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
}

pub(crate) fn parse_csv(value: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut current = String::new();
    let mut chars = value.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.peek().copied() {
                // `\,` -> literal comma, `\\` -> literal backslash. Escaping the
                // backslash lets a value ending in `\` (e.g. a Windows drive
                // root like `D:\`) survive next to the delimiter comma instead
                // of being misread as an escaped comma.
                Some(',') | Some('\\') => {
                    if let Some(escaped) = chars.next() {
                        current.push(escaped);
                    }
                    continue;
                }
                _ => {
                    current.push(ch);
                    continue;
                }
            }
        }

        if ch == ',' {
            let trimmed = current.trim();
            if !trimmed.is_empty() {
                values.push(trimmed.to_string());
            }
            current.clear();
            continue;
        }

        current.push(ch);
    }

    let trimmed = current.trim();
    if !trimmed.is_empty() {
        values.push(trimmed.to_string());
    }

    values
}

fn parse_positive_usize(value: &str) -> Option<usize> {
    value
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|parsed| *parsed > 0)
}

pub fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn parse_alias_values(value: &str) -> Vec<String> {
    let mut values = Vec::new();
    for raw in value.split('|') {
        let normalized = normalize_for_search(raw.trim());
        if !normalized.is_empty() && !values.iter().any(|entry| entry == &normalized) {
            values.push(normalized);
        }
    }
    values
}

fn parse_pattern_values(value: &str) -> Vec<String> {
    let mut values = Vec::new();
    for raw in value.split('|') {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && !values.iter().any(|entry| entry == trimmed) {
            values.push(trimmed.to_string());
        }
    }
    values
}

fn apply_alias_override(alias_key: &str, value: &str, aliases: &mut HashMap<String, Vec<String>>) {
    let normalized_key = normalize_for_search(alias_key.trim());
    if normalized_key.is_empty() {
        return;
    }

    let parsed = parse_alias_values(value);
    if parsed.is_empty() {
        aliases.remove(&normalized_key);
        return;
    }

    aliases.insert(normalized_key, parsed);
}

fn expand_path(value: &str, home: Option<&str>) -> String {
    expand_with_home(value, home)
}

fn normalize_app_name(value: &str) -> String {
    value.trim().trim_end_matches(".app").trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_roots_must_not_nest_with_any_scan_root() {
        let base = std::env::temp_dir().join(format!("look-extra-roots-{}", std::process::id()));
        let path = |rel: &str| base.join(rel).to_string_lossy().into_owned();
        for dir in ["docs/inner", "music/live", "photos"] {
            std::fs::create_dir_all(base.join(dir)).expect("a scratch directory");
        }
        let config = RuntimeConfig {
            file_scan_roots: vec![path("docs")],
            ..RuntimeConfig::default()
        };
        let extras = vec![path("music")];

        assert_eq!(config.check_extra_root(&path("photos"), &extras), Ok(()));
        assert_eq!(
            config.check_extra_root(&path("docs/inner"), &extras),
            Err(ExtraRootProblem::CoveredByScanRoots)
        );
        assert_eq!(
            config.check_extra_root(&base.to_string_lossy(), &extras),
            Err(ExtraRootProblem::CoveredByScanRoots)
        );
        assert_eq!(
            config.check_extra_root(&path("music/live"), &extras),
            Err(ExtraRootProblem::OverlapsExtraRoot(path("music")))
        );
        assert_eq!(
            config.check_extra_root(&path("missing"), &extras),
            Err(ExtraRootProblem::NotDirectory)
        );
        #[cfg(unix)]
        assert_eq!(
            config.check_extra_root("/", &[]),
            Err(ExtraRootProblem::RiskySystemRoot)
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn parse_csv_skips_empty_tokens() {
        let parsed = parse_csv("Desktop, Documents, ,Downloads");
        assert_eq!(parsed, vec!["Desktop", "Documents", "Downloads"]);
    }

    #[test]
    fn parse_csv_supports_escaped_commas() {
        let parsed = parse_csv("/Users/demo/Foo\\,Bar,/Users/demo/Baz");
        assert_eq!(parsed, vec!["/Users/demo/Foo,Bar", "/Users/demo/Baz"]);
    }

    #[test]
    fn parse_csv_preserves_windows_path_separators() {
        let parsed = parse_csv("C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs");
        assert_eq!(
            parsed,
            vec!["C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs"]
        );
    }

    #[test]
    fn parse_csv_unescapes_trailing_backslash_roots() {
        // Windows drive roots end in `\`; the writer escapes each backslash so
        // the trailing one can't merge with the delimiter. `D:\` -> `D:\\`.
        let parsed = parse_csv(r"D:\\,E:\\");
        assert_eq!(parsed, vec![r"D:\", r"E:\"]);
    }

    #[test]
    fn parse_csv_unescapes_doubled_backslash_unc() {
        // UNC roots are stored with every backslash doubled and decode back.
        let parsed = parse_csv(r"\\\\server\\share\\apps,/Users/demo/Apps");
        assert_eq!(parsed, vec![r"\\server\share\apps", "/Users/demo/Apps"]);
    }

    #[test]
    fn parse_pattern_values_trims_and_deduplicates_entries() {
        // Case: " ~/Project/**/*.log | | ~/Project/**/*.tmp | ~/Project/**/*.log "
        let parsed = parse_pattern_values(
            " ~/Project/**/*.log | | ~/Project/**/*.tmp | ~/Project/**/*.log ",
        );
        assert_eq!(parsed, vec!["~/Project/**/*.log", "~/Project/**/*.tmp"]);
    }

    #[test]
    fn expand_path_supports_home_tokens() {
        let home = Some("/Users/demo");
        assert_eq!(expand_path("~/Projects", home), "/Users/demo/Projects");
        assert_eq!(expand_path("Documents", home), "/Users/demo/Documents");
        assert_eq!(expand_path("/tmp", home), "/tmp");
    }

    #[test]
    fn parse_positive_usize_rejects_invalid_values() {
        assert_eq!(parse_positive_usize("5"), Some(5));
        assert_eq!(parse_positive_usize("0"), None);
        assert_eq!(parse_positive_usize("not-a-number"), None);
    }

    #[test]
    fn normalize_app_name_handles_suffix_and_case() {
        assert_eq!(normalize_app_name("Safari.app"), "safari");
        assert_eq!(
            normalize_app_name("  Visual Studio Code  "),
            "visual studio code"
        );
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn app_scan_roots_include_finder_embedded_apps() {
        let roots = default_app_scan_roots();
        assert!(
            roots
                .iter()
                .any(|root| root == "/System/Library/CoreServices/Finder.app/Contents/Applications")
        );
        assert!(
            roots
                .iter()
                .any(|root| root == "/System/Library/CoreServices/Applications")
        );
    }

    #[test]
    fn expand_path_preserves_windows_absolute_paths() {
        let home = Some("C:\\Users\\demo");
        assert_eq!(
            expand_path("C:\\Program Files\\Look", home),
            "C:\\Program Files\\Look"
        );
        assert_eq!(
            expand_path("\\\\server\\share\\folder", home),
            "\\\\server\\share\\folder"
        );
    }

    #[test]
    fn expand_path_uses_windows_separator_when_home_is_windows_style() {
        let home = Some("C:\\Users\\demo");
        assert_eq!(expand_path("~/Projects", home), "C:\\Users\\demo\\Projects");
        assert_eq!(expand_path("Documents", home), "C:\\Users\\demo\\Documents");
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn user_home_dir_prefers_userprofile_over_home_on_windows() {
        unsafe {
            env::set_var("HOME", "/c/Users/posix-home");
            env::set_var("USERPROFILE", "C:/Users/win-home");
        }

        assert_eq!(user_home_dir().as_deref(), Some("C:/Users/win-home"));
    }

    #[test]
    fn skip_dir_names_from_config_are_appended_not_replaced() {
        let tmp = std::env::temp_dir().join(format!(
            "look-config-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after epoch")
                .as_nanos()
        ));

        std::fs::write(&tmp, "skip_dir_names=vendor\n").expect("should write temporary config");

        let mut config = RuntimeConfig::default();
        config.apply_from_file(&tmp);

        assert!(
            config
                .skip_dir_names
                .iter()
                .any(|name| name == "node_modules")
        );
        assert!(config.skip_dir_names.iter().any(|name| name == "vendor"));

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn lazy_indexing_enabled_is_loaded_from_config() {
        let tmp = std::env::temp_dir().join(format!(
            "look-config-test-lazy-indexing-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after epoch")
                .as_nanos()
        ));

        std::fs::write(&tmp, "lazy_indexing_enabled=false\n")
            .expect("should write temporary config");

        let mut config = RuntimeConfig::default();
        assert!(config.lazy_indexing_enabled);

        config.apply_from_file(&tmp);
        assert!(!config.lazy_indexing_enabled);

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn only_macos_seeds_the_cosmetic_theme_keys() {
        let seeded = default_config_contents()
            .lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .any(|line| line.trim_start().starts_with("ui_"));
        // Seeding one puts it back into every linows config on load, where it
        // outranks theme-defaults.js.
        assert_eq!(seeded, cfg!(target_os = "macos"));
    }

    #[test]
    fn default_config_contents_include_lazy_indexing_enabled() {
        assert!(default_config_contents().contains("lazy_indexing_enabled=true"));
    }

    /// The trailing blank line is part of the assertion: without it the comment
    /// for the next key reads as part of this one.
    #[test]
    fn default_config_contents_include_translate_languages() {
        assert!(default_config_contents().contains("\ntranslate_languages=vi,en,ja\n\n"));
    }

    fn config_from(contents: &str, label: &str) -> RuntimeConfig {
        let tmp = std::env::temp_dir().join(format!(
            "look-config-test-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after epoch")
                .as_nanos()
        ));
        std::fs::write(&tmp, contents).expect("write temporary config");

        let mut config = RuntimeConfig::default();
        config.apply_from_file(&tmp);

        let _ = std::fs::remove_file(&tmp);
        config
    }

    #[test]
    fn tools_are_unset_until_declared() {
        assert!(RuntimeConfig::default().tools.is_empty());
        assert!(
            config_from("file_scan_depth=4\n", "tools-absent")
                .tools
                .is_empty()
        );
    }

    #[test]
    fn every_tool_key_loads_from_config() {
        let declared = look_tools::key::ALL
            .iter()
            .map(|key| format!("{key}=ghostty\n"))
            .collect::<String>();

        let tools = config_from(&declared, "tools-all").tools;

        assert_eq!(tools.text_editor.as_deref(), Some("ghostty"));
        assert_eq!(tools.code_editor.as_deref(), Some("ghostty"));
        assert_eq!(tools.terminal.as_deref(), Some("ghostty"));
        assert_eq!(tools.browser.as_deref(), Some("ghostty"));
        assert_eq!(tools.file_manager.as_deref(), Some("ghostty"));
    }

    #[test]
    fn tool_keys_survive_comments_and_whitespace() {
        let tools = config_from(
            "  terminal = ghostty   # my terminal\ntext_editor=\n",
            "tools-trim",
        )
        .tools;

        assert_eq!(tools.terminal.as_deref(), Some("ghostty"));
        assert!(tools.text_editor.is_none());
    }

    #[test]
    fn tool_keys_ship_empty_and_declare_nothing() {
        let defaults = default_config_contents();
        for key in ADVERTISED_TOOL_KEYS {
            assert!(defaults.contains(&format!("\n{key}=\n")));
        }
        assert!(config_from(&defaults, "tools-default").tools.is_empty());
    }

    #[test]
    fn update_adds_missing_keys_under_their_comment_once() {
        let defaults = "# group\nfirst=1\n\n# group\n# about second\nsecond=\nthird=3\n\n# about fourth\nfourth=4\n";
        let existing = "# group\nfirst=9\n# third=0\n";
        let added = missing_default_entries(existing, defaults);

        assert_eq!(
            added,
            "# about second\nsecond=\n\n# about fourth\nfourth=4\n"
        );
        assert_eq!(
            missing_default_entries(&format!("{existing}{added}"), defaults),
            ""
        );
    }

    #[test]
    fn update_gives_the_group_comment_to_the_first_missing_key() {
        let defaults = "# tools\nfirst=\nsecond=\n# about third\nthird=\nfourth=\n";
        let added = missing_default_entries("first=zed\nthird=1\n", defaults);

        assert_eq!(added, "# tools\nsecond=\nfourth=\n");
    }

    #[test]
    fn update_adds_tool_keys_a_config_has_only_as_examples() {
        let defaults = default_config_contents();
        let with_examples = ADVERTISED_TOOL_KEYS
            .iter()
            .fold(defaults.clone(), |config, key| {
                config.replace(&format!("\n{key}=\n"), &format!("\n# {key}=example\n"))
            });

        let added = missing_default_entries(&with_examples, &defaults);
        let expected: String = ADVERTISED_TOOL_KEYS
            .iter()
            .map(|key| format!("{key}=\n"))
            .collect();
        assert_eq!(added, expected);
        assert_eq!(
            missing_default_entries(&format!("{with_examples}{added}"), &defaults),
            ""
        );
    }

    #[test]
    fn update_backfills_the_web_search_engine_into_an_older_config() {
        let defaults = default_config_contents();
        let older = defaults.replace("web_search_engine=google\n", "");

        let added = missing_default_entries(&older, &defaults);

        assert!(added.contains("web_search_engine=google\n"), "{added}");
        // A config that picked an engine, or commented the key out, is left alone.
        let chosen = defaults.replace("web_search_engine=google", "web_search_engine=bing");
        assert_eq!(missing_default_entries(&chosen, &defaults), "");
        let commented = defaults.replace("web_search_engine=google", "# web_search_engine=google");
        assert_eq!(missing_default_entries(&commented, &defaults), "");
    }

    #[cfg(unix)]
    #[test]
    fn update_writes_through_a_symlinked_config() {
        let target = temp_config("symlink-target");
        let link = temp_config("symlink");
        std::fs::write(&target, "app_scan_depth=3\n").expect("should write temporary config");
        std::os::unix::fs::symlink(&target, &link).expect("should link temporary config");

        ensure_default_config_file(&link);

        let contents = std::fs::read_to_string(&target).expect("should read updated config");
        assert!(contents.starts_with("app_scan_depth=3\n"));
        assert!(contents.contains("\nfile_scan_limit=8000"));
        assert!(
            std::fs::symlink_metadata(&link)
                .expect("link should remain")
                .file_type()
                .is_symlink()
        );

        let _ = std::fs::remove_file(&link);
        let _ = std::fs::remove_file(&target);
    }

    #[test]
    fn update_leaves_a_read_only_config_alone() {
        let tmp = temp_config("read-only");
        let original = "app_scan_depth=3\n";
        std::fs::write(&tmp, original).expect("should write temporary config");
        let writable = std::fs::metadata(&tmp)
            .expect("should stat config")
            .permissions();
        let mut locked = writable.clone();
        locked.set_readonly(true);
        std::fs::set_permissions(&tmp, locked).expect("should lock config");

        // Root can write it anyway.
        if std::fs::OpenOptions::new().write(true).open(&tmp).is_err() {
            ensure_default_config_file(&tmp);

            assert_eq!(
                std::fs::read_to_string(&tmp).expect("should read config"),
                original
            );
        }
        let _ = std::fs::set_permissions(&tmp, writable);
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn update_keeps_one_marker_and_drops_older_repeats() {
        let tmp = temp_config("marker");
        std::fs::write(
            &tmp,
            format!("app_scan_depth=3\n\n{UPDATE_MARKER}\nfirst=1\n\n{UPDATE_MARKER}\nsecond=2\n"),
        )
        .expect("should write temporary config");

        ensure_default_config_file(&tmp);
        let contents = std::fs::read_to_string(&tmp).expect("should read updated config");

        assert_eq!(contents.matches(UPDATE_MARKER).count(), 1);
        assert!(contents.contains("first=1\n\nsecond=2\n"));
        assert!(contents.contains("\nfile_scan_limit=8000"));

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn a_blank_config_gets_the_whole_template() {
        let tmp = temp_config("blank");
        std::fs::write(&tmp, "\n").expect("should write temporary config");

        ensure_default_config_file(&tmp);

        assert_eq!(
            std::fs::read_to_string(&tmp).expect("should read config"),
            default_config_contents()
        );
        let _ = std::fs::remove_file(&tmp);
    }

    fn temp_config(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "look-config-test-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after epoch")
                .as_nanos()
        ))
    }

    /// `browser` parses, but no action reads it yet: Look has no URL row for it
    /// to act on. Advertising it would make it a key a user can set and get
    /// silence from, which is the trap `specs/preferred-tools.md` §6 calls out.
    /// Document it here when something consumes it.
    #[test]
    fn unconsumed_tool_keys_are_not_advertised() {
        // The assignment form, not the bare word: `ignored_patterns_browser=`
        // is a different key that legitimately contains it.
        let defaults = default_config_contents();
        for form in ["# browser=", "\nbrowser="] {
            assert!(
                !defaults.contains(form),
                "{form:?} should not be advertised"
            );
        }

        let unadvertised: Vec<_> = look_tools::key::ALL
            .iter()
            .filter(|key| !ADVERTISED_TOOL_KEYS.contains(key))
            .collect();
        assert_eq!(unadvertised, vec![&look_tools::key::BROWSER]);
    }

    const ADVERTISED_TOOL_KEYS: &[&str] = &[
        look_tools::key::TEXT_EDITOR,
        look_tools::key::CODE_EDITOR,
        look_tools::key::TERMINAL,
        look_tools::key::FILE_MANAGER,
    ];

    #[test]
    fn localized_app_names_defaults_to_false_and_loads_from_config() {
        let tmp = std::env::temp_dir().join(format!(
            "look-config-test-localized-app-names-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after epoch")
                .as_nanos()
        ));

        std::fs::write(&tmp, "localized_app_names=true\n").expect("write temporary config");

        let mut config = RuntimeConfig::default();
        assert!(!config.localized_app_names);

        config.apply_from_file(&tmp);
        assert!(config.localized_app_names);
        assert!(default_config_contents().contains("localized_app_names=false"));

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn pinyin_search_enabled_defaults_to_true_and_loads_from_config() {
        let tmp = std::env::temp_dir().join(format!(
            "look-config-test-pinyin-search-enabled-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after epoch")
                .as_nanos()
        ));

        std::fs::write(&tmp, "pinyin_search_enabled=false\n").expect("write temporary config");

        let mut config = RuntimeConfig::default();
        assert!(config.pinyin_search_enabled);

        config.apply_from_file(&tmp);
        assert!(!config.pinyin_search_enabled);
        assert!(default_config_contents().contains("pinyin_search_enabled=true"));

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn default_config_contents_include_coreservices_applications_root() {
        assert!(default_config_contents().contains("/System/Library/CoreServices/Applications"));
    }

    #[test]
    fn alias_entries_are_loaded_from_config() {
        let tmp = std::env::temp_dir().join(format!(
            "look-config-test-aliases-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after epoch")
                .as_nanos()
        ));

        std::fs::write(
            &tmp,
            "alias_note=Notion| Obsidian | Notes\nalias_code=VSCode|IntelliJ IDEA\n",
        )
        .expect("should write temporary config");

        let mut config = RuntimeConfig::default();
        config.apply_from_file(&tmp);

        assert_eq!(
            config.search_aliases.get("note"),
            Some(&vec![
                "notion".to_string(),
                "obsidian".to_string(),
                "notes".to_string()
            ])
        );
        assert_eq!(
            config.search_aliases.get("code"),
            Some(&vec!["vscode".to_string(), "intellij idea".to_string()])
        );

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn alias_entry_can_remove_default_alias() {
        let tmp = std::env::temp_dir().join(format!(
            "look-config-test-alias-remove-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after epoch")
                .as_nanos()
        ));

        std::fs::write(&tmp, "alias_note=\n").expect("should write temporary config");

        let mut config = RuntimeConfig::default();
        assert!(config.search_aliases.contains_key("note"));

        config.apply_from_file(&tmp);
        assert!(!config.search_aliases.contains_key("note"));

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn ignored_pattern_entries_are_loaded_from_config() {
        // Case:
        // ignored_patterns_logs=/Users/demo/Project/**/*.log | /Users/demo/Project/**/*.tmp
        // ignored_patterns_more=/Users/demo/Project/**/*.tmp|[invalid
        // lazy_indexing_enabled=false
        let tmp = std::env::temp_dir().join(format!(
            "look-config-test-ignored-patterns-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after epoch")
                .as_nanos()
        ));

        std::fs::write(
            &tmp,
            "ignored_patterns_logs=/Users/demo/Project/**/*.log | /Users/demo/Project/**/*.tmp\nignored_patterns_more=/Users/demo/Project/**/*.tmp|[invalid\nlazy_indexing_enabled=false\n",
        )
        .expect("should write temporary config");

        let mut config = RuntimeConfig::default();
        config.apply_from_file(&tmp);

        assert_eq!(
            config.ignored_file_patterns,
            vec![
                "/Users/demo/Project/**/*.log".to_string(),
                "/Users/demo/Project/**/*.tmp".to_string()
            ]
        );
        assert!(!config.lazy_indexing_enabled);

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn ignored_pattern_empty_values_do_not_fail_parsing() {
        // Case:
        // ignored_patterns_empty=
        // ignored_patterns_spaces= |  |
        // lazy_indexing_enabled=false
        let tmp = std::env::temp_dir().join(format!(
            "look-config-test-ignored-patterns-empty-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after epoch")
                .as_nanos()
        ));

        std::fs::write(
            &tmp,
            "ignored_patterns_empty=\nignored_patterns_spaces= |  |\nlazy_indexing_enabled=false\n",
        )
        .expect("should write temporary config");

        let mut config = RuntimeConfig::default();
        config.apply_from_file(&tmp);

        assert!(config.ignored_file_patterns.is_empty());
        assert!(!config.lazy_indexing_enabled);

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn ignored_pattern_windows_style_path_is_accepted() {
        // Case: ignored_patterns_windows=C:\Users\me\AppData\Local\Temp\**\*.etl
        let tmp = std::env::temp_dir().join(format!(
            "look-config-test-ignored-patterns-windows-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after epoch")
                .as_nanos()
        ));

        std::fs::write(
            &tmp,
            r"ignored_patterns_windows=C:\Users\me\AppData\Local\Temp\**\*.etl
",
        )
        .expect("should write temporary config");

        let mut config = RuntimeConfig::default();
        config.apply_from_file(&tmp);

        assert_eq!(
            config.ignored_file_patterns,
            vec![r"C:\Users\me\AppData\Local\Temp\**\*.etl".to_string()]
        );

        let _ = std::fs::remove_file(&tmp);
    }

    // End-to-end across the seam the other tests skip: a Windows pattern goes
    // through the real config parse-and-store step, then is matched the exact
    // way `walk_files` (index/files.rs) does. The Windows tests elsewhere build
    // matchers from the raw pattern and never feed config's STORED output back
    // into the walk matcher, which is where the Windows path breaks.
    #[test]
    fn windows_pattern_from_config_ignores_backslash_candidate() {
        let tmp = std::env::temp_dir().join(format!(
            "look-config-test-ignored-patterns-walk-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after epoch")
                .as_nanos()
        ));
        std::fs::write(
            &tmp,
            "ignored_patterns_win=C:\\Users\\me\\Temp\\**\\*.etl\n",
        )
        .expect("should write temporary config");

        let mut config = RuntimeConfig::default();
        config.apply_from_file(&tmp);
        let _ = std::fs::remove_file(&tmp);

        // Rebuild matchers exactly like `walk_files`, from the STORED patterns.
        let matchers = config
            .ignored_file_patterns
            .iter()
            .filter_map(|pattern| compile_ignore_matcher(pattern))
            .collect::<Vec<_>>();

        // Candidate as the `ignore` walker emits it on Windows: native
        // backslashes, on-disk casing.
        let candidate = r"C:\Users\Me\Temp\nested\trace.etl";
        let ignored = matchers.iter().any(|(policy, glob_matcher)| {
            glob_matcher.is_match(&*policy.normalize_for_matching(candidate))
        });

        assert!(
            ignored,
            "a Windows pattern loaded from config should ignore the matching backslash candidate"
        );
    }

    // Full flow for the Windows home form `~\`, across both steps the other
    // tests split: config.rs splits + dedups the raw values and stores each one
    // home-expanded (raw, not policy-normalized); files.rs builds the matcher
    // from that stored string. Uses an explicit Windows home so the assertion is
    // deterministic regardless of the machine's real HOME.
    #[test]
    fn home_tilde_pattern_from_config_ignores_backslash_candidate() {
        let home = Some("C:\\Users\\me");

        // Step 1 (config.rs): split on `|`, trim, drop the duplicate.
        let raw = parse_pattern_values(r" ~\Temp\**\*.log | ~\Temp\**\*.log | ~\Temp\**\*.log ");
        assert_eq!(raw, vec![r"~\Temp\**\*.log".to_string()]);

        // Step 2 (config.rs): store each home-expanded, still raw (un-normalized).
        let stored: Vec<String> = raw
            .iter()
            .map(|pattern| expand_path(pattern, home))
            .collect();
        assert_eq!(stored, vec![r"C:\Users\me\Temp\**\*.log".to_string()]);

        // Step 3 (files.rs): build the matcher from the stored pattern and match
        // a candidate as the walker emits it on Windows (backslashes, on-disk
        // casing).
        let (policy, matcher) = compile_ignore_matcher(&stored[0]).expect("pattern should compile");
        assert!(
            matcher.is_match(&*policy.normalize_for_matching(r"C:\Users\Me\Temp\nested\trace.log")),
            "a ~\\ home pattern from config should ignore the matching candidate"
        );
        // A different extension under the same dir stays visible.
        assert!(
            !matcher
                .is_match(&*policy.normalize_for_matching(r"C:\Users\Me\Temp\nested\trace.txt"))
        );
    }

    #[test]
    fn default_config_contents_include_alias_entries() {
        let contents = default_config_contents();
        assert!(contents.contains("alias_note=Notion|Obsidian|Notes|Apple Notes|Bear|Logseq"));
        assert!(contents
            .contains("alias_code=Visual Studio Code|VSCode|Cursor|Windsurf|IntelliJ IDEA|PyCharm|WebStorm|Neovim|Xcode|Zed"));
        assert!(
            contents
                .contains("alias_term=Terminal|iTerm|iTerm2|Ghostty|WezTerm|Alacritty|Kitty|Warp")
        );
        assert!(contents.contains("alias_chat=Slack|Discord|Telegram|Messages"));
        assert!(contents.contains("alias_music=Spotify|Apple Music|Music"));
        assert!(contents.contains("alias_brow=Safari|Arc|Google Chrome|Chrome|Firefox|Brave"));
    }

    #[test]
    fn strip_comments_keeps_hash_inside_values() {
        // A `#` in a path is part of the value, not the start of a comment.
        assert_eq!(
            strip_comments("file_exclude_paths=/Users/me/pic#1.png"),
            "file_exclude_paths=/Users/me/pic#1.png"
        );
        // A `#` after whitespace still starts a trailing comment.
        assert_eq!(
            strip_comments("file_scan_depth=6  # my note"),
            "file_scan_depth=6  "
        );
        // And a full-line comment is still a comment.
        assert_eq!(strip_comments("# UI theme"), "");
    }

    #[test]
    fn commented_out_key_is_not_resurrected_by_update() {
        let tmp = std::env::temp_dir().join(format!(
            "look-config-test-commented-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after epoch")
                .as_nanos()
        ));

        std::fs::write(&tmp, "app_scan_depth=3\n# lazy_indexing_enabled=false\n")
            .expect("should write temporary config");

        ensure_default_config_file(&tmp);
        let contents = std::fs::read_to_string(&tmp).expect("should read migrated config");

        assert!(
            contents.contains("# lazy_indexing_enabled=false"),
            "the user's commented-out key should survive"
        );
        assert_eq!(
            contents.matches("\nlazy_indexing_enabled=").count(),
            0,
            "a commented-out key must not be appended back as a live key"
        );
        assert!(
            contents.contains("\nfile_scan_limit=8000"),
            "keys the user never mentioned must still be appended, or the update did nothing \
             and this test would pass for the wrong reason"
        );

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn parse_config_keys_reads_live_and_commented_out_assignments() {
        let keys = parse_config_keys(
            "app_scan_depth=3\n# lazy_indexing_enabled=false\n#file_scan_limit=8000\n",
        );

        assert!(keys.contains("app_scan_depth"));
        assert!(keys.contains("lazy_indexing_enabled"));
        assert!(
            keys.contains("file_scan_limit"),
            "a `#key=value` with no space still names a key"
        );
    }

    #[test]
    fn parse_config_keys_skips_commented_tool_examples() {
        let keys = parse_config_keys("# text_editor=nvim\ncode_editor=zed\n");

        assert!(!keys.contains(look_tools::key::TEXT_EDITOR));
        assert!(keys.contains(look_tools::key::CODE_EDITOR));
    }

    #[test]
    fn parse_config_keys_ignores_prose_comments_that_contain_equals() {
        // The generated config ships this line. Its left side is a sentence, not a key,
        // and misreading it as one would suppress a real key from the update.
        let keys = parse_config_keys(
            "# Search aliases (apps + System Settings). Format: alias_<keyword>=Term1|Term2|Term3\n\
             # Backend indexing (file_scan_depth: 1-12)\n",
        );

        assert!(keys.is_empty(), "prose comments name no keys, got {keys:?}");
    }

    #[test]
    fn ensure_default_config_file_appends_missing_keys_without_overwriting_existing() {
        let tmp = std::env::temp_dir().join(format!(
            "look-config-test-migrate-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after epoch")
                .as_nanos()
        ));

        std::fs::write(
            &tmp,
            "# existing user settings\napp_scan_depth=9\napp_scan_roots=/Applications\n",
        )
        .expect("should write temporary config");

        ensure_default_config_file(&tmp);
        let contents = std::fs::read_to_string(&tmp).expect("should read migrated config");

        assert!(contents.contains("app_scan_depth=9"));
        assert!(contents.contains("app_scan_roots=/Applications\n"));
        assert!(contents.contains("alias_note=Notion|Obsidian|Notes|Apple Notes|Bear|Logseq"));
        assert!(contents.contains("query_retention_seconds=5"));
        assert!(contents.contains("super_actions_enabled=false"));
        assert_eq!(
            contents.matches("app_scan_depth=").count(),
            1,
            "existing keys should not be duplicated"
        );

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn fresh_config_hides_super_actions() {
        assert!(default_config_contents().contains("\nsuper_actions_enabled=false\n"));
    }
}
