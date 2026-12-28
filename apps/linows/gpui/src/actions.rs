//! The verbs a row offers, the chords that carry them, and the Ctrl+K menu
//! that lists them. One table and one eligibility rule, read by both, so the
//! two cannot drift. Composition lives in core (`look-tools`), and the
//! wording of an action that cannot run comes back with it.
//!
//! A row a block produced also carries what the block declared: its own
//! `edit` / `terminal` / `reveal` beat the user's global tool, and its `then`
//! targets join this list. Any row at all can carry an action a `do` block
//! declared with `applies`, whatever produced the row.

use gpui::{Context, Div, FontWeight, SharedString, div, prelude::*, px};
use linows_backend::sources::{self, RowArgs};
use linows_backend::tools;

use crate::confirm::CONFIRM_FALLBACK;
use crate::launcher::Launcher;
use crate::rows::{Open, Row};
use crate::shortcuts;
use crate::theme::{self, Theme};

/// Core's action ids (`look_tools::Action::id`).
pub const EDIT: &str = "edit";
pub const TERMINAL: &str = "terminal";
pub const REVEAL: &str = "reveal";
/// `look_indexing::CandidateIdKind::PREFIX_SOURCE`: a row a block produced.
pub const SOURCE_PREFIX: &str = "src:";
/// How long an action's explanation stays up.
pub const BANNER_SECONDS: f32 = 2.4;
/// The menu's own, short ones.
pub const MENU_BANNER_SECONDS: f32 = 1.2;
pub const EMPTY: &str = "Nothing to do here";
const CANCEL: &str = "Cancel";
/// The platform's own file manager, for "Reveal in Files".
#[cfg(target_os = "linux")]
const SYSTEM_FILE_MANAGER: &str = "Files";
#[cfg(not(target_os = "linux"))]
const SYSTEM_FILE_MANAGER: &str = "Explorer";

const MENU_TOP: f32 = 84.0;
const MENU_PADDING: f32 = 6.0;
/// macOS `ActionMenu.compactWidth` and `compactInset`.
const COMPACT_W: f32 = 320.0;
const COMPACT_INSET: f32 = 10.0;
const ROW_PADDING_X: f32 = 10.0;
const ROW_PADDING_Y: f32 = 7.0;
const ROW_GAP: f32 = 16.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionId {
    Open,
    /// Windows only: elevated launch via ShellExecuteW(runas).
    RunAsAdmin,
    /// Launch the app again instead of raising its open window.
    NewInstance,
    /// Enter on a block row whose question was answered, for that row only:
    /// the selection may have moved by the time Yes lands.
    OpenConfirmed(String),
    Tool(&'static str),
    CopyPath,
    TogglePin,
    DeleteClipboard,
    /// A block's `then` target, by block id, with its name for the banner.
    Target {
        block_id: String,
        name: String,
    },
    /// A verb the connector behind the row plans: the question comes from
    /// it, so this asks rather than performs.
    Plan(String),
    /// A plan the connector made, once the user said yes.
    RunPlan {
        plan: u64,
        title: String,
    },
    Yes,
    No,
}

#[derive(Clone, Debug)]
pub struct MenuItem {
    pub id: ActionId,
    pub title: String,
    pub chord: SharedString,
    /// Asked in the menu before the action runs.
    pub confirm: Option<String>,
}

const PIN: &str = "Pin to bar";
const UNPIN: &str = "Unpin from bar";

/// Enter, which no binding carries.
const ENTER_CHORD: &str = "⏎";

/// The key an entry shows: a binding, read when the list is built so a
/// rebind shows, or a fixed glyph.
#[derive(Clone, Copy)]
enum Chord {
    Bound(&'static str),
    Fixed(&'static str),
}

impl Chord {
    fn label(self) -> SharedString {
        match self {
            Chord::Bound(id) => shortcuts::keys(id).into(),
            Chord::Fixed(glyph) => glyph.into(),
        }
    }
}

/// One catalog entry: the id, the plain wording, the wording once a tool
/// resolves ("Edit" becomes "Edit in Zed"), the chord, and the core action.
struct Entry {
    id: ActionId,
    plain: &'static str,
    named: Option<&'static str>,
    chord: Chord,
    tool: Option<&'static str>,
    /// Stands in for a declared tool where the platform always has an answer.
    fallback_tool: Option<&'static str>,
}

const CATALOG: &[Entry] = &[
    Entry {
        id: ActionId::Open,
        plain: "Open",
        named: None,
        chord: Chord::Fixed(ENTER_CHORD),
        tool: None,
        fallback_tool: None,
    },
    #[cfg(target_os = "windows")]
    Entry {
        id: ActionId::RunAsAdmin,
        plain: "Run as administrator",
        named: None,
        chord: Chord::Bound(shortcuts::RUN_AS_ADMIN),
        tool: None,
        fallback_tool: None,
    },
    Entry {
        id: ActionId::NewInstance,
        plain: "Launch new instance",
        named: None,
        chord: Chord::Bound(shortcuts::NEW_INSTANCE),
        tool: None,
        fallback_tool: None,
    },
    Entry {
        id: ActionId::Tool(EDIT),
        plain: "Edit",
        named: Some("Edit in"),
        chord: Chord::Bound(shortcuts::EDIT),
        tool: Some(EDIT),
        fallback_tool: None,
    },
    Entry {
        id: ActionId::Tool(TERMINAL),
        plain: "Open terminal here",
        named: Some("Open in"),
        chord: Chord::Bound(shortcuts::TERMINAL),
        tool: Some(TERMINAL),
        fallback_tool: None,
    },
    Entry {
        id: ActionId::Tool(REVEAL),
        plain: "Reveal",
        named: Some("Reveal in"),
        chord: Chord::Bound(shortcuts::REVEAL),
        tool: Some(REVEAL),
        fallback_tool: Some(SYSTEM_FILE_MANAGER),
    },
    Entry {
        id: ActionId::CopyPath,
        plain: "Copy path",
        named: None,
        chord: Chord::Bound(shortcuts::COPY),
        tool: None,
        fallback_tool: None,
    },
];

pub fn is_source_row(id: &str) -> bool {
    id.starts_with(SOURCE_PREFIX)
}

/// `src:<block>:<row>` and the drilled `src:<block>:|…|<row>` alike to
/// `<block>`. The one place the shell reads a candidate id, and only its
/// namespace.
pub fn block_id_of(id: &str) -> Option<&str> {
    let rest = id.strip_prefix(SOURCE_PREFIX)?;
    let separator = rest.find(':')?;
    (separator > 0).then(|| &rest[..separator])
}

/// What `runas` starts directly: programs, scripts, MMC consoles.
const ELEVATABLE_EXTENSIONS: &[&str] = &[".exe", ".bat", ".cmd", ".msc"];
/// A Start Menu shortcut, which `runas` follows to its target.
const SHORTCUT_EXTENSION: &str = ".lnk";
/// `look-cmd://program[?args]`: a classic applet the backend splits for `runas`.
const APPLET_SCHEME: &str = "look-cmd://";

/// Whether `row` can run elevated on Windows. Listed rather than excluded:
/// a Settings page, a UWP app and an internet shortcut are apps too, and
/// `runas` refuses each of them.
pub fn is_elevatable(row: &Row) -> bool {
    if !matches!(row.open, Open::Path { .. }) {
        return false;
    }
    let path = row.path.to_ascii_lowercase();
    let runnable = ELEVATABLE_EXTENSIONS.iter().any(|ext| path.ends_with(ext));
    match row.kind.as_str() {
        "app" => runnable || path.ends_with(SHORTCUT_EXTENSION) || path.starts_with(APPLET_SCHEME),
        "file" => runnable,
        _ => false,
    }
}

/// Whether `row` is an installed app that Enter would focus when it runs,
/// so launching it again means something.
pub fn launches_new_instance(row: &Row) -> bool {
    row.kind == "app" && matches!(row.open, Open::Path { .. }) && !row.declared()
}

/// Whether `action` means anything for a row of this kind. Editing and a
/// terminal are about a place you work in; an app is a thing you launch,
/// so only revealing applies to it.
pub fn applies(action: &str, kind: &str) -> bool {
    let place = kind == "file" || kind == "folder" || kind == crate::rows::KIND_ACTION;
    if action == REVEAL {
        place || kind == "app"
    } else {
        place
    }
}

/// Whether the row is something actions apply to at all.
pub fn actionable(row: &Row) -> bool {
    if row.is_hint()
        || row.kind == crate::rows::KIND_CLIPBOARD
        || row.kind == crate::rows::KIND_PROCESS
    {
        return false;
    }
    !row.path.is_empty() || is_source_row(&row.id)
}

/// The row as core needs it: its id so a block can override the chord, its
/// title and ancestors so that override expands like any other command, and
/// the search text, which is what `{query}` and `{arg}` stand for.
pub fn row_args(row: &Row, ancestors: &str, query: &str) -> RowArgs {
    RowArgs {
        candidate_id: row.id.clone(),
        row_title: row.title.clone(),
        row_path: row.path.clone(),
        query: query.to_string(),
        ancestors: ancestors.to_string(),
    }
}

/// A file row and a folder row say which they are; a block's row does not,
/// so only the filesystem knows and the backend is what asks it.
pub fn is_dir(row: &Row) -> Option<bool> {
    if row.kind == crate::rows::KIND_ACTION {
        None
    } else {
        Some(row.kind == "folder")
    }
}

/// What the Ctrl+K menu lists for a row. Blocks first: a block that
/// declared `then` targets shows those instead of the verb list; an action
/// declared for rows like this one joins at the end. Resolves the tool names
/// in one call. Blocking, so it runs on the background executor.
pub fn descriptors(
    row: &Row,
    ancestors: String,
    query: String,
    panel: Vec<MenuItem>,
) -> Vec<MenuItem> {
    let block = sources::source_block(row_args(row, &ancestors, &query));
    let describe = |targets: &[linows_backend::look_engine::sources::ThenTarget]| {
        targets
            .iter()
            .map(|target| MenuItem {
                id: if target.plans {
                    ActionId::Plan(target.id.clone())
                } else {
                    ActionId::Target {
                        block_id: target.id.clone(),
                        name: target.name.clone(),
                    }
                },
                // The ellipsis says this one lists rather than runs.
                title: if target.performs {
                    target.name.clone()
                } else {
                    format!("{}\u{2026}", target.name)
                },
                chord: SharedString::default(),
                confirm: target.confirm.clone(),
            })
            .collect::<Vec<_>>()
    };
    let targets = block
        .as_ref()
        .map(|b| describe(&b.then))
        .unwrap_or_default();
    let declared = block
        .as_ref()
        .map(|b| describe(&b.globals))
        .unwrap_or_default();
    let mut items = panel;
    if !targets.is_empty() {
        items.extend(targets);
        items.extend(declared);
        return items;
    }
    if row.path.is_empty() {
        items.extend(declared);
        return items;
    }

    let offered: Vec<&Entry> = CATALOG
        .iter()
        .filter(|entry| {
            if entry.id == ActionId::RunAsAdmin && !is_elevatable(row) {
                return false;
            }
            if entry.id == ActionId::NewInstance && !launches_new_instance(row) {
                return false;
            }
            entry.tool.is_none_or(|tool| applies(tool, &row.kind))
        })
        .collect();
    let asked: Vec<String> = offered
        .iter()
        .filter_map(|entry| entry.tool.map(str::to_string))
        .collect();
    let resolved = if asked.is_empty() {
        Vec::new()
    } else {
        tools::tool_actions(&asked, row_args(row, &ancestors, &query), is_dir(row))
    };
    let tool_name = |action: &str| {
        asked
            .iter()
            .position(|a| a == action)
            .and_then(|at| resolved.get(at))
            .and_then(|r| r.as_ref())
            .and_then(|r| r.tool.clone())
    };
    items.extend(offered.iter().map(|entry| {
        let named = entry
            .tool
            .and_then(tool_name)
            .or_else(|| entry.fallback_tool.map(str::to_string));
        let title = match (entry.named, named) {
            (Some(prefix), Some(tool)) => format!("{prefix} {tool}"),
            _ => entry.plain.to_string(),
        };
        MenuItem {
            id: entry.id.clone(),
            title,
            chord: entry.chord.label(),
            confirm: None,
        }
    }));
    if row.kind == "app" {
        items.push(MenuItem {
            id: ActionId::TogglePin,
            title: if crate::barslot::is_pinned(&row.id) {
                UNPIN
            } else {
                PIN
            }
            .into(),
            chord: SharedString::default(),
            confirm: None,
        });
    }
    items.extend(declared);
    items
}

/// A clip's delete, which the compact layout has no side panel to offer.
pub fn panel_items(on_clip: bool) -> Vec<MenuItem> {
    if !on_clip {
        return Vec::new();
    }
    vec![MenuItem {
        id: ActionId::DeleteClipboard,
        title: "Delete from history".into(),
        chord: "Ctrl+D".into(),
        confirm: None,
    }]
}

/// The menu while it is up: its rows, the one the keys are on, and the
/// action waiting on a yes while it asks.
pub struct Menu {
    pub items: Vec<MenuItem>,
    pub focused: usize,
    pub pending: Option<ActionId>,
}

impl Menu {
    pub fn new(items: Vec<MenuItem>) -> Self {
        Self {
            items,
            focused: 0,
            pending: None,
        }
    }

    /// Swap to the question: picking it is the only yes, and focus starts on
    /// Cancel so a destructive action costs one more press than a double
    /// Enter.
    pub fn ask(&mut self, question: Option<String>, action: ActionId) {
        self.items = vec![
            MenuItem {
                id: ActionId::Yes,
                title: question.unwrap_or_else(|| CONFIRM_FALLBACK.to_string()),
                chord: SharedString::default(),
                confirm: None,
            },
            MenuItem {
                id: ActionId::No,
                title: CANCEL.into(),
                chord: SharedString::default(),
                confirm: None,
            },
        ];
        self.focused = 1;
        self.pending = Some(action);
    }

    /// The question a connector computed. Starts on Yes, since it names what
    /// will happen where a declared `confirm` string cannot.
    pub fn ask_planned(&mut self, question: String, action: ActionId) {
        self.ask(Some(question), action);
        self.focused = 0;
    }

    /// Wraps at both ends, so holding one direction cycles.
    pub fn move_by(&mut self, delta: isize) {
        let count = self.items.len() as isize;
        if count > 0 {
            self.focused = (self.focused as isize + delta).rem_euclid(count) as usize;
        }
    }

    /// The popover: over the preview column in the split layout; in the
    /// compact one, over the list, centred on its right edge and opaque so
    /// the rows under it do not read through.
    pub fn render(&self, split: bool, th: &Theme, cx: &mut Context<Launcher>) -> Div {
        let rows = self.items.iter().enumerate().map(|(i, item)| {
            let focused = i == self.focused;
            div()
                .id(("action", i))
                .px(px(ROW_PADDING_X))
                .py(px(ROW_PADDING_Y))
                .rounded(px(th.chip_radius()))
                .when(focused, |el| el.bg(th.selection_fill))
                .hover(|s| s.bg(th.selection_fill))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.activate_menu_item(i, cx)))
                .flex()
                .items_center()
                .gap(px(ROW_GAP))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(th.font_size - 1.0))
                        .when(focused, |el| el.font_weight(FontWeight::SEMIBOLD))
                        .truncate()
                        .child(item.title.clone()),
                )
                .when(!item.chord.is_empty(), |el| {
                    el.child(
                        div()
                            .text_size(px(th.font_size - 3.0))
                            .text_color(th.text_muted)
                            .child(item.chord.clone()),
                    )
                })
        });
        let menu = div()
            .p(px(MENU_PADDING))
            .rounded(px(th.control_radius()))
            .border(px(th.border_thickness))
            .border_color(th.border)
            .shadow(th.card_shadow())
            .flex()
            .flex_col()
            .children(rows);
        if !split {
            return div()
                .absolute()
                .inset_0()
                .pr(px(COMPACT_INSET))
                .flex()
                .items_center()
                .justify_end()
                .child(menu.w(px(COMPACT_W)).bg(theme::opaque(th.card_face())));
        }
        let column_w = (theme::window_w() - 2.0 * theme::CONTENT_PADDING - th.inner_gap) / 2.0;
        menu.absolute()
            .top(px(MENU_TOP))
            .right(px(theme::CONTENT_PADDING))
            .w(px(column_w - 2.0 * theme::CONTENT_PADDING))
            .bg(th.card_face())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_ids_come_out_of_source_rows() {
        assert_eq!(block_id_of("src:branches:main"), Some("branches"));
        assert_eq!(block_id_of("src:branches:|a|main"), Some("branches"));
        assert_eq!(block_id_of("app:/x.desktop"), None);
        assert_eq!(block_id_of("src::x"), None);
    }

    fn row(kind: &str, path: &str) -> Row {
        Row::from_engine(linows_backend::search::SearchResult {
            id: format!("{kind}:{path}"),
            kind: kind.into(),
            title: path.into(),
            subtitle: None,
            path: path.into(),
            score: 0,
            icon: None,
            last_used_at_unix_s: None,
        })
    }

    #[test]
    fn only_app_rows_launch_a_new_instance() {
        assert!(launches_new_instance(&row("app", "C:/Programs/Code.lnk")));
        assert!(launches_new_instance(&row(
            "app",
            "shell:AppsFolder\\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"
        )));
        assert!(launches_new_instance(&row(
            "app",
            "/usr/share/applications/firefox.desktop"
        )));
        assert!(!launches_new_instance(&row("file", "C:/tools/Build.CMD")));
        assert!(!launches_new_instance(&row("folder", "C:/tools")));
        assert!(!launches_new_instance(&Row::url(
            "https://example.com",
            "Open in browser",
            0,
        )));
        assert!(!launches_new_instance(&Row::command_hint(
            "sys",
            "System commands",
            crate::glyphs::ZAP,
            0,
        )));
        let mut declared = row("app", "C:/Programs/Code.lnk");
        declared.id = "src:custom:code".into();
        assert!(!launches_new_instance(&declared));
    }

    #[test]
    fn only_programs_scripts_and_applets_run_elevated() {
        assert!(is_elevatable(&row("app", "C:/Programs/Code.lnk")));
        assert!(is_elevatable(&row("app", "C:/Windows/regedit.exe")));
        assert!(is_elevatable(&row("app", "look-cmd://devmgmt.msc")));
        assert!(is_elevatable(&row(
            "app",
            "look-cmd://rundll32.exe?sysdm.cpl,EditEnvironmentVariables"
        )));
        assert!(is_elevatable(&row("file", "C:/tools/Build.CMD")));
        assert!(!is_elevatable(&row("app", "ms-settings:display")));
        assert!(!is_elevatable(&row(
            "app",
            "shell:AppsFolder\\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"
        )));
        assert!(!is_elevatable(&row("app", "C:/Programs/Game.url")));
        assert!(!is_elevatable(&row("file", "C:/tools/deploy.ps1")));
        assert!(!is_elevatable(&row("file", "C:/notes/readme.txt")));
        assert!(!is_elevatable(&row("folder", "C:/tools")));
    }

    #[test]
    fn apps_only_reveal() {
        assert!(applies(REVEAL, "app"));
        assert!(!applies(EDIT, "app"));
        assert!(applies(EDIT, "folder"));
        assert!(applies(TERMINAL, "action"));
    }

    #[test]
    fn the_question_starts_on_cancel() {
        let mut menu = Menu::new(Vec::new());
        menu.ask(
            Some("Delete main?".into()),
            ActionId::Target {
                block_id: "b".into(),
                name: "Drop".into(),
            },
        );
        assert_eq!(menu.focused, 1);
        assert_eq!(menu.items[0].id, ActionId::Yes);
        menu.move_by(1);
        assert_eq!(menu.focused, 0);
    }

    #[test]
    fn a_planned_question_starts_on_yes() {
        let mut menu = Menu::new(Vec::new());
        menu.ask_planned(
            "Archive: 3 issues".into(),
            ActionId::RunPlan {
                plan: 7,
                title: "Archive".into(),
            },
        );
        assert_eq!(menu.focused, 0);
        assert_eq!(menu.items[0].title, "Archive: 3 issues");
        assert!(matches!(
            menu.pending,
            Some(ActionId::RunPlan { plan: 7, .. })
        ));
    }
}
