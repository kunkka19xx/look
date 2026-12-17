use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub struct ConfigPayload {
    pub path: String,
    pub entries: Vec<ConfigEntry>,
}

#[derive(Serialize)]
pub struct ConfigEntry {
    pub key: String,
    pub value: String,
}

#[derive(Deserialize)]
pub struct ConfigUpdate {
    pub key: String,
    pub value: String,
}
pub fn get_config() -> ConfigPayload {
    let path = config_file_path();
    let path_str = path.to_string_lossy().to_string();
    let contents = std::fs::read_to_string(&path).unwrap_or_default();
    let mut entries = Vec::new();
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            entries.push(ConfigEntry {
                key: key.trim().to_string(),
                value: value.trim().to_string(),
            });
        }
    }
    ConfigPayload {
        path: path_str,
        entries,
    }
}
pub fn set_config(updates: Vec<ConfigUpdate>) -> Result<(), String> {
    write_config(updates, &[])
}

/// `updates` replace or append their lines, `removals` take theirs out.
/// One writer at a time: this is a read-modify-write of the whole file,
/// and two threads crossing would drop each other's keys.
pub fn write_config(updates: Vec<ConfigUpdate>, removals: &[String]) -> Result<(), String> {
    static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _writing = WRITING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let path = config_file_path();
    // Distinguish "file absent" (fine, start from empty) from "file exists but
    // is unreadable" (bad permissions, non-UTF-8). Treating an unreadable file
    // as empty and writing back only this call's keys would erase every other
    // setting, comment, and blank line - a single slider save wiping the file.
    let contents = match std::fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("Refusing to overwrite an unreadable config: {e}")),
    };
    let mut lines: Vec<String> = contents
        .lines()
        .filter(|line| !removals.iter().any(|key| assigns(line, key)))
        .map(|l| l.to_string())
        .collect();

    for update in &updates {
        let new_line = format!("{}={}", update.key, update.value);
        let mut found = false;
        for line in &mut lines {
            if assigns(line, &update.key) {
                *line = new_line.clone();
                found = true;
                break;
            }
        }
        if !found {
            lines.push(new_line);
        }
    }

    let mut output = lines.join("\n");
    if !output.ends_with('\n') {
        output.push('\n');
    }
    std::fs::write(&path, output).map_err(|e| format!("Failed to write config: {e}"))?;
    invalidate_cache();
    Ok(())
}
/// An uncommented `key=...` line for `key`.
fn assigns(line: &str, key: &str) -> bool {
    let trimmed = line.trim();
    !trimmed.starts_with('#')
        && trimmed
            .split_once('=')
            .is_some_and(|(k, _)| k.trim() == key)
}

pub fn reset_config() -> Result<(), String> {
    let path = config_file_path();
    std::fs::write(&path, default_config_contents())
        .map_err(|e| format!("Failed to reset config: {e}"))?;
    invalidate_cache();
    Ok(())
}

/// Reset's template: the engine's, then keys only this shell reads.
fn default_config_contents() -> String {
    look_engine::config::default_config_contents() + SHELL_CONFIG_SECTION
}

const SHELL_CONFIG_SECTION: &str = "\n\
# Right end of the search bar: running, pinned, todo, script, none\n\
bar_slot=running\n\
# With bar_slot=pinned: up to nine app ids, filled by Pin to bar on an app row\n\
pinned_apps=\n\
# With bar_slot=script: a command, or the path of a script, whose first\n\
# output line the bar shows\n\
bar_script=\n\
\n\
# Clipboard history, c\" and ci\". false stops the recording and deletes\n\
# the clips already kept. Clips a password manager marks as secret are\n\
# never recorded.\n\
clipboard_history_enabled=true\n\
\n\
# How many copied images ci\" keeps (5-50). Each one is a file on disk,\n\
# so this is capped well below the text history.\n\
clipboard_image_limit=20\n\
\n\
# Home-screen inner gap in px (0-24). 0 keeps the classic framed panel;\n\
# above 0 the home screen splits into floating tiles separated by this\n\
# gap. Unset takes the built-in default.\n\
# inner_gap=\n\
\n\
# Window layout: split (results + preview) or compact (smaller, results only)\n\
layout=split\n\
\n\
# Web answers - inline answer card for question-like queries. Set false to\n\
# disable all network answer features and run fully offline.\n\
ai_enabled=true\n\
\n\
# Launcher animations - the arrival, the entrance staggers, the selection\n\
# glide. false shows every change instantly. Same key as macOS.\n\
animations_enabled=true\n\
\n\
# Christmas decorations over any theme - falling snow, glowing lights\n\
# behind the panels (dark themes), Santa behind the results and a\n\
# snowman search icon. Same key as macOS.\n\
christmas_decorations=false\n\
# How much snow falls with them: 1, 1.25, 1.5 or 2 times the default.\n\
christmas_snow=1\n\
\n\
# The digits on the result rows, the ones Ctrl+1..9 open. false hides\n\
# them; the chords still work.\n\
row_digits=true\n\
\n\
# UI theme: unset takes the built-in default. Pick one in Settings.\n\
# ui_theme=\n";

/// Re-exported, not repeated: a second name is a second file.
pub use look_engine::config_path::ENV_CONFIG_PATH;

const CLIPBOARD_HISTORY_LIMIT_KEY: &str = "clipboard_history_limit";
pub const CLIPBOARD_HISTORY_LIMIT_DEFAULT: usize = 10;
pub const CLIPBOARD_HISTORY_LIMIT_MIN: usize = 10;
pub const CLIPBOARD_HISTORY_LIMIT_MAX: usize = 100;
const CLIPBOARD_HISTORY_ENABLED_KEY: &str = "clipboard_history_enabled";
const CLIPBOARD_IMAGE_LIMIT_KEY: &str = "clipboard_image_limit";
/// Capped far lower than text, and separately: each image is a file on disk,
/// and a screenshot burst must not push the text history out.
pub const CLIPBOARD_IMAGE_LIMIT_DEFAULT: usize = 20;
pub const CLIPBOARD_IMAGE_LIMIT_MIN: usize = 5;
pub const CLIPBOARD_IMAGE_LIMIT_MAX: usize = 50;
const TODO_TASK_LIMIT_KEY: &str = "todo_task_limit";
pub const TODO_TASK_LIMIT_DEFAULT: usize = 3;
pub const TODO_TASK_LIMIT_MIN: usize = 1;
pub const TODO_TASK_LIMIT_MAX: usize = 20;
const TODO_REPEAT_LIMIT_KEY: &str = "todo_repeat_limit";
/// Days a repeated /todo task reaches ahead, counting the day it starts on.
pub const TODO_REPEAT_LIMIT_DEFAULT: usize = 30;
pub const TODO_REPEAT_LIMIT_MIN: usize = 1;
pub const TODO_REPEAT_LIMIT_MAX: usize = 365;
const QUERY_RETENTION_SECONDS_KEY: &str = "query_retention_seconds";
const TRANSLATE_LANGUAGES_KEY: &str = "translate_languages";
pub const QUERY_RETENTION_SECONDS_DEFAULT: i64 = 5;
/// The opt-out every negative value normalizes to.
pub const QUERY_RETENTION_SECONDS_NEVER: i64 = -1;
const LAYOUT_KEY: &str = "layout";

/// Same key and values as macOS `LauncherLayout`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LauncherLayout {
    #[default]
    Split,
    Compact,
}

impl LauncherLayout {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "split" => Some(Self::Split),
            "compact" => Some(Self::Compact),
            _ => None,
        }
    }

    /// The config value, as `parse` reads it back.
    pub fn key(self) -> &'static str {
        match self {
            Self::Split => "split",
            Self::Compact => "compact",
        }
    }

    pub fn flipped(self) -> Self {
        match self {
            Self::Split => Self::Compact,
            Self::Compact => Self::Split,
        }
    }
}

/// Drops a trailing comment. `#` only starts one at the beginning of the line or after
/// whitespace, so it survives inside a value: cutting at the first `#` anywhere would
/// truncate a path like `/Users/me/pic#1.png` down to `/Users/me/pic`, silently
/// corrupting the setting. Must stay in step with the cross-platform reader
/// in `core/engine/src/config.rs` (`strip_comments`), since both parse the same file.
pub fn strip_inline_comment(value: &str) -> &str {
    let mut previous_is_whitespace = true;
    for (index, character) in value.char_indices() {
        if character == '#' && previous_is_whitespace {
            return &value[..index];
        }
        previous_is_whitespace = character.is_whitespace();
    }
    value
}

/// How many clipboard clips to keep, read from `clipboard_history_limit` in the
/// config file. Returns the default (10) when the key is absent, unparseable, or
/// outside the accepted [10, 100] range.
pub fn clipboard_history_limit() -> usize {
    limit_from_file(
        CLIPBOARD_HISTORY_LIMIT_KEY,
        CLIPBOARD_HISTORY_LIMIT_MIN..=CLIPBOARD_HISTORY_LIMIT_MAX,
        CLIPBOARD_HISTORY_LIMIT_DEFAULT,
    )
}

/// `clipboard_history_enabled`: `false` stops the recording and drops what
/// was kept. On when absent or unreadable, as it always was.
pub fn clipboard_history_enabled() -> bool {
    let contents = std::fs::read_to_string(config_file_path()).unwrap_or_default();
    parse_clipboard_history_enabled(&contents)
}

fn parse_clipboard_history_enabled(contents: &str) -> bool {
    last_value(contents, CLIPBOARD_HISTORY_ENABLED_KEY)
        .and_then(look_engine::config::parse_bool)
        .unwrap_or(true)
}

/// How many copied images to keep, read from `clipboard_image_limit`. Same
/// rules as the text limit, over [5, 50].
pub fn clipboard_image_limit() -> usize {
    limit_from_file(
        CLIPBOARD_IMAGE_LIMIT_KEY,
        CLIPBOARD_IMAGE_LIMIT_MIN..=CLIPBOARD_IMAGE_LIMIT_MAX,
        CLIPBOARD_IMAGE_LIMIT_DEFAULT,
    )
}

/// The keys every window show reads. Read once and kept until the user
/// reloads or Look writes the file, as macOS keeps them: a show never
/// touches the disk.
struct ShowValues {
    layout: LauncherLayout,
    retention_secs: i64,
    translate_languages: Vec<look_answers::TranslateLanguage>,
    todo_task_limit: usize,
    todo_repeat_limit: usize,
}

static SHOW_VALUES: std::sync::Mutex<Option<ShowValues>> = std::sync::Mutex::new(None);

fn show_values<T>(pick: impl FnOnce(&ShowValues) -> T) -> T {
    let mut slot = SHOW_VALUES.lock().unwrap_or_else(|p| p.into_inner());
    let values = slot.get_or_insert_with(|| {
        let contents = std::fs::read_to_string(config_file_path()).unwrap_or_default();
        ShowValues {
            layout: parse_launcher_layout(&contents),
            retention_secs: parse_query_retention_seconds(&contents),
            translate_languages: look_answers::translate_languages(
                last_value(&contents, TRANSLATE_LANGUAGES_KEY).unwrap_or_default(),
            ),
            todo_task_limit: parse_limit(
                &contents,
                TODO_TASK_LIMIT_KEY,
                TODO_TASK_LIMIT_MIN..=TODO_TASK_LIMIT_MAX,
                TODO_TASK_LIMIT_DEFAULT,
            ),
            todo_repeat_limit: parse_limit(
                &contents,
                TODO_REPEAT_LIMIT_KEY,
                TODO_REPEAT_LIMIT_MIN..=TODO_REPEAT_LIMIT_MAX,
                TODO_REPEAT_LIMIT_DEFAULT,
            ),
        }
    });
    pick(values)
}

/// Drops what the shows keep, so the next one reads the file: on a reload,
/// and after Look's own writes.
pub fn invalidate_cache() {
    *SHOW_VALUES.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

/// `layout` from the config file; split when absent or unknown.
pub fn launcher_layout() -> LauncherLayout {
    show_values(|v| v.layout)
}

fn parse_launcher_layout(contents: &str) -> LauncherLayout {
    last_value(contents, LAYOUT_KEY)
        .and_then(LauncherLayout::parse)
        .unwrap_or_default()
}

/// The value of the last uncommented `key=value` line for `key`, trimmed.
fn last_value<'a>(contents: &'a str, key: &str) -> Option<&'a str> {
    let mut last: Option<&str> = None;
    for raw_line in contents.lines() {
        let line = strip_inline_comment(raw_line).trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((name, value)) = line.split_once('=')
            && name.trim() == key
        {
            last = Some(value.trim());
        }
    }
    last
}

fn limit_from_file(key: &str, range: std::ops::RangeInclusive<usize>, default: usize) -> usize {
    let Ok(contents) = std::fs::read_to_string(config_file_path()) else {
        return default;
    };
    parse_limit(&contents, key, range, default)
}

/// How long the main query survives while the launcher is hidden. A negative
/// value keeps it indefinitely.
pub fn query_retention_seconds() -> i64 {
    show_values(|v| v.retention_secs)
}

/// Target languages for the `t"` translation panel, parsed from
/// `translate_languages` and kept with the other show values. The parsing and
/// the label table live in `look_answers`, shared by the gpui and macOS shells.
pub fn translate_languages() -> Vec<look_answers::TranslateLanguage> {
    show_values(|v| v.translate_languages.clone())
}

/// Unfinished tasks `/todo` takes per day, `todo_task_limit`. Same key and
/// range as macOS.
pub fn todo_task_limit() -> usize {
    show_values(|v| v.todo_task_limit)
}

/// Days a repeated `/todo` task reaches ahead at most, `todo_repeat_limit`.
pub fn todo_repeat_limit() -> usize {
    show_values(|v| v.todo_repeat_limit)
}

/// A count out of range is a typo, not a request, so the default stands rather
/// than the nearest bound: clamping 999 to 100 looks like it worked.
fn parse_limit(
    contents: &str,
    key: &str,
    range: std::ops::RangeInclusive<usize>,
    default: usize,
) -> usize {
    match last_value(contents, key).map(str::parse::<usize>) {
        Some(Ok(parsed)) if range.contains(&parsed) => parsed,
        _ => default,
    }
}

/// Parses `query_retention_seconds` out of raw config contents. The last
/// assignment wins; returns the default only when the key is absent or
/// unparseable, so any number the user writes is the number they get.
fn parse_query_retention_seconds(contents: &str) -> i64 {
    let Some(value) = last_value(contents, QUERY_RETENTION_SECONDS_KEY) else {
        return QUERY_RETENTION_SECONDS_DEFAULT;
    };
    match value.parse::<i64>() {
        Ok(parsed) if parsed < 0 => QUERY_RETENTION_SECONDS_NEVER,
        Ok(parsed) => parsed,
        Err(_) => QUERY_RETENTION_SECONDS_DEFAULT,
    }
}

/// The config file to read and write, migrating a legacy `~/.look.config` into
/// `~/.look/` the first time.
///
/// Delegates to the shared resolver, home directory included: the app writes
/// this file as well as reading it, so a second answer would read one file and
/// save to another.
pub fn config_file_path() -> std::path::PathBuf {
    look_engine::config_path::current()
        .unwrap_or_else(|| look_engine::config_path::resolve_home(std::path::Path::new(".")))
        .path
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The parsing rules, without the filesystem or the shared
    /// `LOOK_CONFIG_PATH` env var behind them.
    fn parse_clipboard_history_limit(contents: &str) -> usize {
        parse_limit(
            contents,
            CLIPBOARD_HISTORY_LIMIT_KEY,
            CLIPBOARD_HISTORY_LIMIT_MIN..=CLIPBOARD_HISTORY_LIMIT_MAX,
            CLIPBOARD_HISTORY_LIMIT_DEFAULT,
        )
    }

    #[test]
    fn clipboard_history_is_on_unless_switched_off() {
        assert!(parse_clipboard_history_enabled(""));
        assert!(parse_clipboard_history_enabled(
            "clipboard_history_enabled=true\n"
        ));
        assert!(parse_clipboard_history_enabled(
            "clipboard_history_enabled=maybe\n"
        ));
        assert!(!parse_clipboard_history_enabled(
            "clipboard_history_enabled=false\n"
        ));
        assert!(!parse_clipboard_history_enabled(
            "clipboard_history_enabled=true\nclipboard_history_enabled=off # private\n"
        ));
    }

    #[test]
    fn missing_key_falls_back_to_default() {
        assert_eq!(
            parse_clipboard_history_limit(""),
            CLIPBOARD_HISTORY_LIMIT_DEFAULT
        );
        assert_eq!(
            parse_clipboard_history_limit("file_scan_limit=8000\nai_enabled=true\n"),
            CLIPBOARD_HISTORY_LIMIT_DEFAULT
        );
    }

    #[test]
    fn todo_task_limit_takes_its_range_and_falls_back() {
        let parse = |contents| {
            parse_limit(
                contents,
                TODO_TASK_LIMIT_KEY,
                TODO_TASK_LIMIT_MIN..=TODO_TASK_LIMIT_MAX,
                TODO_TASK_LIMIT_DEFAULT,
            )
        };
        assert_eq!(parse(""), 3);
        assert_eq!(parse("todo_task_limit=10\n"), 10);
        assert_eq!(parse("todo_task_limit=1\n"), 1);
        assert_eq!(parse("todo_task_limit=20\n"), 20);
        assert_eq!(parse("todo_task_limit=0\n"), 3);
        assert_eq!(parse("todo_task_limit=21\n"), 3);
        assert_eq!(parse("todo_task_limit=many\n"), 3);
    }

    #[test]
    fn todo_repeat_limit_takes_its_range_and_falls_back() {
        let parse = |contents| {
            parse_limit(
                contents,
                TODO_REPEAT_LIMIT_KEY,
                TODO_REPEAT_LIMIT_MIN..=TODO_REPEAT_LIMIT_MAX,
                TODO_REPEAT_LIMIT_DEFAULT,
            )
        };
        assert_eq!(parse(""), 30);
        assert_eq!(parse("todo_repeat_limit=90\n"), 90);
        assert_eq!(parse("todo_repeat_limit=1\n"), 1);
        assert_eq!(parse("todo_repeat_limit=365\n"), 365);
        assert_eq!(parse("todo_repeat_limit=0\n"), 30);
        assert_eq!(parse("todo_repeat_limit=366\n"), 30);
        assert_eq!(parse("todo_repeat_limit=long\n"), 30);
    }

    #[test]
    fn valid_in_range_value_is_used() {
        assert_eq!(
            parse_clipboard_history_limit("clipboard_history_limit=50\n"),
            50
        );
    }

    #[test]
    fn boundary_values_are_accepted() {
        assert_eq!(
            parse_clipboard_history_limit("clipboard_history_limit=10\n"),
            10
        );
        assert_eq!(
            parse_clipboard_history_limit("clipboard_history_limit=100\n"),
            100
        );
    }

    #[test]
    fn out_of_range_values_fall_back_to_default() {
        // Below min, above max, and zero all revert to the default rather than clamp.
        assert_eq!(
            parse_clipboard_history_limit("clipboard_history_limit=9\n"),
            CLIPBOARD_HISTORY_LIMIT_DEFAULT
        );
        assert_eq!(
            parse_clipboard_history_limit("clipboard_history_limit=101\n"),
            CLIPBOARD_HISTORY_LIMIT_DEFAULT
        );
        assert_eq!(
            parse_clipboard_history_limit("clipboard_history_limit=0\n"),
            CLIPBOARD_HISTORY_LIMIT_DEFAULT
        );
    }

    #[test]
    fn non_numeric_and_negative_values_fall_back_to_default() {
        assert_eq!(
            parse_clipboard_history_limit("clipboard_history_limit=abc\n"),
            CLIPBOARD_HISTORY_LIMIT_DEFAULT
        );
        // `-5` is not a valid usize, so parsing fails and we fall back.
        assert_eq!(
            parse_clipboard_history_limit("clipboard_history_limit=-5\n"),
            CLIPBOARD_HISTORY_LIMIT_DEFAULT
        );
        assert_eq!(
            parse_clipboard_history_limit("clipboard_history_limit=\n"),
            CLIPBOARD_HISTORY_LIMIT_DEFAULT
        );
    }

    #[test]
    fn surrounding_whitespace_is_ignored() {
        assert_eq!(
            parse_clipboard_history_limit("  clipboard_history_limit = 42 \n"),
            42
        );
    }

    #[test]
    fn trailing_inline_comment_is_stripped() {
        assert_eq!(
            parse_clipboard_history_limit(
                "clipboard_history_limit=50   # bumped for my workflow\n"
            ),
            50
        );
        // The comment must not smuggle an out-of-range value past the range check.
        assert_eq!(
            parse_clipboard_history_limit("clipboard_history_limit=999 # too big\n"),
            CLIPBOARD_HISTORY_LIMIT_DEFAULT
        );
    }

    #[test]
    fn commented_out_line_is_not_read() {
        assert_eq!(
            parse_clipboard_history_limit("# clipboard_history_limit=50\n"),
            CLIPBOARD_HISTORY_LIMIT_DEFAULT
        );
    }

    #[test]
    fn key_must_match_exactly_not_as_a_suffix() {
        // A different key that merely ends with the name must not match.
        assert_eq!(
            parse_clipboard_history_limit("my_clipboard_history_limit=50\n"),
            CLIPBOARD_HISTORY_LIMIT_DEFAULT
        );
    }

    #[test]
    fn last_assignment_wins() {
        assert_eq!(
            parse_clipboard_history_limit(
                "clipboard_history_limit=20\nclipboard_history_limit=80\n"
            ),
            80
        );
        // When the last duplicate is invalid the whole lookup falls back to the default,
        // even though an earlier line held a valid value.
        assert_eq!(
            parse_clipboard_history_limit(
                "clipboard_history_limit=50\nclipboard_history_limit=oops\n"
            ),
            CLIPBOARD_HISTORY_LIMIT_DEFAULT
        );
    }

    #[test]
    fn query_retention_defaults_to_clearing_not_to_never() {
        assert_ne!(
            QUERY_RETENTION_SECONDS_DEFAULT,
            QUERY_RETENTION_SECONDS_NEVER
        );
        const { assert!(QUERY_RETENTION_SECONDS_DEFAULT > 0) };
    }

    #[test]
    fn query_retention_missing_key_falls_back_to_default() {
        assert_eq!(
            parse_query_retention_seconds(""),
            QUERY_RETENTION_SECONDS_DEFAULT
        );
        assert_eq!(
            parse_query_retention_seconds("file_scan_limit=8000\nai_enabled=true\n"),
            QUERY_RETENTION_SECONDS_DEFAULT
        );
    }

    #[test]
    fn query_retention_honors_every_value_the_user_writes() {
        assert_eq!(
            parse_query_retention_seconds("query_retention_seconds=0\n"),
            0
        );
        assert_eq!(
            parse_query_retention_seconds("query_retention_seconds=3\n"),
            3
        );
        assert_eq!(
            parse_query_retention_seconds("query_retention_seconds=12\n"),
            12
        );
    }

    #[test]
    fn query_retention_normalizes_every_negative_to_never() {
        for raw in [
            "query_retention_seconds=-1\n",
            "query_retention_seconds=-2\n",
            "query_retention_seconds=-900\n",
        ] {
            assert_eq!(
                parse_query_retention_seconds(raw),
                QUERY_RETENTION_SECONDS_NEVER,
                "raw={raw:?}"
            );
        }
    }

    #[test]
    fn query_retention_rejects_unparseable_values() {
        for raw in [
            "query_retention_seconds=abc\n",
            "query_retention_seconds=1.5\n",
            "query_retention_seconds=\n",
        ] {
            assert_eq!(
                parse_query_retention_seconds(raw),
                QUERY_RETENTION_SECONDS_DEFAULT,
                "raw={raw:?}"
            );
        }
    }

    #[test]
    fn query_retention_ignores_whitespace_and_comments() {
        assert_eq!(
            parse_query_retention_seconds("  query_retention_seconds = 7   # tested value\n"),
            7
        );
        assert_eq!(
            parse_query_retention_seconds("# query_retention_seconds=9\n"),
            QUERY_RETENTION_SECONDS_DEFAULT
        );
    }

    #[test]
    fn query_retention_key_must_match_exactly() {
        assert_eq!(
            parse_query_retention_seconds("my_query_retention_seconds=9\n"),
            QUERY_RETENTION_SECONDS_DEFAULT
        );
    }

    #[test]
    fn query_retention_last_assignment_wins() {
        assert_eq!(
            parse_query_retention_seconds(
                "query_retention_seconds=-1\n\
                 query_retention_seconds=8\n"
            ),
            8
        );
        assert_eq!(
            parse_query_retention_seconds(
                "query_retention_seconds=8\n\
                 query_retention_seconds=3\n"
            ),
            3
        );
    }

    #[test]
    fn layout_defaults_to_split() {
        assert_eq!(parse_launcher_layout(""), LauncherLayout::Split);
        assert_eq!(parse_launcher_layout("layout=\n"), LauncherLayout::Split);
    }

    #[test]
    fn layout_reads_known_values_in_any_case() {
        assert_eq!(
            parse_launcher_layout("layout=compact\n"),
            LauncherLayout::Compact
        );
        assert_eq!(
            parse_launcher_layout("layout = Compact # small\n"),
            LauncherLayout::Compact
        );
        assert_eq!(
            parse_launcher_layout("layout=split\n"),
            LauncherLayout::Split
        );
    }

    #[test]
    fn unknown_layout_falls_back_to_split() {
        assert_eq!(parse_launcher_layout("layout=foo\n"), LauncherLayout::Split);
    }

    #[test]
    fn layout_key_must_match_exactly() {
        assert_eq!(
            parse_launcher_layout("ui_layout=compact\n"),
            LauncherLayout::Split
        );
    }

    #[test]
    fn reset_template_starts_from_the_engine_template() {
        assert!(
            default_config_contents().starts_with(&look_engine::config::default_config_contents())
        );
    }

    #[test]
    fn reset_template_writes_bar_slot_not_the_legacy_key() {
        use look_engine::bar_slot::{LEGACY_PLACEMENT_KEY, SLOT_KEY};
        let template = default_config_contents();

        assert!(template.contains(&format!("\n{SLOT_KEY}=")));
        assert!(!template.contains(&format!("\n{LEGACY_PLACEMENT_KEY}=")));
    }

    #[test]
    fn reset_template_hides_super_actions() {
        assert!(default_config_contents().contains("\nsuper_actions_enabled=false\n"));
    }

    #[test]
    fn reset_template_includes_translate_languages() {
        assert!(default_config_contents().contains("\ntranslate_languages=vi,en,ja\n"));
        assert!(default_config_contents().contains("\ntodo_task_limit=3\n"));
        assert!(default_config_contents().contains("\ntodo_repeat_limit=30\n"));
    }
}
