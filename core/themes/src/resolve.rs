//! Every token a theme ends up as on one platform. Later wins: the platform's
//! defaults, what the theme extends, the theme, its table for this platform,
//! then the user's `ui_*` keys. Colours no layer names are derived last, so a
//! user's text colour still feeds the tones made from it.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde::Serialize;

use crate::catalog;
use crate::color::{Paint, Rgba, dimmed, ink_on, reads_on};
use crate::icons::{Icon, IconWeight};
use crate::layer::{Layer, Slot};
use crate::platform::{
    self, Appearance, BLUR_OPACITY, Choice, Defaults, FONT_SIZE, GAP, GAP_MAX, LINOWS_SURFACE_KEY,
    MACOS_SURFACE_KEY, MONO, OPAQUE, Platform, RADIUS, RADIUS_MAX, SANS, SURFACE, SelectionStyle,
    Surface,
};

const SECONDARY_DIM: f32 = 0.82;
const MUTED_DIM: f32 = 0.64;
/// A muted colour the theme names sits fainter than the text.
const MUTED_ALPHA_SCALE: f32 = 0.78;
/// With no accent of its own, the theme's accent is its text, a touch fainter.
const DERIVED_ACCENT_ALPHA_SCALE: f32 = 0.95;
/// Top to bottom.
const GRADIENT_ANGLE: f32 = 180.0;
/// Half a step of the two decimals a shell saves a channel with, plus the
/// rounding of a hex colour.
const SAVED_COLOR_TOLERANCE: f32 = 0.0075;
/// The linows spelling of "the platform's own font".
const SYSTEM_FONT: &str = "system-ui";

const TINT_PREFIX: &str = "ui_tint";
const FONT_PREFIX: &str = "ui_font";
const BORDER_PREFIX: &str = "ui_border";
const RED: &str = "_red";
const GREEN: &str = "_green";
const BLUE: &str = "_blue";
const OPACITY: &str = "_opacity";
const BLUR_OPACITY_KEY: &str = "ui_blur_opacity";
const FONT_NAME_KEY: &str = "ui_font_name";
const FONT_SIZE_KEY: &str = "ui_font_size";
const BORDER_WIDTH_KEY: &str = "ui_border_thickness";
const RADIUS_KEY: &str = "ui_surface_radius";
const GAP_KEY: &str = "inner_gap";

#[derive(Clone, Debug, Serialize)]
pub struct Resolved {
    pub id: String,
    pub name: String,
    pub appearance: Appearance,
    pub surface: Surface,
    pub blur_opacity: f32,
    pub colors: Colors,
    pub gradient: Option<Gradient>,
    pub syntax: Syntax,
    pub message: Message,
    pub command: Command,
    pub font: Font,
    pub shape: Shape,
    pub selection: Selection,
    pub icons: Icons,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Colors {
    pub tint: Rgba,
    pub text: Rgba,
    pub text_secondary: Rgba,
    pub text_muted: Rgba,
    pub border: Rgba,
    pub divider: Rgba,
    pub panel: Rgba,
    pub control: Rgba,
    pub selection: Rgba,
    pub accent: Rgba,
    pub on_accent: Rgba,
    pub success: Rgba,
    pub warning: Rgba,
    pub danger: Rgba,
    pub on_success: Rgba,
    pub on_warning: Rgba,
    pub on_danger: Rgba,
}

#[derive(Clone, Debug, Serialize)]
pub struct Syntax {
    pub keyword: Rgba,
    pub string: Rgba,
    pub comment: Rgba,
    pub number: Rgba,
}

/// The window's colour when it is not the flat tint.
#[derive(Clone, Debug, Serialize)]
pub struct Gradient {
    pub colors: Vec<Rgba>,
    /// Degrees clockwise from straight up, as in CSS.
    pub angle: f32,
}

/// The solid surfaces of the command screens, which cover the window's blur.
#[derive(Clone, Debug, Serialize)]
pub struct Command {
    pub background: Rgba,
    /// A card on that background.
    pub panel: Rgba,
}

/// What Look says or asks: the banner and the confirm bar. Each follows the
/// theme's own colours until the theme names it.
#[derive(Clone, Debug, Serialize)]
pub struct Message {
    pub background: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub text_secondary: Rgba,
}

#[derive(Clone, Debug, Serialize)]
pub struct Font {
    pub family: String,
    pub mono: String,
    pub size: f32,
}

#[derive(Clone, Debug, Serialize)]
pub struct Shape {
    /// Scale on every surface's corner radius.
    pub radius: f32,
    pub border_width: f32,
    /// Space between the home screen's panes; 0 is the framed panel.
    pub gap: f32,
}

/// The selected row. Its fill is `Colors::selection`.
#[derive(Clone, Debug, Serialize)]
pub struct Selection {
    pub style: SelectionStyle,
    /// The outline, or the bar.
    pub border: Rgba,
    pub text: Rgba,
    pub text_muted: Rgba,
}

/// Only what the theme names. The shell keeps its own icon, colour and weight
/// for the rest.
#[derive(Clone, Debug, Serialize)]
pub struct Icons {
    pub color: Option<Rgba>,
    /// Behind a symbol that stands where an app's icon would.
    pub tile: Option<Rgba>,
    pub weight: Option<IconWeight>,
    pub named: BTreeMap<&'static str, Icon>,
    /// By the platform's own app id, lowercased.
    pub apps: BTreeMap<String, Icon>,
    /// By extension, or `folder` and `file` (any other file), lowercased.
    pub files: BTreeMap<String, Icon>,
}

/// The theme `entries` (a config's keys) select, as `platform` draws it while
/// the system is `system`. Installed themes are read from `dir`.
pub fn resolve(
    entries: &HashMap<String, String>,
    platform: Platform,
    system: Appearance,
    dir: &Path,
) -> Resolved {
    let mut warnings = Vec::new();
    let id = catalog::active_id(entries, platform, dir, &mut warnings);
    let (mut layer, name) = catalog::merged(&id, platform, Some(system), dir, &mut warnings);
    let mut config = Config {
        entries,
        warnings: &mut warnings,
    };
    layer.cover(&config.layer(platform));
    let defaults = platform.defaults();

    let colors = colors(&layer, defaults, config);
    let message = message(&layer, &colors);
    let selection = selection(&layer, &colors);
    let gradient = gradient(&layer, defaults, &colors);
    let syntax_paint = |slot, fallback| paint_or(&layer, slot, OPAQUE, fallback);
    let named_paint = |slot| layer.paint(slot).map(|paint| paint.or_alpha(OPAQUE));
    let [keyword, string, comment, number] = platform::SYNTAX;
    Resolved {
        name: name.unwrap_or_else(|| id.clone()),
        id,
        appearance: layer.appearance.unwrap_or_default(),
        surface: layer.surface.unwrap_or(SURFACE),
        blur_opacity: layer.blur_opacity.unwrap_or(BLUR_OPACITY),
        syntax: Syntax {
            keyword: syntax_paint(Slot::Keyword, keyword),
            string: syntax_paint(Slot::String, string),
            comment: syntax_paint(Slot::Comment, comment),
            number: syntax_paint(Slot::Number, number),
        },
        message,
        gradient,
        command: Command {
            background: colors.control.over(colors.tint.rgb()),
            panel: colors.tint.with_alpha(OPAQUE),
        },
        colors,
        font: Font {
            family: defaults
                .fonts
                .named(layer.font_family.as_deref().unwrap_or(SANS)),
            mono: defaults
                .fonts
                .named(layer.font_mono.as_deref().unwrap_or(MONO)),
            size: layer.font_size.unwrap_or(FONT_SIZE),
        },
        shape: Shape {
            radius: layer.radius.unwrap_or(RADIUS),
            border_width: layer.border_width.unwrap_or(defaults.border_width),
            gap: layer.gap.unwrap_or(GAP),
        },
        selection,
        icons: Icons {
            color: named_paint(Slot::IconColor),
            tile: named_paint(Slot::IconTile),
            weight: layer.icon_weight,
            named: layer.icons,
            apps: layer.app_icons,
            files: layer.file_icons,
        },
        warnings,
    }
}

fn paint_or(layer: &Layer, slot: Slot, alpha: f32, fallback: Rgba) -> Rgba {
    layer
        .paint(slot)
        .map_or(fallback, |paint| paint.or_alpha(alpha))
}

fn colors(layer: &Layer, defaults: &Defaults, mut config: Config<'_>) -> Colors {
    let base = |slot, fallback: Rgba| paint_or(layer, slot, fallback.a, fallback);
    let tint = config.channels(TINT_PREFIX, base(Slot::Tint, defaults.tint));
    let text = config.channels(FONT_PREFIX, base(Slot::Text, defaults.text));
    let border = config.channels(BORDER_PREFIX, base(Slot::Border, defaults.border));

    let own = |slot| layer.paint(slot);
    let tone = |slot, alpha: f32, dim: f32| {
        own(slot).map_or(
            Rgba::from_rgb(dimmed(text.rgb(), dim), text.a),
            |p: Paint| p.or_alpha(alpha),
        )
    };
    let selection = base(Slot::Selection, platform::SELECTION);
    let divider = match (own(Slot::Divider), defaults.divider) {
        (Some(paint), _) => paint.or_alpha(defaults.divider_alpha),
        (None, Some(divider)) => divider,
        (None, None) => selection.with_alpha(defaults.divider_alpha),
    };
    let accent = own(Slot::Accent)
        .map_or(text.with_alpha(text.a * DERIVED_ACCENT_ALPHA_SCALE), |p| {
            p.or_alpha(OPAQUE)
        });
    let solid = |slot, fallback| paint_or(layer, slot, OPAQUE, fallback);
    let ink = |slot, fill: Rgba| own(slot).map_or(ink_on(fill.rgb()), |p| p.or_alpha(OPAQUE));
    let success = solid(Slot::Success, platform::SUCCESS);
    let warning = solid(Slot::Warning, platform::WARNING);
    let danger = solid(Slot::Danger, platform::DANGER);

    Colors {
        tint,
        text_secondary: tone(Slot::TextSecondary, text.a, SECONDARY_DIM),
        text_muted: tone(Slot::TextMuted, text.a * MUTED_ALPHA_SCALE, MUTED_DIM),
        text,
        border,
        divider,
        panel: base(Slot::Panel, platform::PANEL),
        control: base(Slot::Control, platform::CONTROL),
        selection,
        on_accent: ink(Slot::OnAccent, accent),
        accent,
        on_success: ink(Slot::OnSuccess, success),
        on_warning: ink(Slot::OnWarning, warning),
        on_danger: ink(Slot::OnDanger, danger),
        success,
        warning,
        danger,
    }
}

/// Always readable, whatever the theme says: it carries warnings and what a
/// confirm is about to do.
fn message(layer: &Layer, colors: &Colors) -> Message {
    let background =
        paint_or(layer, Slot::MessageBackground, OPAQUE, colors.control).over(colors.tint.rgb());
    let readable = |color: Rgba, fallback: Rgba| {
        if reads_on(color, background.rgb()) {
            color
        } else {
            fallback
        }
    };
    let named = layer
        .paint(Slot::MessageText)
        .map(|p| p.or_alpha(colors.text.a));
    let text = readable(
        named.unwrap_or(colors.text),
        ink_on(background.rgb()).with_alpha(OPAQUE),
    );
    let secondary = named.map_or(colors.text_secondary, |text| {
        Rgba::from_rgb(dimmed(text.rgb(), SECONDARY_DIM), text.a)
    });
    Message {
        background,
        border: paint_or(layer, Slot::MessageBorder, OPAQUE, colors.border),
        text,
        text_secondary: readable(secondary, text),
    }
}

/// None once the user picks a tint of their own, which it would hide.
fn gradient(layer: &Layer, defaults: &Defaults, colors: &Colors) -> Option<Gradient> {
    let tint = paint_or(layer, Slot::Tint, OPAQUE, defaults.tint).rgb();
    let is_theme_tint = tint
        .iter()
        .zip(colors.tint.rgb())
        .all(|(theme, shown)| (theme - shown).abs() <= SAVED_COLOR_TOLERANCE);
    let stops = layer.gradient.as_ref().filter(|_| is_theme_tint)?;
    Some(Gradient {
        colors: stops
            .iter()
            .map(|stop| stop.or_alpha(colors.tint.a))
            .collect(),
        angle: layer.gradient_angle.unwrap_or(GRADIENT_ANGLE),
    })
}

fn selection(layer: &Layer, colors: &Colors) -> Selection {
    let style = layer.selection_style.unwrap_or_default();
    let border = match style {
        SelectionStyle::Filled => colors.divider,
        SelectionStyle::Outline | SelectionStyle::Bar => colors.accent,
    };
    let text = layer
        .paint(Slot::SelectionText)
        .map(|paint| paint.or_alpha(colors.text.a));
    Selection {
        style,
        border: paint_or(layer, Slot::SelectionBorder, OPAQUE, border),
        text: text.unwrap_or(colors.text),
        text_muted: text.map_or(colors.text_muted, |text| {
            text.with_alpha(text.a * MUTED_ALPHA_SCALE)
        }),
    }
}

/// The user's `ui_*` keys. A value out of range is a warning and is ignored,
/// as the settings screens already treat it.
struct Config<'a> {
    entries: &'a HashMap<String, String>,
    warnings: &'a mut Vec<String>,
}

impl<'a> Config<'a> {
    fn value(&self, key: &str) -> Option<&'a str> {
        self.entries
            .get(key)
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
    }

    fn number(&mut self, key: &str, accept: impl Fn(f32) -> bool, expected: &str) -> Option<f32> {
        let raw = self.value(key)?;
        let parsed = raw
            .parse::<f32>()
            .ok()
            .filter(|n| n.is_finite() && accept(*n));
        if parsed.is_none() {
            self.warnings
                .push(format!("{key}={raw} invalid (must be {expected})"));
        }
        parsed
    }

    fn unit(&mut self, key: &str) -> Option<f32> {
        self.number(key, |n| (0.0..=1.0).contains(&n), "0-1")
    }

    fn positive(&mut self, key: &str) -> Option<f32> {
        self.number(key, |n| n > 0.0, "> 0")
    }

    fn non_negative(&mut self, key: &str) -> Option<f32> {
        self.number(key, |n| n >= 0.0, ">= 0")
    }

    fn clamped(&mut self, key: &str, max: f32) -> Option<f32> {
        self.number(key, |_| true, "a number")
            .map(|n| n.clamp(0.0, max))
    }

    /// `{prefix}_red`, `_green`, `_blue` and `_opacity`, each over its own channel.
    fn channels(&mut self, prefix: &str, color: Rgba) -> Rgba {
        let mut channel =
            |suffix: &str, current: f32| self.unit(&format!("{prefix}{suffix}")).unwrap_or(current);
        Rgba::new(
            channel(RED, color.r),
            channel(GREEN, color.g),
            channel(BLUE, color.b),
            channel(OPACITY, color.a),
        )
    }

    /// Everything but the colours, as a layer over the theme.
    fn layer(&mut self, platform: Platform) -> Layer {
        let own = platform.surface_key();
        let other = if own == MACOS_SURFACE_KEY {
            LINOWS_SURFACE_KEY
        } else {
            MACOS_SURFACE_KEY
        };
        let surface = [own, other].into_iter().find_map(|key| {
            let raw = self.value(key)?;
            let parsed = Surface::parse(raw);
            if parsed.is_none() {
                self.warnings.push(format!("{key}={raw} invalid"));
            }
            parsed
        });
        Layer {
            surface,
            blur_opacity: self.unit(BLUR_OPACITY_KEY),
            font_family: self
                .value(FONT_NAME_KEY)
                .filter(|name| !name.eq_ignore_ascii_case(SYSTEM_FONT))
                .map(str::to_string),
            font_size: self.positive(FONT_SIZE_KEY),
            border_width: self.non_negative(BORDER_WIDTH_KEY),
            radius: self.clamped(RADIUS_KEY, RADIUS_MAX),
            gap: self.clamped(GAP_KEY, GAP_MAX),
            ..Layer::default()
        }
    }
}

/// The id a fresh config resolves to on `platform`.
pub fn default_theme(platform: Platform) -> &'static str {
    platform.defaults().theme
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::THEME_KEY;

    fn entries(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn nowhere() -> std::path::PathBuf {
        std::env::temp_dir().join("look-themes-no-installed-themes")
    }

    /// A theme file resolved from disk. `test` keeps parallel tests apart.
    fn installed(test: &str, contents: &str) -> Resolved {
        installed_under(test, contents, Appearance::Dark, &[])
    }

    fn installed_under(
        test: &str,
        contents: &str,
        system: Appearance,
        config: &[(&str, &str)],
    ) -> Resolved {
        let dir = std::env::temp_dir().join(format!("look-themes-{test}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("mine")).expect("theme dir");
        std::fs::write(dir.join("mine/theme.toml"), contents).expect("theme file");
        let config = [&[(THEME_KEY, "mine")], config].concat();
        let resolved = resolve(&entries(&config), Platform::MacOs, system, &dir);
        let _ = std::fs::remove_dir_all(&dir);
        resolved
    }

    #[test]
    fn derived_tones_follow_the_users_text_opacity() {
        let resolved = resolve(
            &entries(&[("ui_font_opacity", "0.5")]),
            Platform::MacOs,
            Appearance::Dark,
            &nowhere(),
        );
        assert_eq!(resolved.colors.text.a, 0.5);
        assert_eq!(resolved.colors.text_secondary.a, 0.5);
        assert_eq!(resolved.colors.text_muted.a, 0.5);
    }

    #[test]
    fn a_named_tone_follows_the_users_text_opacity() {
        let resolved = resolve(
            &entries(&[(THEME_KEY, "catppuccin"), ("ui_font_opacity", "0.5")]),
            Platform::MacOs,
            Appearance::Dark,
            &nowhere(),
        );
        assert_eq!(resolved.colors.text_secondary.a, 0.5);
        assert!((resolved.colors.text_muted.a - 0.5 * MUTED_ALPHA_SCALE).abs() < f32::EPSILON);
    }

    #[test]
    fn a_message_follows_the_theme_until_the_theme_names_its_colours() {
        let theme = |contents| installed("message", contents);
        let plain = theme("[colors]\ntint = \"#00000080\"\ncontrol = \"#ffffff20\"\n");
        let named = theme("[message]\nbackground = \"#102030\"\ntext = \"#ffffff\"\n");
        let hidden = theme("[message]\nbackground = \"#ffffff00\"\ntext = \"#17191f\"\n");
        let mid_grey = theme("[message]\nbackground = \"#767676\"\ntext = \"#767676ff\"\n");

        assert!(reads_on(
            mid_grey.message.text,
            mid_grey.message.background.rgb()
        ));
        assert_eq!(hidden.message.background.a, 1.0);
        for text in [hidden.message.text, hidden.message.text_secondary] {
            assert!(reads_on(text, hidden.message.background.rgb()));
        }

        let lift = 32.0 / 255.0;
        assert_eq!(plain.message.background, Rgba::new(lift, lift, lift, 1.0));
        assert_eq!(plain.command.background, plain.message.background);
        assert_eq!(plain.command.panel, Rgba::new(0.0, 0.0, 0.0, 1.0));
        assert_eq!(plain.message.text, plain.colors.text);
        assert_eq!(plain.message.text_secondary, plain.colors.text_secondary);

        assert!(named.warnings.is_empty(), "{:?}", named.warnings);
        assert_eq!(named.message.background.b, 48.0 / 255.0);
        assert_eq!(named.message.border, named.colors.border);
        assert_eq!(named.message.text_secondary.r, SECONDARY_DIM);
        assert_ne!(named.colors.text, named.message.text);
    }

    #[test]
    fn a_selected_row_follows_the_theme_until_the_theme_names_its_look() {
        let theme = |contents| installed("select", contents);
        let plain = theme("");
        let bar = theme("[selection]\nstyle = \"bar\"\ntext = \"#ffffffff\"\n");
        let wrong = theme("[selection]\nstyle = \"glow\"\nborder = \"#ff0000\"\n");

        assert_eq!(plain.selection.style, SelectionStyle::Filled);
        assert_eq!(plain.selection.border, plain.colors.divider);
        assert_eq!(plain.selection.text, plain.colors.text);
        assert_eq!(plain.selection.text_muted, plain.colors.text_muted);

        assert!(bar.warnings.is_empty(), "{:?}", bar.warnings);
        assert_eq!(bar.selection.style, SelectionStyle::Bar);
        assert_eq!(bar.selection.border, bar.colors.accent);
        assert_eq!(bar.selection.text_muted.a, MUTED_ALPHA_SCALE);

        assert_eq!(wrong.selection.style, SelectionStyle::Filled);
        assert_eq!(wrong.selection.border, Rgba::new(1.0, 0.0, 0.0, 1.0));
        assert_eq!(wrong.warnings.len(), 1, "{:?}", wrong.warnings);
    }

    #[test]
    fn a_light_part_is_used_only_while_the_system_is_light() {
        let theme = |system| {
            installed_under(
                "light",
                "extends = \"kanagawa\"\n[background]\ngradient = [\"#000000\", \"#101010\"]\n[light.colors]\ntint = \"#ffffff\"\ntext = \"#111111\"\n",
                system,
                &[],
            )
        };
        let (dark, light) = (theme(Appearance::Dark), theme(Appearance::Light));

        assert!(light.warnings.is_empty(), "{:?}", light.warnings);
        assert_eq!(dark.appearance, Appearance::Dark);
        assert_eq!(light.appearance, Appearance::Light);
        assert_eq!(light.colors.tint.rgb(), [1.0; 3]);
        assert_eq!(light.colors.border, dark.colors.border);
        assert!(dark.gradient.is_some());
        assert!(light.gradient.is_none(), "its own tint replaces it");

        let single = |system| {
            resolve(
                &entries(&[(THEME_KEY, "kindle")]),
                Platform::MacOs,
                system,
                &nowhere(),
            )
        };
        assert_eq!(single(Appearance::Dark).appearance, Appearance::Light);
    }

    #[test]
    fn a_gradient_gives_way_to_a_tint_the_user_picks() {
        let contents = "[colors]\ntint = \"#20202080\"\n[background]\ngradient = [\"#202020\", \"#304050ff\"]\nangle = 135\n";
        let theme = |config| installed_under("gradient", contents, Appearance::Dark, config);

        let plain = theme(&[]).gradient.expect("gradient");
        assert_eq!(plain.angle, 135.0);
        assert_eq!(plain.colors[0].a, 128.0 / 255.0);
        assert_eq!(plain.colors[1].a, 1.0);

        let thinner = theme(&[("ui_tint_opacity", "0.2")])
            .gradient
            .expect("gradient");
        assert_eq!(thinner.colors[0].a, 0.2);
        assert!(theme(&[("ui_tint_red", "0.9")]).gradient.is_none());

        let one = installed("gradient-one", "[background]\ngradient = [\"#202020\"]\n");
        assert!(one.gradient.is_none());
        assert_eq!(one.warnings.len(), 1, "{:?}", one.warnings);
    }

    #[test]
    fn an_old_spelling_still_finds_its_theme() {
        let old = resolve(
            &entries(&[(THEME_KEY, "tokyoNight")]),
            Platform::MacOs,
            Appearance::Dark,
            &nowhere(),
        );
        assert_eq!(old.id, "tokyo-night");
        assert!(old.warnings.is_empty(), "{:?}", old.warnings);
    }

    #[test]
    fn an_unknown_name_falls_back_with_a_warning() {
        let unknown = resolve(
            &entries(&[(THEME_KEY, "nope")]),
            Platform::Linux,
            Appearance::Dark,
            &nowhere(),
        );
        assert_eq!(unknown.id, default_theme(Platform::Linux));
        assert_eq!(unknown.warnings, ["theme 'nope' not found"]);
    }

    #[test]
    fn either_platforms_blur_key_picks_the_surface() {
        let mac = resolve(
            &entries(&[(LINOWS_SURFACE_KEY, "soft")]),
            Platform::MacOs,
            Appearance::Dark,
            &nowhere(),
        );
        assert_eq!(mac.surface, Surface::Soft);
        let linux = resolve(
            &entries(&[(MACOS_SURFACE_KEY, "menu")]),
            Platform::Linux,
            Appearance::Dark,
            &nowhere(),
        );
        assert_eq!(linux.surface, Surface::Balanced);
    }

    #[test]
    fn a_zero_border_stays_and_an_infinite_size_is_ignored() {
        let resolved = resolve(
            &entries(&[(BORDER_WIDTH_KEY, "0"), (FONT_SIZE_KEY, "1e300")]),
            Platform::Linux,
            Appearance::Dark,
            &nowhere(),
        );
        assert_eq!(resolved.shape.border_width, 0.0);
        assert_eq!(resolved.font.size, FONT_SIZE);
        assert_eq!(resolved.warnings.len(), 1, "{:?}", resolved.warnings);
    }
}
