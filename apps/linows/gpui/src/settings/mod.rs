//! Ctrl+, : the settings screen, run the way the macOS ThemeStore runs:
//! every control edits a working copy that the theme follows at once, Save
//! Config writes the lot to the file in one go, Esc discards.

mod advanced;
mod browse;
mod extend;
mod shortcuts;

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, Entity, FocusHandle, FontWeight, Pixels, Point, ScrollHandle,
    SharedString, deferred, div, px, relative,
};
use linows_backend::config::{self, ConfigUpdate, LauncherLayout};
use linows_backend::look_engine::bar_slot::{self, BarSlot};
use linows_backend::platform::{self, CandidateDrive};
use linows_backend::{autostart, cli_path, files, hotkey};

use crate::bg;
use crate::bindings;
use crate::blocks;
use crate::commands::KeyOutcome;
use crate::controls::{self, Option_, Range, SliderEvent, SliderPhase};
use crate::fonts;
use crate::launcher::Launcher;
use crate::launchpad::Tone;
use crate::search::{Changed, SearchInput, input_for, search_field};
use crate::theme::{self, Theme};
use crate::update::Update;

const SAVE: &str = "Save Config";
const SAVED: &str = "Saved";
const SAVE_FAILED: &str = "Save failed";
const SAVE_BLOCKED_OPACITY: f32 = 0.45;
const SAVE_MESSAGE_MS: u64 = 1600;
const SAVE_FAILED_BANNER_SECS: f32 = 4.0;
pub const RELOADED: &str = "Config reloaded from file";
pub const RELOADED_SECS: f32 = 1.2;

const HEADER_PADDING_X: f32 = 14.0;
const HEADER_PADDING_Y: f32 = 10.0;
const HEADER_GAP: f32 = 10.0;
const PILL_PADDING_X: f32 = 10.0;
const PILL_PADDING_Y: f32 = 3.0;
const TABS_GAP: f32 = 4.0;
const TABS_PADDING_BOTTOM: f32 = 6.0;
/// The floating Save button's distance from the card's bottom right corner.
const SAVE_FLOAT_INSET: f32 = 10.0;
/// What the body keeps free under its last row for the floating button.
const SAVE_FLOAT_CLEARANCE: f32 = 36.0;
const TAB_PADDING_Y: f32 = 7.0;
const BODY_PADDING_BOTTOM: f32 = 14.0;
const SWITCHES_GAP: f32 = 30.0;
const SWITCH_LABEL_GAP: f32 = 10.0;
const FONT_BOX_W: f32 = 200.0;
const FONT_PLACEHOLDER: &str = "Installed font name";
const SUGGESTIONS_MAX: usize = 8;
const SUGGESTION_PADDING_X: f32 = 10.0;
const SUGGESTION_PADDING_Y: f32 = 5.0;
const SUGGESTIONS_GAP: f32 = 4.0;
const SUGGESTIONS_PADDING: f32 = 4.0;

const THEME_KEY: &str = "ui_theme";
const SURFACE_KEY: &str = "ui_surface";
const LIQUID: &str = "liquid";
const LAYOUT_KEY: &str = "layout";
const FONT_NAME_KEY: &str = "ui_font_name";
const BLUR_STYLE_KEY: &str = "ui_blur_style";
const BLUR_OPACITY_KEY: &str = "ui_blur_opacity";
const SETTINGS_BLUR_KEY: &str = "settings_blur_multiplier";
const SETTINGS_BLUR_DEFAULT: f32 = 1.0;

const THEMES: &[Option_] = &[
    ("catppuccin", "Catppuccin"),
    ("tokyo-night", "Tokyo Night"),
    ("rose-pine", "Rose Pine"),
    ("gruvbox", "Gruvbox"),
    ("dracula", "Dracula"),
    ("kanagawa", "Kanagawa"),
    ("kindle", "Kindle"),
    (LIQUID, "Liquid"),
    (theme::CUSTOM_THEME, "Custom"),
];
const LAUNCHER_SECTION: &str = "Launcher";
const THEME_LABEL: &str = "Theme";
const BAR_SLOT_LABEL: &str = "Search Bar";
const BAR_SLOTS: &[Option_] = &[
    (BarSlot::Running.as_str(), "Running Apps"),
    (BarSlot::Pinned.as_str(), PINNED_LABEL),
    (BarSlot::Todo.as_str(), "Today's Task"),
    (BarSlot::Script.as_str(), "Script"),
    (BarSlot::None.as_str(), "Nothing"),
];
const PINNED_LABEL: &str = "Pinned Apps";
const PINNED_EMPTY: &str = "Pin an app from its row's actions menu";
const PINNED_MISSING: &str = "missing";
const PINNED_GAP: f32 = 6.0;
const BAR_SCRIPT_LABEL: &str = "Bar Script";
const BAR_SCRIPT_UNSET: &str =
    "Set bar_script in .look/config to a command or the path of a script, then reload the config";
const BAR_SCRIPT_COMMAND_MAX_W: f32 = 320.0;
const BAR_SCRIPT_PENDING: &str = "Runs when the launcher opens";
const BAR_SCRIPT_SILENT: &str = "Printed nothing";
const BAR_SCRIPT_COPIED: &str = "Script output copied";
const SESSION_LAYOUT_HINT: &str = "Ringed: this session only (Ctrl+Shift+C)";
const LAYOUTS: &[Option_] = &[("split", "Split"), ("compact", "Compact")];
/// The core's `SNOW_AMOUNTS`, as the config spells them.
const SNOW_AMOUNTS: &[Option_] = &[
    ("1", "Snow 1x"),
    ("1.25", "Snow 1.25x"),
    ("1.5", "Snow 1.5x"),
    ("2", "Snow 2x"),
];

#[cfg(target_os = "linux")]
const BLUR_STYLES: &[Option_] = &[
    ("high_contrast", "High Contrast"),
    ("balanced", "Balanced"),
    ("soft", "Soft"),
];
#[cfg(target_os = "linux")]
const BLUR_STYLE_HINTS: [&str; 3] = [
    "Darkest and most readable",
    "Default translucency",
    "Lightest, most transparent",
];
#[cfg(not(target_os = "linux"))]
const BLUR_STYLES: &[Option_] = &[
    ("high_contrast", "Mica"),
    ("balanced", "Acrylic"),
    ("soft", "Acrylic (Soft)"),
];
#[cfg(not(target_os = "linux"))]
const BLUR_STYLE_HINTS: [&str; 3] = [
    "Windows 11 native blur",
    "Translucent with blur",
    "Lightest acrylic",
];
/// The blur opacity each style brings along.
const BLUR_STYLE_OPACITY: [f32; 3] = [0.95, 0.8, 0.6];
const BLUR_STYLE_DEFAULT: usize = 0;

/// A switch's config spelling.
pub(super) struct Switch {
    pub id: &'static str,
    pub key: &'static str,
    pub label: &'static str,
    pub on: &'static str,
    pub off: &'static str,
    pub default_on: bool,
}

const SUPER_ACTIONS: Switch = Switch {
    id: "settings-launchpad",
    key: "super_actions_enabled",
    label: "Super Actions",
    on: "true",
    off: "false",
    default_on: false,
};
const ROW_DIGITS: Switch = Switch {
    id: "settings-row-digits",
    key: theme::ROW_DIGITS_KEY,
    label: "Row Digits",
    on: "true",
    off: "false",
    default_on: true,
};
/// Saved only: the motion pass (M7) reads it.
const ANIMATIONS: Switch = Switch {
    id: "settings-animations",
    key: "animations_enabled",
    label: "Animations",
    on: "true",
    off: "false",
    default_on: true,
};
const CHRISTMAS: Switch = Switch {
    id: "settings-christmas",
    key: "christmas_decorations",
    label: "Christmas",
    on: "true",
    off: "false",
    default_on: false,
};

/// Where a slider's value comes from when the config has none: a preset
/// colour channel, a preset opacity, or the spec's default.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Slot {
    Plain,
    Tint(usize),
    Font(usize),
    Border(usize),
    TintOpacity,
    FontOpacity,
    BorderOpacity,
}

impl Slot {
    fn is_colour(self) -> bool {
        matches!(self, Slot::Tint(_) | Slot::Font(_) | Slot::Border(_))
    }
}

pub(super) struct Slider {
    pub key: &'static str,
    pub label: &'static str,
    pub range: Range,
    pub default: f32,
    pub slot: Slot,
    pub decimals: usize,
}

const UNIT: Range = Range {
    min: 0.0,
    max: 1.0,
    step: 0.01,
};

pub(super) const fn unit(
    key: &'static str,
    label: &'static str,
    default: f32,
    slot: Slot,
) -> Slider {
    Slider {
        key,
        label,
        range: UNIT,
        default,
        slot,
        decimals: 2,
    }
}

static INNER_GAP: Slider = Slider {
    key: "inner_gap",
    label: "Inner Gap",
    range: Range {
        min: 0.0,
        max: 24.0,
        step: 1.0,
    },
    default: theme::DEFAULT_INNER_GAP,
    slot: Slot::Plain,
    decimals: 0,
};
static CORNER_RADIUS: Slider = Slider {
    key: "ui_surface_radius",
    label: "Corner Radius",
    range: Range {
        min: 0.0,
        max: 2.5,
        step: 0.1,
    },
    default: theme::DEFAULT_RADIUS_SCALE,
    slot: Slot::Plain,
    decimals: 2,
};
static TINT: [Slider; 4] = [
    unit("ui_tint_red", "Red", 0.0, Slot::Tint(0)),
    unit("ui_tint_green", "Green", 0.0, Slot::Tint(1)),
    unit("ui_tint_blue", "Blue", 0.0, Slot::Tint(2)),
    unit(
        "ui_tint_opacity",
        "Tint Opacity",
        theme::DEFAULT_TINT_OPACITY,
        Slot::TintOpacity,
    ),
];
static BLUR_OPACITY: Slider = unit(BLUR_OPACITY_KEY, "Blur Opacity", 0.95, Slot::Plain);
static SETTINGS_BLUR: Slider = Slider {
    key: SETTINGS_BLUR_KEY,
    label: "Settings Blur",
    range: Range {
        min: 0.4,
        max: 1.0,
        step: 0.01,
    },
    default: SETTINGS_BLUR_DEFAULT,
    slot: Slot::Plain,
    decimals: 2,
};
static FONT_SIZE: Slider = Slider {
    key: "ui_font_size",
    label: "Font Size",
    range: Range {
        min: 10.0,
        max: 28.0,
        step: 1.0,
    },
    default: theme::FONT_SIZE_DEFAULT,
    slot: Slot::Plain,
    decimals: 0,
};
static ROW_WEIGHT: Slider = Slider {
    key: theme::ROW_WEIGHT_KEY,
    label: "Row Weight",
    range: Range {
        min: 300.0,
        max: 700.0,
        step: 100.0,
    },
    default: theme::ROW_WEIGHT_DEFAULT,
    slot: Slot::Plain,
    decimals: 0,
};
static FONT: [Slider; 4] = [
    unit("ui_font_red", "Text Red", 0.0, Slot::Font(0)),
    unit("ui_font_green", "Text Green", 0.0, Slot::Font(1)),
    unit("ui_font_blue", "Text Blue", 0.0, Slot::Font(2)),
    unit(
        "ui_font_opacity",
        "Text Opacity",
        theme::DEFAULT_FONT_OPACITY,
        Slot::FontOpacity,
    ),
];
static BORDER_THICKNESS: Slider = Slider {
    key: "ui_border_thickness",
    label: "Border Thick",
    range: Range {
        min: 0.0,
        max: 6.0,
        step: 0.5,
    },
    default: theme::DEFAULT_BORDER_THICKNESS,
    slot: Slot::Plain,
    decimals: 2,
};
static BORDER: [Slider; 4] = [
    unit("ui_border_red", "Border Red", 0.0, Slot::Border(0)),
    unit("ui_border_green", "Border Green", 0.0, Slot::Border(1)),
    unit("ui_border_blue", "Border Blue", 0.0, Slot::Border(2)),
    unit(
        "ui_border_opacity",
        "Border Opacity",
        theme::DEFAULT_BORDER_OPACITY,
        Slot::BorderOpacity,
    ),
];

/// Every slider, for Save Config and the custom flip.
static SLIDERS: [&Slider; 19] = [
    &INNER_GAP,
    &CORNER_RADIUS,
    &TINT[0],
    &TINT[1],
    &TINT[2],
    &TINT[3],
    &BLUR_OPACITY,
    &SETTINGS_BLUR,
    &FONT_SIZE,
    &ROW_WEIGHT,
    &FONT[0],
    &FONT[1],
    &FONT[2],
    &FONT[3],
    &BORDER_THICKNESS,
    &BORDER[0],
    &BORDER[1],
    &BORDER[2],
    &BORDER[3],
];

/// The keys this screen owns besides the sliders'.
const KEYS: [&str; 11] = [
    THEME_KEY,
    SURFACE_KEY,
    LAYOUT_KEY,
    FONT_NAME_KEY,
    BLUR_STYLE_KEY,
    bar_slot::SLOT_KEY,
    SUPER_ACTIONS.key,
    ROW_DIGITS.key,
    ANIMATIONS.key,
    CHRISTMAS.key,
    theme::SNOW_AMOUNT_KEY,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Appearance,
    Advanced,
    Shortcuts,
    Extend,
}

impl Tab {
    const ALL: [Tab; 4] = [Tab::Appearance, Tab::Advanced, Tab::Shortcuts, Tab::Extend];

    fn label(self) -> &'static str {
        match self {
            Tab::Appearance => "Appearance",
            Tab::Advanced => "Advanced",
            Tab::Shortcuts => "Shortcuts",
            Tab::Extend => "Extend",
        }
    }

    /// The footer line; Appearance and Extend have none, as on macOS.
    fn hint(self) -> Option<SharedString> {
        match self {
            Tab::Appearance | Tab::Extend => None,
            Tab::Advanced => Some(
                format!(
                    "Save Config applies changes immediately. {} is only needed after editing .look/config manually.",
                    crate::shortcuts::keys(crate::shortcuts::RELOAD_CONFIG)
                )
                .into(),
            ),
            Tab::Shortcuts => Some(Settings::tips()),
        }
    }

    fn step(self, back: bool) -> Tab {
        let at = Tab::ALL.iter().position(|t| *t == self).unwrap_or(0);
        let n = Tab::ALL.len();
        Tab::ALL[if back { (at + n - 1) % n } else { (at + 1) % n }]
    }
}

/// Which box is open, and what Enter does with it.
#[derive(Clone, Copy)]
pub(super) enum FieldKind {
    Font,
    Number(&'static advanced::Number),
    WebSearch,
    /// Filters as typed, so Enter only closes the box.
    ShortcutSearch,
    LookbookFilter,
    /// A `[[setup]]` field in the install sheet: the file's and the
    /// field's places in it.
    Setup {
        file: usize,
        field: usize,
    },
}

/// A box while it edits.
pub(super) struct Field {
    pub input: Entity<SearchInput>,
    /// The suggestion the arrows landed on.
    pub highlighted: Option<usize>,
    pub kind: FieldKind,
}

struct SaveMessage {
    text: &'static str,
    ok: bool,
}

/// The screen as a hide leaves it, so the next open lands back on it: the
/// working copy, the tab and how far it is scrolled.
pub struct Kept {
    tab: Tab,
    scroll: Point<Pixels>,
    shortcuts_view: shortcuts::View,
    entries: HashMap<String, String>,
    /// False while the file is still being read: the resume reads it again
    /// rather than save an empty copy over it.
    loaded: bool,
    edited: HashSet<String>,
    pending: HashMap<&'static str, String>,
    browse: browse::Browse,
}

impl Kept {
    /// The file changed behind the screen's back: the resume reads it
    /// again, and edits do not carry across an explicit reload.
    pub fn forget_entries(&mut self) {
        self.loaded = false;
        self.edited.clear();
    }
}

pub struct Settings {
    pub tab: Tab,
    /// The config as this screen last read it, with its own changes on top.
    entries: HashMap<String, String>,
    /// Whether `entries` has been read from the file since the last request.
    loaded: bool,
    /// Keys changed while that read was in flight, laid back over it when
    /// it lands.
    edited: HashSet<String>,
    fonts: Vec<String>,
    /// Windows: the fixed drives that are not the system's.
    drives: Vec<CandidateDrive>,
    recorder: shortcuts::Recorder,
    /// Topic, search and folded groups on the Shortcuts tab.
    shortcuts_view: shortcuts::View,
    field: Option<Field>,
    /// The open dropdown's key.
    select: Option<&'static str>,
    /// The slider under the pointer's drag.
    drag: Option<&'static str>,
    scroll: ScrollHandle,
    /// Holds the keys while no box edits, so a stray keystroke cannot reach
    /// the hidden search field.
    focus: FocusHandle,
    save_message: Option<SaveMessage>,
    save_seq: u64,
    /// Why the last extra scan dir was refused, under that list until the
    /// next add or remove, as macOS's `extraScanDirectoryMessage`.
    extra_dir_message: Option<String>,
    extend: extend::Extend,
    browse: browse::Browse,
}

impl Settings {
    pub fn new(cx: &mut Context<Launcher>) -> Self {
        Self {
            tab: Tab::default(),
            entries: HashMap::new(),
            loaded: false,
            edited: HashSet::new(),
            fonts: Vec::new(),
            drives: Vec::new(),
            recorder: shortcuts::Recorder::default(),
            shortcuts_view: shortcuts::View::default(),
            field: None,
            select: None,
            drag: None,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            save_message: None,
            save_seq: 0,
            extra_dir_message: None,
            extend: extend::Extend::default(),
            browse: browse::Browse::default(),
        }
    }

    pub fn enter(&mut self, cx: &mut Context<Launcher>) {
        self.tab = Tab::default();
        self.shortcuts_view = shortcuts::View::default();
        self.extend.forget();
        self.browse.forget();
        self.scroll.set_offset(Default::default());
        self.edited.clear();
        self.load(true, cx);
        // A pick Esc left unsaved is still on the bar: Save Config keeps it.
        if let Some(slot) = crate::barslot::session_slot() {
            self.set(bar_slot::SLOT_KEY, slot.as_str());
        }
        self.fetch_fonts(cx);
    }

    /// The Extend tab reads what is installed whenever it comes into view
    /// or the sources reload, so a fixed problem leaves the screen.
    pub fn read_extend(&mut self, cx: &mut Context<Launcher>) {
        if self.tab == Tab::Extend {
            self.extend.read(cx);
            self.browse.read(cx);
        }
    }

    pub fn kept(&self) -> Kept {
        Kept {
            tab: self.tab,
            scroll: self.scroll.offset(),
            shortcuts_view: self.shortcuts_view.clone(),
            entries: self.entries.clone(),
            loaded: self.loaded,
            edited: self.edited.clone(),
            pending: self.recorder.pending(),
            browse: self.browse.clone(),
        }
    }

    /// Back where a hide left it, the working copy standing in for the file
    /// when it had been read; otherwise the read runs again.
    pub fn resume(&mut self, kept: Kept, cx: &mut Context<Launcher>) {
        self.tab = kept.tab;
        self.scroll.set_offset(kept.scroll);
        self.shortcuts_view = kept.shortcuts_view;
        self.recorder.resume(kept.pending);
        self.entries = kept.entries;
        self.edited = kept.edited;
        self.loaded = kept.loaded;
        self.browse = kept.browse;
        self.browse.resume(cx);
        if kept.loaded {
            self.load(false, cx);
            self.apply(cx);
        } else {
            self.load(true, cx);
        }
        self.fetch_fonts(cx);
        self.read_extend(cx);
    }

    fn fetch_fonts(&mut self, cx: &mut Context<Launcher>) {
        if self.fonts.is_empty() {
            bg::fetch(cx, files::list_fonts, |this, fonts, _| {
                this.settings.fonts = fonts;
            });
        }
    }

    /// Every way onto another tab, key or click. The sheet is drawn on
    /// Extend only; left open it would still take Enter and Escape from
    /// elsewhere.
    fn switch_tab(&mut self, tab: Tab, cx: &mut Context<Launcher>) {
        if self.sheet_open() {
            self.close_sheet(cx);
        }
        self.leave();
        self.tab = tab;
        self.scroll.set_offset(Default::default());
        self.read_extend(cx);
        cx.notify();
    }

    pub fn leave(&mut self) {
        self.field = None;
        self.select = None;
        self.drag = None;
        self.extra_dir_message = None;
        self.recorder.discard();
    }

    /// Start from the config as last loaded: on open, and on Ctrl+Shift+;
    /// while open, which loads it first. The OS owns autostart and PATH, so
    /// their switches read the OS, not the file, and the drives come along
    /// on Windows.
    pub fn reload(&mut self, cx: &mut Context<Launcher>) {
        self.edited.clear();
        self.load(true, cx);
        self.read_extend(cx);
    }

    /// `read` takes the entries from the file; a resume keeps its own, and
    /// a change made meanwhile must not be overwritten when the rest lands.
    fn load(&mut self, read: bool, cx: &mut Context<Launcher>) {
        if read {
            self.loaded = false;
        }
        bg::fetch(
            cx,
            move || {
                (
                    read.then(Self::read_entries),
                    platform::list_candidate_drives(),
                    hotkey::launcher_hotkey_state(),
                )
            },
            |this, (entries, drives, hotkey), cx| {
                if let Some(entries) = entries {
                    this.settings.land(entries, cx);
                }
                this.settings.drives = drives;
                this.settings.recorder.state = Some(hotkey);
                this.settings.recorder.refresh();
            },
        );
    }

    /// The read in, under whatever was changed while it ran.
    fn land(&mut self, read: HashMap<String, String>, cx: &mut Context<Launcher>) {
        let edited = std::mem::take(&mut self.edited);
        let interim = std::mem::replace(&mut self.entries, read);
        self.loaded = true;
        if edited.is_empty() {
            return;
        }
        for key in edited {
            match interim.get(&key) {
                Some(value) => self.entries.insert(key, value.clone()),
                None => self.entries.remove(&key),
            };
        }
        self.apply(cx);
    }

    fn read_entries() -> HashMap<String, String> {
        let mut entries = (*theme::entries()).clone();
        let flag = |on: bool| if on { "true" } else { "false" }.to_string();
        entries.insert(
            advanced::LAUNCH_AT_LOGIN.key.to_string(),
            flag(autostart::get_autostart()),
        );
        if cfg!(windows) {
            entries.insert(
                advanced::ADD_TO_PATH.key.to_string(),
                flag(cli_path::get_cli_path()),
            );
        }
        entries
    }

    pub fn hint(&self) -> Option<SharedString> {
        self.tab.hint()
    }

    pub fn is_recording(&self) -> bool {
        self.recorder.listening.is_some()
    }

    pub fn editing_field(&self) -> Option<Entity<SearchInput>> {
        self.field.as_ref().map(|f| f.input.clone())
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// `settings_blur_multiplier`: the tint alpha's share while this screen
    /// is up.
    pub fn tint_share(&self) -> f32 {
        self.number(SETTINGS_BLUR_KEY, SETTINGS_BLUR_DEFAULT)
    }

    pub fn handle_key(&mut self, ks: &gpui::Keystroke, cx: &mut Context<Launcher>) -> KeyOutcome {
        let shift = ks.modifiers.shift;
        if self.recorder.listening.is_some() {
            return self.record_key(ks, cx);
        }
        if self.select.is_some() {
            if ks.key == "escape" {
                self.select = None;
                cx.notify();
            }
            return KeyOutcome::Consumed;
        }
        if let Some(kind) = self.field.as_ref().map(|f| f.kind) {
            return match (kind, ks.key.as_str()) {
                (_, "escape")
                | (FieldKind::ShortcutSearch | FieldKind::LookbookFilter, "enter") => {
                    self.field = None;
                    cx.notify();
                    KeyOutcome::Consumed
                }
                (FieldKind::Number(spec), "enter" | "tab") => self.commit_number(spec, cx),
                (FieldKind::WebSearch, "enter" | "tab") => self.commit_web_search(cx),
                (FieldKind::Setup { file, field }, "enter" | "tab") => {
                    self.commit_setup(file, field, cx);
                    KeyOutcome::Consumed
                }
                (FieldKind::Font, "enter") => {
                    self.commit_font(cx);
                    KeyOutcome::Consumed
                }
                (FieldKind::Font, "down") => self.move_highlight(1, cx),
                (FieldKind::Font, "up") => self.move_highlight(-1, cx),
                _ => KeyOutcome::Pass,
            };
        }
        match ks.key.as_str() {
            // The sheet owns Escape and Enter while it is up.
            "escape" if self.sheet_open() => {
                self.close_sheet(cx);
                KeyOutcome::Consumed
            }
            "enter" if self.sheet_open() => {
                self.browse.install(cx);
                KeyOutcome::Consumed
            }
            "escape" => KeyOutcome::Exit,
            "tab" => {
                self.switch_tab(self.tab.step(shift), cx);
                KeyOutcome::Consumed
            }
            _ => KeyOutcome::Consumed,
        }
    }

    // --- Values ------------------------------------------------------------------

    fn get(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(String::as_str)
    }

    fn number(&self, key: &str, fallback: f32) -> f32 {
        self.get(key)
            .and_then(|v| v.parse().ok())
            .unwrap_or(fallback)
    }

    fn theme_id(&self) -> &str {
        self.get(THEME_KEY).unwrap_or(theme::DEFAULT_THEME)
    }

    fn is_on(&self, sw: &Switch) -> bool {
        match self.get(sw.key) {
            Some(v) if v == sw.on => true,
            Some(v) if v == sw.off => false,
            _ => sw.default_on,
        }
    }

    /// The key, else what the named preset gives that slot.
    fn slider_value(&self, spec: &Slider) -> f32 {
        let preset = theme::preset_colours(self.theme_id());
        let fallback = match spec.slot {
            Slot::Tint(i) => preset.tint[i],
            Slot::Font(i) => preset.font[i],
            Slot::Border(i) => preset.border[i],
            Slot::TintOpacity => preset.opacities.map_or(spec.default, |o| o[0]),
            Slot::FontOpacity => preset.opacities.map_or(spec.default, |o| o[1]),
            Slot::BorderOpacity => preset.opacities.map_or(spec.default, |o| o[2]),
            Slot::Plain => spec.default,
        };
        self.number(spec.key, fallback)
    }

    fn blur_style(&self) -> usize {
        self.get(BLUR_STYLE_KEY)
            .and_then(|v| BLUR_STYLES.iter().position(|(value, _)| *value == v))
            .unwrap_or(BLUR_STYLE_DEFAULT)
    }

    fn font_name(&self) -> &str {
        self.get(FONT_NAME_KEY).unwrap_or(theme::SYSTEM_FONT)
    }

    // --- Changes -----------------------------------------------------------------
    //
    // Every control edits the working copy and the theme follows it on the
    // same frame; nothing touches the file until Save Config, as the macOS
    // ThemeStore keeps its settings in memory and writes the file on that
    // button alone.

    /// Set a key on the working copy; empty unsets it.
    fn set(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        if !self.loaded {
            self.edited.insert(key.to_string());
        }
        if value.is_empty() {
            self.entries.remove(key);
        } else {
            self.entries.insert(key.to_string(), value);
        }
    }

    /// The theme every render reads follows the working copy.
    fn apply(&self, cx: &mut Context<Launcher>) {
        let th = Theme::from_entries(&self.entries);
        fonts::ensure_family(cx, &th.font_family);
        theme::install(th);
        cx.notify();
    }

    fn flip(&mut self, sw: &Switch, cx: &mut Context<Launcher>) {
        let on = !self.is_on(sw);
        self.set(sw.key, if on { sw.on } else { sw.off });
        self.apply(cx);
    }

    /// A preset copies its triplets into the keys and keeps its name, so the
    /// sliders tune it from there under its own palette. Custom keeps what
    /// is on screen and drops the name; the palette then derives from the
    /// user's colours.
    fn pick_theme(&mut self, id: &str, cx: &mut Context<Launcher>) {
        self.select = None;
        let colours = theme::preset_colours(id);
        if id == theme::CUSTOM_THEME {
            for spec in SLIDERS.iter().filter(|s| s.slot.is_colour()) {
                let value = self.slider_value(spec);
                self.set(spec.key, format_value(value, spec.decimals));
            }
        } else {
            for (sliders, triplet) in [
                (&TINT, colours.tint),
                (&FONT, colours.font),
                (&BORDER, colours.border),
            ] {
                for (spec, value) in sliders.iter().zip(triplet) {
                    self.set(spec.key, format_value(value, spec.decimals));
                }
            }
            // A preset whose transparency is its look overwrites the user's.
            if let Some(opacities) = colours.opacities {
                for (spec, value) in [&TINT[3], &FONT[3], &BORDER[3]].into_iter().zip(opacities) {
                    self.set(spec.key, format_value(value, spec.decimals));
                }
            }
        }
        self.set(THEME_KEY, id);
        self.set(SURFACE_KEY, if id == LIQUID { LIQUID } else { "" });
        self.apply(cx);
    }

    fn slide(&mut self, spec: &'static Slider, event: &SliderEvent, cx: &mut Context<Launcher>) {
        // A release over a track that was never pressed is someone else's.
        if event.phase != SliderPhase::Start && self.drag != Some(spec.key) {
            return;
        }
        self.set(spec.key, format_value(event.value, spec.decimals));
        self.drag = match event.phase {
            SliderPhase::Start | SliderPhase::Move => Some(spec.key),
            SliderPhase::End => None,
        };
        self.apply(cx);
    }

    fn pick_snow_amount(&mut self, amount: &str, cx: &mut Context<Launcher>) {
        self.select = None;
        self.set(theme::SNOW_AMOUNT_KEY, amount);
        self.apply(cx);
    }

    fn pick_layout(&mut self, layout: &str, cx: &mut Context<Launcher>) {
        theme::clear_session_layout();
        self.set(LAYOUT_KEY, layout);
        self.apply(cx);
    }

    fn pick_blur_style(&mut self, style: &str, cx: &mut Context<Launcher>) {
        self.select = None;
        let at = BLUR_STYLES
            .iter()
            .position(|(value, _)| *value == style)
            .unwrap_or(BLUR_STYLE_DEFAULT);
        self.set(BLUR_STYLE_KEY, style);
        self.set(
            BLUR_OPACITY_KEY,
            format_value(BLUR_STYLE_OPACITY[at], BLUR_OPACITY.decimals),
        );
        self.apply(cx);
    }

    fn bar_slot(&self) -> BarSlot {
        BarSlot::from_entries(&self.entries)
    }

    fn pick_bar_slot(&mut self, slot: &str, cx: &mut Context<Launcher>) {
        self.select = None;
        self.set(bar_slot::SLOT_KEY, slot);
        crate::barslot::pick_for_session(self.bar_slot());
        // Deferred: the bar is the launcher's.
        let launcher = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = launcher.update(cx, |this, cx| {
                this.bar.refresh(cx);
                cx.notify();
            });
        });
        cx.notify();
    }

    fn bar_script(&self) -> &str {
        self.get(bar_slot::SCRIPT_KEY).unwrap_or_default()
    }

    fn open_font_field(&mut self, cx: &mut Context<Launcher>) {
        let text = match self.font_name() {
            theme::SYSTEM_FONT => String::new(),
            name => name.to_string(),
        };
        let input = input_for(cx);
        input.update(cx, |input, cx| {
            input.set_text(&text, cx);
            input.select_all(cx);
        });
        cx.subscribe(&input, |this, _, _: &Changed, cx| {
            if let Some(field) = &mut this.settings.field {
                field.highlighted = None;
            }
            cx.notify();
        })
        .detach();
        self.field = Some(Field {
            input,
            highlighted: None,
            kind: FieldKind::Font,
        });
        cx.notify();
    }

    /// The installed families containing what the box holds.
    fn suggestions(&self, cx: &Context<Launcher>) -> Vec<String> {
        let Some(field) = self
            .field
            .as_ref()
            .filter(|f| matches!(f.kind, FieldKind::Font))
        else {
            return Vec::new();
        };
        let needle = field.input.read(cx).text().trim().to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        self.fonts
            .iter()
            .filter(|f| f.to_lowercase().contains(&needle))
            .take(SUGGESTIONS_MAX)
            .cloned()
            .collect()
    }

    fn move_highlight(&mut self, step: isize, cx: &mut Context<Launcher>) -> KeyOutcome {
        let count = self.suggestions(cx).len();
        if let Some(field) = &mut self.field
            && count > 0
        {
            let at = field.highlighted.map_or(-1, |i| i as isize) + step;
            field.highlighted = Some(at.rem_euclid(count as isize) as usize);
            cx.notify();
        }
        KeyOutcome::Consumed
    }

    /// Enter, or a click away: the highlighted family, else the text;
    /// empty means the theme's own font.
    fn commit_font(&mut self, cx: &mut Context<Launcher>) {
        let suggestions = self.suggestions(cx);
        let Some(field) = self.field.take() else {
            return;
        };
        let name = match field.highlighted.and_then(|i| suggestions.get(i)) {
            Some(family) => family.clone(),
            None => field.input.read(cx).committed(),
        };
        self.set_font(name, cx);
    }

    fn set_font(&mut self, name: String, cx: &mut Context<Launcher>) {
        let name = name.trim().to_string();
        self.set(
            FONT_NAME_KEY,
            if name.is_empty() {
                theme::SYSTEM_FONT.to_string()
            } else {
                name
            },
        );
        self.apply(cx);
    }

    /// Save Config: the screen's keys, in one write, then the engine reads
    /// the file again and the OS takes the startup switches.
    fn save_all(&mut self, cx: &mut Context<Launcher>) {
        // Nothing to write until the file has been read.
        if !self.loaded || self.recorder.blocks_save() {
            return;
        }
        match self.field.as_ref().map(|field| field.kind) {
            Some(FieldKind::Number(spec)) => {
                self.commit_number(spec, cx);
            }
            Some(FieldKind::WebSearch) => {
                self.commit_web_search(cx);
            }
            _ => {}
        }
        self.field = None;
        self.select = None;
        let updates: Vec<ConfigUpdate> = KEYS
            .iter()
            .copied()
            .chain(SLIDERS.iter().map(|s| s.key))
            .chain(advanced::keys())
            .chain(advanced::SLIDERS.iter().map(|s| s.key))
            .map(|key| ConfigUpdate {
                key: key.to_string(),
                value: self.get(key).unwrap_or_default().to_string(),
            })
            .collect();
        let ai_on = self.ai_on();
        let launch = self.launch_at_login();
        let add_to_path = self.add_to_path();
        let mut updates = updates;
        let (shortcut_updates, removals) = self.recorder.writes();
        updates.extend(shortcut_updates);
        self.recorder.stop();
        bg::fetch(
            cx,
            // Whether the file was written, apart from the OS steps after it:
            // a failed autostart must not leave the snapshot behind the file.
            move || {
                if let Err(err) = config::write_config(updates, &removals) {
                    return (false, Err(err));
                }
                blocks::reload_engine();
                let os = autostart::set_autostart(launch).and_then(|()| {
                    if cfg!(windows) {
                        cli_path::set_cli_path(add_to_path)
                    } else {
                        Ok(())
                    }
                });
                (true, os)
            },
            move |this, (written, result), cx| {
                let ok = result.is_ok();
                if let Err(err) = result {
                    this.banner.show(
                        format!("{SAVE_FAILED}: {err}"),
                        Tone::Error,
                        SAVE_FAILED_BANNER_SECS,
                        cx,
                    );
                }
                this.ai.enabled = ai_on;
                crate::hotkey::set_active(true);
                // What was written is what the next summon reads, and what
                // the bindings below are built from.
                if written {
                    theme::load();
                    this.bar.reload(cx);
                }
                bindings::load();
                this.settings.recorder.state = Some(hotkey::launcher_hotkey_state());
                if ok {
                    this.settings.recorder.saved();
                } else {
                    this.settings.recorder.refresh();
                }
                this.settings.show_saved(ok, cx);
            },
        );
    }

    fn show_saved(&mut self, ok: bool, cx: &mut Context<Launcher>) {
        self.save_seq += 1;
        let seq = self.save_seq;
        self.save_message = Some(SaveMessage {
            text: if ok { SAVED } else { SAVE_FAILED },
            ok,
        });
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(SAVE_MESSAGE_MS))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.settings.save_seq == seq {
                    this.settings.save_message = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    // --- Render ------------------------------------------------------------------

    pub fn render(&self, th: &Theme, update: &Update, cx: &mut Context<Launcher>) -> Div {
        let body: AnyElement = match self.tab {
            Tab::Appearance => self.appearance(th, cx).into_any_element(),
            Tab::Advanced => self.advanced(th, update, cx).into_any_element(),
            Tab::Shortcuts => self.shortcuts(th, cx).into_any_element(),
            Tab::Extend => self.extend(th, cx).into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.tabs(th, cx))
            .child(
                div()
                    .id("settings-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(px(HEADER_PADDING_X))
                    // Room for the floating button, so the last row can
                    // still scroll out from under it.
                    .pb(px(BODY_PADDING_BOTTOM + SAVE_FLOAT_CLEARANCE))
                    .flex()
                    .flex_col()
                    .child(body),
            )
    }

    /// Save floats at the card's bottom right, over the footer where there
    /// is one: no row of its own, the user's call ahead of macOS. The frame
    /// places it, since an absolute child anchors to its own parent. It
    /// occludes, or a click on it also lands on the slider scrolled under it.
    /// Nothing on Extend is a setting to save, so it has no button.
    pub fn save_float(&self, th: &Theme, cx: &mut Context<Launcher>) -> Option<AnyElement> {
        if self.tab == Tab::Extend {
            return None;
        }
        Some(
            deferred(
                div()
                    .occlude()
                    .absolute()
                    .bottom(px(SAVE_FLOAT_INSET))
                    .right(px(SAVE_FLOAT_INSET))
                    .child(self.save_controls(th, cx)),
            )
            .into_any_element(),
        )
    }

    /// The Saved pill, then Save Config.
    fn save_controls(&self, th: &Theme, cx: &mut Context<Launcher>) -> Div {
        let pill = self.save_message.as_ref().map(|m| {
            div()
                .px(px(PILL_PADDING_X))
                .py(px(PILL_PADDING_Y))
                .rounded_full()
                .bg(if m.ok { th.success } else { th.danger })
                .text_color(th.on_accent)
                .text_size(px(th.font_size - 1.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(m.text)
        });
        div()
            .flex()
            .items_center()
            .gap(px(HEADER_GAP))
            .children(pill)
            .child(
                controls::button("settings-save", SAVE, th)
                    .when(self.recorder.blocks_save(), |b| {
                        b.opacity(SAVE_BLOCKED_OPACITY)
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.settings.save_all(cx))),
            )
    }

    fn tabs(&self, th: &Theme, cx: &mut Context<Launcher>) -> Div {
        div()
            .px(px(HEADER_PADDING_X))
            .pt(px(HEADER_PADDING_Y))
            .pb(px(TABS_PADDING_BOTTOM))
            .flex()
            .items_center()
            .gap(px(TABS_GAP))
            .children(Tab::ALL.into_iter().enumerate().map(|(i, tab)| {
                let active = tab == self.tab;
                div()
                    .id(("settings-tab", i))
                    .flex_1()
                    .py(px(TAB_PADDING_Y))
                    .rounded(px(th.control_radius()))
                    // Centred by the flex pass, not by text alignment, which
                    // measures before the tab has its width.
                    .flex()
                    .justify_center()
                    .text_size(px(th.font_size - 1.0))
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    // The control fill: the panel fill reads as the card itself.
                    .map(|el| {
                        if active {
                            el.bg(th.selection_fill).text_color(th.text)
                        } else {
                            el.bg(th.control_fill)
                                .text_color(th.text_secondary)
                                .hover(|s| s.bg(th.selection_fill).text_color(th.text))
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings.switch_tab(tab, cx);
                    }))
                    .child(tab.label())
            }))
    }

    fn appearance(&self, th: &Theme, cx: &mut Context<Launcher>) -> Div {
        let blur_style = self.blur_style();
        div()
            .flex()
            .flex_col()
            .child(self.launcher_rows(th, cx))
            .child(controls::section("Layout", th))
            .child(self.layout_row(th, cx))
            .child(self.slider_row(&INNER_GAP, th, cx))
            .child(self.slider_row(&CORNER_RADIUS, th, cx))
            .child(controls::divider(th))
            .child(controls::section("Tint Color", th))
            .children(TINT.iter().map(|s| self.slider_row(s, th, cx)))
            .child(controls::section("Blur", th))
            .child(self.slider_row(&BLUR_OPACITY, th, cx))
            .child(self.slider_row(&SETTINGS_BLUR, th, cx))
            .child(
                controls::row("Blur Style", th)
                    .child(self.select_control(
                        "settings-blur-style",
                        BLUR_STYLES,
                        BLUR_STYLES[blur_style].0,
                        BLUR_STYLE_KEY,
                        Settings::pick_blur_style,
                        th,
                        cx,
                    ))
                    .child(controls::hint(BLUR_STYLE_HINTS[blur_style], th)),
            )
            .child(controls::section("Font", th))
            .child(self.font_row(th, cx))
            .child(self.slider_row(&FONT_SIZE, th, cx))
            .child(self.slider_row(&ROW_WEIGHT, th, cx))
            .child(controls::section("Font Color", th))
            .children(FONT.iter().map(|s| self.slider_row(s, th, cx)))
            .child(controls::section("Border", th))
            .child(self.slider_row(&BORDER_THICKNESS, th, cx))
            .children(BORDER.iter().map(|s| self.slider_row(s, th, cx)))
    }

    /// The fill is the saved layout. Ctrl+Shift+C can leave the window in
    /// the other one for the rest of the run, and that one takes the ring.
    fn layout_row(&self, th: &Theme, cx: &mut Context<Launcher>) -> Div {
        let saved = self
            .get(LAYOUT_KEY)
            .and_then(LauncherLayout::parse)
            .unwrap_or_default();
        let live = (th.layout != saved).then_some(th.layout);
        controls::row("Window", th)
            .child(controls::segmented(
                "settings-layout",
                LAYOUTS,
                saved.key(),
                live.map(LauncherLayout::key),
                th,
                cx.listener(|this, layout: &str, _, cx| this.settings.pick_layout(layout, cx)),
            ))
            .children(live.map(|_| controls::hint(SESSION_LAYOUT_HINT, th)))
    }

    /// Compact has no bar and no home, so their rows are split only.
    fn launcher_rows(&self, th: &Theme, cx: &mut Context<Launcher>) -> Div {
        let split = th.split();
        let slot = self.bar_slot();
        div()
            .flex()
            .flex_col()
            .child(controls::section(LAUNCHER_SECTION, th))
            .child(controls::row(THEME_LABEL, th).child(self.select_control(
                "settings-theme",
                THEMES,
                self.theme_id(),
                THEME_KEY,
                Settings::pick_theme,
                th,
                cx,
            )))
            .when(split, |el| {
                el.child(controls::row(BAR_SLOT_LABEL, th).child(self.select_control(
                    "settings-bar-slot",
                    BAR_SLOTS,
                    slot.as_str(),
                    bar_slot::SLOT_KEY,
                    Settings::pick_bar_slot,
                    th,
                    cx,
                )))
            })
            .when(split && slot == BarSlot::Script, |el| {
                el.child(self.bar_script_row(th, cx))
            })
            .when(split && slot == BarSlot::Pinned, |el| {
                el.child(self.pinned_row(th, cx))
            })
            .child(if split {
                self.switches_row(&SUPER_ACTIONS, &[&ANIMATIONS], th, cx)
            } else {
                self.switches_row(&ANIMATIONS, &[], th, cx)
            })
            .child(self.decoration_switches_row(th, cx))
            .child(controls::divider(th))
    }

    /// One line: the first in the label column, the rest after it.
    fn switches_row(
        &self,
        first: &'static Switch,
        rest: &[&'static Switch],
        th: &Theme,
        cx: &mut Context<Launcher>,
    ) -> Div {
        self.switch_row(first, th, cx)
            .children(rest.iter().map(|&sw| {
                div()
                    .ml(px(SWITCHES_GAP))
                    .flex()
                    .items_center()
                    .gap(px(SWITCH_LABEL_GAP))
                    .child(controls::label(sw.label, th))
                    .child(self.switch(sw, th, cx))
            }))
    }

    fn decoration_switches_row(&self, th: &Theme, cx: &mut Context<Launcher>) -> Div {
        self.switches_row(&ROW_DIGITS, &[&CHRISTMAS], th, cx)
            .when(self.is_on(&CHRISTMAS), |el| {
                el.child(
                    self.select_control(
                        "settings-snow",
                        SNOW_AMOUNTS,
                        self.get(theme::SNOW_AMOUNT_KEY)
                            .unwrap_or(SNOW_AMOUNTS[0].0),
                        theme::SNOW_AMOUNT_KEY,
                        Settings::pick_snow_amount,
                        th,
                        cx,
                    ),
                )
            })
    }

    /// Removing a pin writes the config at once, as pinning from a row does.
    fn pinned_row(&self, th: &Theme, cx: &mut Context<Launcher>) -> Div {
        let pills: Vec<Div> = crate::barslot::pins()
            .iter()
            .enumerate()
            .map(|(i, pin)| {
                let id = pin.id.clone();
                let name = pin.title.clone().unwrap_or_else(|| id.clone());
                let label = div()
                    .text_size(px(th.font_size - 1.0))
                    .child(SharedString::from(name.clone()))
                    .when(pin.title.is_none(), |el| {
                        el.text_color(th.text_muted)
                            .child(format!(" ({PINNED_MISSING})"))
                    });
                controls::removable_pill(
                    ("settings-unpin", i),
                    label,
                    th,
                    cx.listener(move |this, _, _, cx| {
                        this.toggle_pin(id.clone(), name.clone(), cx)
                    }),
                )
            })
            .collect();
        controls::row(PINNED_LABEL, th).child(div().flex().flex_wrap().gap(px(PINNED_GAP)).map(
            |el| {
                if pills.is_empty() {
                    el.child(controls::hint(PINNED_EMPTY, th))
                } else {
                    el.children(pills)
                }
            },
        ))
    }

    /// Read-only: the command is set in the config file.
    fn bar_script_row(&self, th: &Theme, cx: &mut Context<Launcher>) -> Div {
        let command = self.bar_script();
        if command.is_empty() {
            return controls::row(BAR_SCRIPT_LABEL, th).child(controls::hint(BAR_SCRIPT_UNSET, th));
        }
        let (text, said, failed): (SharedString, bool, bool) =
            match crate::barslot::script_result(command) {
                None => (BAR_SCRIPT_PENDING.into(), false, false),
                Some(Ok(line)) if line.is_empty() => (BAR_SCRIPT_SILENT.into(), false, false),
                Some(Ok(line)) => (line.into(), true, false),
                Some(Err(why)) => (why.into(), true, true),
            };
        let status = controls::hint(text.clone(), th)
            .when(failed, |el| el.text_color(th.danger))
            .id("settings-bar-script-status")
            .when(said, |el| {
                let copied = text.to_string();
                el.cursor_pointer()
                    .tooltip(controls::tooltip(text))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.copy_text(copied.clone(), BAR_SCRIPT_COPIED.into(), cx);
                    }))
            });
        controls::row(BAR_SCRIPT_LABEL, th)
            .child(
                div()
                    .max_w(px(BAR_SCRIPT_COMMAND_MAX_W))
                    .flex_shrink_0()
                    .truncate()
                    .font_family(th.mono_family.clone())
                    .text_size(px(th.font_size - 2.0))
                    .text_color(th.text_secondary)
                    .child(SharedString::from(command.to_string())),
            )
            .child(status.flex_1().min_w_0().truncate())
    }

    /// A dropdown whose open state is `self.select == Some(key)`; `pick`
    /// takes the chosen value.
    #[allow(clippy::too_many_arguments)]
    fn select_control(
        &self,
        id: &'static str,
        options: &'static [Option_],
        active: &str,
        key: &'static str,
        pick: impl Fn(&mut Settings, &str, &mut Context<Launcher>) + 'static,
        th: &Theme,
        cx: &Context<Launcher>,
    ) -> Div {
        controls::select(
            id,
            options,
            active,
            self.select == Some(key),
            th,
            cx.listener(move |this, open: &bool, _, cx| {
                this.settings.select = open.then_some(key);
                cx.notify();
            }),
            cx.listener(move |this, value: &str, _, cx| pick(&mut this.settings, value, cx)),
        )
    }

    fn slider_row(&self, spec: &'static Slider, th: &Theme, cx: &mut Context<Launcher>) -> Div {
        let value = self.slider_value(spec);
        controls::row(spec.label, th)
            .child(controls::slider(
                value,
                spec.range,
                self.drag == Some(spec.key),
                th,
                cx.listener(move |this, event: &SliderEvent, _, cx| {
                    this.settings.slide(spec, event, cx)
                }),
            ))
            .child(controls::value(format_value(value, spec.decimals), th))
    }

    fn font_row(&self, th: &Theme, cx: &mut Context<Launcher>) -> Div {
        let editing = self.field.as_ref();
        let content: AnyElement = match editing {
            Some(field) => search_field(field.input.clone(), FONT_PLACEHOLDER).into_any_element(),
            None => div()
                .flex_1()
                .overflow_hidden()
                .whitespace_nowrap()
                .child(self.font_name().to_string())
                .into_any_element(),
        };
        let suggestions = self.suggestions(cx);
        let highlighted = editing.and_then(|f| f.highlighted);
        let boxed = controls::text_box("settings-font", FONT_BOX_W, content, editing.is_some(), th)
            .when(editing.is_none(), |el| {
                el.on_click(cx.listener(|this, _, _, cx| this.settings.open_font_field(cx)))
            })
            .when(editing.is_some(), |el| {
                el.on_mouse_down_out(cx.listener(|this, _, _, cx| this.settings.commit_font(cx)))
            });
        let list = (!suggestions.is_empty()).then(|| {
            deferred(
                div()
                    .id("settings-font-suggestions")
                    .occlude()
                    .absolute()
                    .top(relative(1.0))
                    .mt(px(SUGGESTIONS_GAP))
                    .left_0()
                    .w(px(FONT_BOX_W))
                    .p(px(SUGGESTIONS_PADDING))
                    .rounded(px(th.control_radius()))
                    .bg(theme::opaque(th.card_face()))
                    .border(px(1.0))
                    .border_color(th.border)
                    .shadow(th.card_shadow())
                    .flex()
                    .flex_col()
                    .children(suggestions.into_iter().enumerate().map(|(i, family)| {
                        let name = family.clone();
                        div()
                            .id(("settings-font-suggestion", i))
                            .px(px(SUGGESTION_PADDING_X))
                            .py(px(SUGGESTION_PADDING_Y))
                            .rounded(px(th.chip_radius()))
                            .text_size(px(th.font_size - 1.0))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .cursor_pointer()
                            .when(highlighted == Some(i), |el| el.bg(th.selection_fill))
                            .hover(|s| s.bg(th.selection_fill))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settings.field = None;
                                this.settings.set_font(name.clone(), cx);
                            }))
                            .child(SharedString::from(family))
                    })),
            )
        });
        controls::row("Font Name", th)
            .child(div().relative().child(boxed).children(list))
            .child(controls::hint(FONT_PLACEHOLDER, th))
    }
}

/// A slider's value as the config and the readout spell it.
fn format_value(value: f32, decimals: usize) -> String {
    format!("{value:.decimals$}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_cycle_both_ways() {
        assert_eq!(Tab::Appearance.step(false), Tab::Advanced);
        assert_eq!(Tab::Shortcuts.step(false), Tab::Extend);
        assert_eq!(Tab::Extend.step(false), Tab::Appearance);
        assert_eq!(Tab::Appearance.step(true), Tab::Extend);
    }

    #[test]
    fn values_print_as_the_webview_does() {
        assert_eq!(format_value(7.0, 0), "7");
        assert_eq!(format_value(0.5, 2), "0.50");
    }

    #[test]
    fn appearance_and_extend_have_no_footer() {
        assert!(Tab::Appearance.hint().is_none());
        assert!(Tab::Extend.hint().is_none());
        assert!(Tab::Advanced.hint().is_some());
        assert!(Tab::Shortcuts.hint().is_some());
    }
}
