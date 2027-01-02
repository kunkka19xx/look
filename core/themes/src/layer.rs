//! A theme file read into layers: what it says for every platform, and what
//! it says for one. Every value is optional; resolving decides the rest.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;
use std::path::Path;

use toml::{Table, Value};

use crate::color::Paint;
use crate::icons::{ICONS, Icon, IconWeight};
use crate::platform::{Appearance, Choice, GAP_MAX, Platform, RADIUS_MAX, SelectionStyle, Surface};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Slot {
    Tint,
    Text,
    TextSecondary,
    TextMuted,
    Border,
    Divider,
    Panel,
    Control,
    Selection,
    Accent,
    OnAccent,
    Success,
    Warning,
    Danger,
    OnSuccess,
    OnWarning,
    OnDanger,
    Keyword,
    String,
    Comment,
    Number,
    MessageBackground,
    MessageBorder,
    MessageText,
    IconColor,
    IconTile,
    SelectionBorder,
    SelectionText,
}

impl Slot {
    const COLORS: [Slot; 17] = [
        Slot::Tint,
        Slot::Text,
        Slot::TextSecondary,
        Slot::TextMuted,
        Slot::Border,
        Slot::Divider,
        Slot::Panel,
        Slot::Control,
        Slot::Selection,
        Slot::Accent,
        Slot::OnAccent,
        Slot::Success,
        Slot::Warning,
        Slot::Danger,
        Slot::OnSuccess,
        Slot::OnWarning,
        Slot::OnDanger,
    ];
    const SYNTAX: [Slot; 4] = [Slot::Keyword, Slot::String, Slot::Comment, Slot::Number];
    const MESSAGE: [Slot; 3] = [
        Slot::MessageBackground,
        Slot::MessageBorder,
        Slot::MessageText,
    ];
    const ICON: [Slot; 2] = [Slot::IconColor, Slot::IconTile];
    const SELECTION: [Slot; 2] = [Slot::SelectionBorder, Slot::SelectionText];

    fn key(self) -> &'static str {
        match self {
            Slot::Tint => "tint",
            Slot::Text => "text",
            Slot::TextSecondary => "text_secondary",
            Slot::TextMuted => "text_muted",
            Slot::Border => "border",
            Slot::Divider => "divider",
            Slot::Panel => "panel",
            Slot::Control => "control",
            Slot::Selection => "selection",
            Slot::Accent => "accent",
            Slot::OnAccent => "on_accent",
            Slot::Success => "success",
            Slot::Warning => "warning",
            Slot::Danger => "danger",
            Slot::OnSuccess => "on_success",
            Slot::OnWarning => "on_warning",
            Slot::OnDanger => "on_danger",
            Slot::Keyword => "keyword",
            Slot::String => "string",
            Slot::Comment => "comment",
            Slot::Number => "number",
            Slot::MessageBackground => "background",
            Slot::MessageBorder | Slot::SelectionBorder => "border",
            Slot::MessageText | Slot::SelectionText => "text",
            Slot::IconColor => "color",
            Slot::IconTile => "tile",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Layer {
    pub appearance: Option<Appearance>,
    pub surface: Option<Surface>,
    pub blur_opacity: Option<f32>,
    pub paints: BTreeMap<Slot, Paint>,
    /// Drawn in place of the tint.
    pub gradient: Option<Vec<Paint>>,
    pub gradient_angle: Option<f32>,
    pub font_family: Option<String>,
    pub font_mono: Option<String>,
    pub font_size: Option<f32>,
    pub radius: Option<f32>,
    pub border_width: Option<f32>,
    pub gap: Option<f32>,
    pub selection_style: Option<SelectionStyle>,
    pub icons: BTreeMap<&'static str, Icon>,
    pub icon_weight: Option<IconWeight>,
    /// By the platform's own app id, lowercased.
    pub app_icons: BTreeMap<String, Icon>,
    /// By extension, or `folder` and `file`, lowercased.
    pub file_icons: BTreeMap<String, Icon>,
}

impl Layer {
    pub fn paint(&self, slot: Slot) -> Option<Paint> {
        self.paints.get(&slot).copied()
    }

    /// `top` wins wherever it says something.
    pub fn cover(&mut self, top: &Layer) {
        fn take<T: Clone>(base: &mut Option<T>, top: &Option<T>) {
            if top.is_some() {
                base.clone_from(top);
            }
        }
        // A tint named after a gradient is meant to be seen.
        if top.paint(Slot::Tint).is_some() {
            self.gradient = None;
        }
        take(&mut self.gradient, &top.gradient);
        take(&mut self.gradient_angle, &top.gradient_angle);
        take(&mut self.appearance, &top.appearance);
        take(&mut self.surface, &top.surface);
        take(&mut self.blur_opacity, &top.blur_opacity);
        take(&mut self.font_family, &top.font_family);
        take(&mut self.font_mono, &top.font_mono);
        take(&mut self.font_size, &top.font_size);
        take(&mut self.radius, &top.radius);
        take(&mut self.border_width, &top.border_width);
        take(&mut self.gap, &top.gap);
        take(&mut self.selection_style, &top.selection_style);
        take(&mut self.icon_weight, &top.icon_weight);
        self.icons
            .extend(top.icons.iter().map(|(name, icon)| (*name, icon.clone())));
        self.app_icons.extend(top.app_icons.clone());
        self.file_icons.extend(top.file_icons.clone());
        self.paints
            .extend(top.paints.iter().map(|(slot, paint)| (*slot, *paint)));
    }
}

pub(crate) struct ThemeFile {
    pub name: Option<String>,
    pub extends: Option<String>,
    shared: Layer,
    platforms: Vec<(Platform, Layer)>,
    variants: Vec<(Appearance, Layer)>,
}

impl ThemeFile {
    /// What this file says on `platform`: its shared values under its own
    /// table for that platform.
    pub fn layer_for(&self, platform: Platform) -> Layer {
        let mut layer = self.shared.clone();
        if let Some((_, own)) = self.platforms.iter().find(|(p, _)| *p == platform) {
            layer.cover(own);
        }
        layer
    }

    /// What this file says only while the system is `appearance`.
    pub fn variant(&self, appearance: Appearance) -> Option<&Layer> {
        self.variants
            .iter()
            .find(|(a, _)| *a == appearance)
            .map(|(_, layer)| layer)
    }

    /// Every image this file names, on any platform and in either appearance.
    pub fn images(&self) -> BTreeSet<&Path> {
        let platforms = self.platforms.iter().map(|(_, layer)| layer);
        let variants = self.variants.iter().map(|(_, layer)| layer);
        std::iter::once(&self.shared)
            .chain(platforms)
            .chain(variants)
            .flat_map(|layer| {
                layer
                    .icons
                    .values()
                    .chain(layer.app_icons.values())
                    .chain(layer.file_icons.values())
            })
            .filter_map(|icon| match icon {
                Icon::Image(path) => Some(Path::new(path)),
                Icon::Symbol(_) => None,
            })
            .collect()
    }
}

const NAME: &str = "name";
const AUTHOR: &str = "author";
const EXTENDS: &str = "extends";
const APPEARANCE: &str = "appearance";
const SURFACE: &str = "surface";
const COLORS: &str = "colors";
const BACKGROUND: &str = "background";
const GRADIENT_COLORS: RangeInclusive<usize> = 2..=5;
const FULL_TURN: f32 = 360.0;
const SYNTAX: &str = "syntax";
const MESSAGE: &str = "message";
const FONT: &str = "font";
const SHAPE: &str = "shape";
const SELECTION: &str = "selection";
const STYLE: &str = "style";
const ICONS_KEY: &str = "icons";
const ICON_WEIGHT: &str = "weight";
const APP_ICONS: &str = "apps";
const FILE_ICONS: &str = "files";

/// `Err` only when the text is not TOML. A value that does not fit is a
/// warning and is left out, so one typo never takes the theme down. `folder`
/// holds the images the theme names.
pub(crate) fn parse(
    contents: &str,
    folder: Option<&Path>,
    warnings: &mut Vec<String>,
) -> Result<ThemeFile, String> {
    let table: Table = toml::from_str(contents).map_err(|err| err.to_string())?;
    let mut file = ThemeFile {
        name: None,
        extends: None,
        shared: Layer::default(),
        platforms: Vec::new(),
        variants: Vec::new(),
    };
    let mut layer_table = Table::new();
    for (key, value) in table {
        match key.as_str() {
            NAME => file.name = text(&key, &value, warnings),
            AUTHOR => {}
            EXTENDS => file.extends = text(&key, &value, warnings),
            _ => {
                let platform = Platform::ALL.into_iter().find(|p| p.key() == key);
                let variant = Appearance::ALL.iter().copied().find(|a| a.key() == key);
                if platform.is_none() && variant.is_none() {
                    layer_table.insert(key, value);
                    continue;
                }
                let Value::Table(own) = value else {
                    warnings.push(format!("{key}: expected a table"));
                    continue;
                };
                let mut own = read_layer(&own, &key, folder, warnings);
                if let Some(platform) = platform {
                    file.platforms.push((platform, own));
                } else if let Some(variant) = variant {
                    own.appearance = Some(variant);
                    file.variants.push((variant, own));
                }
            }
        }
    }
    file.shared = read_layer(&layer_table, "", folder, warnings);
    Ok(file)
}

fn read_layer(
    table: &Table,
    prefix: &str,
    folder: Option<&Path>,
    warnings: &mut Vec<String>,
) -> Layer {
    let mut layer = Layer::default();
    for (key, value) in table {
        let path = joined(prefix, key);
        match key.as_str() {
            APPEARANCE => layer.appearance = one_of(&path, value, warnings),
            SURFACE => section(
                value,
                &path,
                warnings,
                |key, value, path, warnings| match key {
                    STYLE => {
                        layer.surface = one_of(path, value, warnings);
                        true
                    }
                    "blur_opacity" => {
                        layer.blur_opacity = ranged(path, value, 0.0, 1.0, warnings);
                        true
                    }
                    _ => false,
                },
            ),
            COLORS => paints(value, &path, &Slot::COLORS, &mut layer, warnings),
            SYNTAX => paints(value, &path, &Slot::SYNTAX, &mut layer, warnings),
            MESSAGE => paints(value, &path, &Slot::MESSAGE, &mut layer, warnings),
            BACKGROUND => section(
                value,
                &path,
                warnings,
                |key, value, path, warnings| match key {
                    "gradient" => {
                        layer.gradient = gradient(path, value, warnings);
                        true
                    }
                    "angle" => {
                        layer.gradient_angle = ranged(path, value, 0.0, FULL_TURN, warnings);
                        true
                    }
                    _ => false,
                },
            ),
            FONT => section(
                value,
                &path,
                warnings,
                |key, value, path, warnings| match key {
                    "family" => {
                        layer.font_family = text(path, value, warnings);
                        true
                    }
                    "mono" => {
                        layer.font_mono = text(path, value, warnings);
                        true
                    }
                    "size" => {
                        layer.font_size = positive(path, value, warnings);
                        true
                    }
                    _ => false,
                },
            ),
            SHAPE => section(
                value,
                &path,
                warnings,
                |key, value, path, warnings| match key {
                    "radius" => {
                        layer.radius = ranged(path, value, 0.0, RADIUS_MAX, warnings);
                        true
                    }
                    "border_width" => {
                        layer.border_width = non_negative(path, value, warnings);
                        true
                    }
                    "gap" => {
                        layer.gap = ranged(path, value, 0.0, GAP_MAX, warnings);
                        true
                    }
                    _ => false,
                },
            ),
            SELECTION => selection(value, &path, &mut layer, warnings),
            ICONS_KEY => icons(value, &path, folder, &mut layer, warnings),
            _ => warnings.push(format!("{path}: unknown key")),
        }
    }
    layer
}

/// Walks a table section, handing each key to `known`, which says whether it
/// recognised it.
fn section(
    value: &Value,
    path: &str,
    warnings: &mut Vec<String>,
    mut known: impl FnMut(&str, &Value, &str, &mut Vec<String>) -> bool,
) {
    let Value::Table(table) = value else {
        warnings.push(format!("{path}: expected a table"));
        return;
    };
    for (key, value) in table {
        let inner = joined(path, key);
        if !known(key, value, &inner, warnings) {
            warnings.push(format!("{inner}: unknown key"));
        }
    }
}

fn paints(
    value: &Value,
    path: &str,
    slots: &[Slot],
    layer: &mut Layer,
    warnings: &mut Vec<String>,
) {
    section(value, path, warnings, |key, value, path, warnings| {
        paint(key, value, path, slots, layer, warnings)
    });
}

/// False when none of `slots` is called `key`.
fn paint(
    key: &str,
    value: &Value,
    path: &str,
    slots: &[Slot],
    layer: &mut Layer,
    warnings: &mut Vec<String>,
) -> bool {
    let Some(slot) = slots.iter().find(|slot| slot.key() == key) else {
        return false;
    };
    match value.as_str().and_then(Paint::parse) {
        Some(paint) => {
            layer.paints.insert(*slot, paint);
        }
        None => warnings.push(format!("{path}: expected #rrggbb or #rrggbbaa")),
    }
    true
}

fn gradient(path: &str, value: &Value, warnings: &mut Vec<String>) -> Option<Vec<Paint>> {
    let found = value
        .as_array()
        .filter(|colors| GRADIENT_COLORS.contains(&colors.len()))
        .and_then(|colors| {
            colors
                .iter()
                .map(|color| color.as_str().and_then(Paint::parse))
                .collect()
        });
    if found.is_none() {
        let (min, max) = (GRADIENT_COLORS.start(), GRADIENT_COLORS.end());
        warnings.push(format!(
            "{path}: expected {min} to {max} colors, each #rrggbb or #rrggbbaa"
        ));
    }
    found
}

fn selection(value: &Value, path: &str, layer: &mut Layer, warnings: &mut Vec<String>) {
    section(value, path, warnings, |key, value, path, warnings| {
        if key == STYLE {
            layer.selection_style = one_of(path, value, warnings);
            return true;
        }
        paint(key, value, path, &Slot::SELECTION, layer, warnings)
    });
}

fn icons(
    value: &Value,
    path: &str,
    folder: Option<&Path>,
    layer: &mut Layer,
    warnings: &mut Vec<String>,
) {
    section(value, path, warnings, |key, value, path, warnings| {
        match key {
            ICON_WEIGHT => layer.icon_weight = one_of(path, value, warnings),
            APP_ICONS => keyed_icons(value, path, folder, &mut layer.app_icons, warnings),
            FILE_ICONS => keyed_icons(value, path, folder, &mut layer.file_icons, warnings),
            _ => return own_icon(key, value, path, folder, layer, warnings),
        }
        true
    });
}

/// One of Look's icons by name, or what they are all drawn with.
fn own_icon(
    key: &str,
    value: &Value,
    path: &str,
    folder: Option<&Path>,
    layer: &mut Layer,
    warnings: &mut Vec<String>,
) -> bool {
    if paint(key, value, path, &Slot::ICON, layer, warnings) {
        return true;
    }
    let Some(name) = ICONS.iter().find(|name| **name == key) else {
        return false;
    };
    if let Some(icon) = icon(value, path, folder, warnings) {
        layer.icons.insert(name, icon);
    }
    true
}

/// Icons under names only the shell can know, such as an app's id.
fn keyed_icons(
    value: &Value,
    path: &str,
    folder: Option<&Path>,
    icons: &mut BTreeMap<String, Icon>,
    warnings: &mut Vec<String>,
) {
    section(value, path, warnings, |key, value, path, warnings| {
        // TOML reads an unquoted com.apple.Safari as tables in tables.
        if value.is_table() {
            warnings.push(format!("{path}: a name with dots needs quotes"));
        } else if let Some(icon) = icon(value, path, folder, warnings) {
            icons.insert(key.trim_start_matches('.').to_lowercase(), icon);
        }
        true
    });
}

fn icon(
    value: &Value,
    path: &str,
    folder: Option<&Path>,
    warnings: &mut Vec<String>,
) -> Option<Icon> {
    let raw = text(path, value, warnings)?;
    Icon::parse(&raw, folder)
        .map_err(|problem| warnings.push(format!("{path}: {problem}")))
        .ok()
}

fn joined(prefix: &str, key: &str) -> String {
    if prefix.is_empty() {
        key.to_string()
    } else {
        format!("{prefix}.{key}")
    }
}

/// A shell saves theme text into the line-based config, where a break would
/// start a setting of the theme's choosing.
fn breaks_line(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}

fn text(path: &str, value: &Value, warnings: &mut Vec<String>) -> Option<String> {
    match value.as_str().map(str::trim) {
        Some(text) if !text.is_empty() && !text.contains(breaks_line) => Some(text.to_string()),
        _ => {
            warnings.push(format!("{path}: expected one line of text"));
            None
        }
    }
}

fn one_of<T: Choice>(path: &str, value: &Value, warnings: &mut Vec<String>) -> Option<T> {
    let found = value.as_str().and_then(T::parse);
    if found.is_none() {
        let known: Vec<&str> = T::ALL.iter().map(|choice| choice.key()).collect();
        warnings.push(format!("{path}: expected one of {}", known.join(", ")));
    }
    found
}

fn number(value: &Value) -> Option<f32> {
    let number = match value {
        Value::Float(float) => *float as f32,
        Value::Integer(integer) => *integer as f32,
        _ => return None,
    };
    number.is_finite().then_some(number)
}

fn ranged(
    path: &str,
    value: &Value,
    min: f32,
    max: f32,
    warnings: &mut Vec<String>,
) -> Option<f32> {
    let found = number(value).filter(|n| (min..=max).contains(n));
    if found.is_none() {
        warnings.push(format!("{path}: expected a number from {min} to {max}"));
    }
    found
}

fn positive(path: &str, value: &Value, warnings: &mut Vec<String>) -> Option<f32> {
    let found = number(value).filter(|n| *n > 0.0);
    if found.is_none() {
        warnings.push(format!("{path}: expected a number above 0"));
    }
    found
}

fn non_negative(path: &str, value: &Value, warnings: &mut Vec<String>) -> Option<f32> {
    let found = number(value).filter(|n| *n >= 0.0);
    if found.is_none() {
        warnings.push(format!("{path}: expected a number from 0"));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_that_would_span_config_lines_is_refused() {
        for escape in ["\\n", "\\r", "\\u2028"] {
            let mut warnings = Vec::new();
            let contents = format!("[font]\nfamily = \"Menlo{escape}ui_theme=x\"\n");
            let file = parse(&contents, None, &mut warnings).expect("is TOML");
            assert_eq!(file.shared.font_family, None, "{escape}");
            assert_eq!(warnings.len(), 1, "{escape}");
        }
    }

    #[test]
    fn a_bad_value_is_a_warning_and_the_rest_still_reads() {
        let mut warnings = Vec::new();
        let file = parse(
            "name = \"Mine\"\nshine = 1\n[colors]\ntext = \"#ffffff\"\naccent = \"blue\"\n\n[macos.colors]\ntext = \"#000000\"\n",
            None,
            &mut warnings,
        )
        .expect("is TOML");

        assert_eq!(file.name.as_deref(), Some("Mine"));
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings.iter().any(|w| w.starts_with("shine")));
        assert!(warnings.iter().any(|w| w.starts_with("colors.accent")));
        let text = |platform| file.layer_for(platform).paints[&Slot::Text].rgb;
        assert_eq!(text(Platform::Linux), [1.0; 3]);
        assert_eq!(text(Platform::MacOs), [0.0; 3]);
    }

    #[test]
    fn app_and_file_icons_are_keyed_by_id_and_extension() {
        let mut warnings = Vec::new();
        let file = parse(
            "[icons.apps]\n\"com.apple.Safari\" = \"safari\"\ncom.apple.Mail = \"envelope\"\n\n[icons.files]\n\".PDF\" = \"doc\"\nfolder = \"folder\"\n\n[linux.icons.files]\nfolder = \"inode\"\n",
            None,
            &mut warnings,
        )
        .expect("toml");
        assert_eq!(warnings, ["icons.apps.com: a name with dots needs quotes"]);
        let symbol = |name: &str| Icon::Symbol(name.to_string());
        let mac = file.layer_for(Platform::MacOs);
        assert_eq!(mac.app_icons["com.apple.safari"], symbol("safari"));
        assert_eq!(mac.file_icons["pdf"], symbol("doc"));
        assert_eq!(mac.file_icons["folder"], symbol("folder"));
        let linux = file.layer_for(Platform::Linux);
        assert_eq!(linux.file_icons["folder"], symbol("inode"));
        assert_eq!(linux.file_icons["pdf"], symbol("doc"));
    }

    #[test]
    fn a_platform_table_replaces_one_icon_and_keeps_the_rest() {
        let mut warnings = Vec::new();
        let file = parse(
            "[icons]\nweight = \"light\"\nsearch = \"find\"\nweb = \"net\"\nshine = \"x\"\n\n[macos.icons]\nweb = \"globe\"\n",
            None,
            &mut warnings,
        )
        .expect("is TOML");

        assert_eq!(warnings, ["icons.shine: unknown key"]);
        let mac = file.layer_for(Platform::MacOs);
        assert_eq!(mac.icons["web"], Icon::Symbol("globe".to_string()));
        assert_eq!(mac.icons["search"], Icon::Symbol("find".to_string()));
        assert_eq!(mac.icon_weight, Some(IconWeight::Light));
        let linux = file.layer_for(Platform::Linux);
        assert_eq!(linux.icons["web"], Icon::Symbol("net".to_string()));
    }
}
