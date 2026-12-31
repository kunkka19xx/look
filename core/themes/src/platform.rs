use serde::Serialize;

use crate::color::Rgba;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    MacOs,
    Linux,
    Windows,
}

impl Platform {
    pub const ALL: [Platform; 3] = [Platform::MacOs, Platform::Linux, Platform::Windows];

    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Platform::MacOs
        } else if cfg!(target_os = "windows") {
            Platform::Windows
        } else {
            Platform::Linux
        }
    }

    /// The table a theme file keeps this platform's values under.
    pub fn key(self) -> &'static str {
        match self {
            Platform::MacOs => "macos",
            Platform::Linux => "linux",
            Platform::Windows => "windows",
        }
    }

    /// The config key this platform's settings write the surface style to.
    pub(crate) fn surface_key(self) -> &'static str {
        match self {
            Platform::MacOs => MACOS_SURFACE_KEY,
            Platform::Linux | Platform::Windows => LINOWS_SURFACE_KEY,
        }
    }

    pub(crate) fn defaults(self) -> &'static Defaults {
        match self {
            Platform::MacOs => &MACOS,
            Platform::Linux => &LINUX,
            Platform::Windows => &WINDOWS,
        }
    }
}

pub(crate) const MACOS_SURFACE_KEY: &str = "ui_blur_material";
pub(crate) const LINOWS_SURFACE_KEY: &str = "ui_blur_style";

/// A theme value that is one word out of a few.
pub(crate) trait Choice: Copy + 'static {
    const ALL: &'static [Self];

    fn key(self) -> &'static str;

    /// In any case.
    fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        Self::ALL
            .iter()
            .copied()
            .find(|choice| choice.key().eq_ignore_ascii_case(value))
    }
}

/// What a theme asks of the window behind it. Each app decides how to draw
/// it: a visual effect material on macOS, compositor blur on Linux, Mica or
/// Acrylic on Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Surface {
    HighContrast,
    Balanced,
    Soft,
    Subtle,
    Glass,
}

impl Choice for Surface {
    const ALL: &'static [Self] = &[
        Surface::HighContrast,
        Surface::Balanced,
        Surface::Soft,
        Surface::Subtle,
        Surface::Glass,
    ];

    fn key(self) -> &'static str {
        match self {
            Surface::HighContrast => "high_contrast",
            Surface::Balanced => "balanced",
            Surface::Soft => "soft",
            Surface::Subtle => "subtle",
            Surface::Glass => "glass",
        }
    }

    /// Also the macOS material standing for a style.
    fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        Self::ALL.iter().copied().find(|surface| {
            surface.key().eq_ignore_ascii_case(value)
                || surface.material().eq_ignore_ascii_case(value)
        })
    }
}

impl Surface {
    /// The macOS material each style is drawn with, which `ui_blur_material`
    /// has always been written as.
    fn material(self) -> &'static str {
        match self {
            Surface::HighContrast => "hudWindow",
            Surface::Balanced => "menu",
            Surface::Soft => "sidebar",
            Surface::Subtle => "underWindowBackground",
            Surface::Glass => "liquidGlass",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    Dark,
    Light,
}

impl Choice for Appearance {
    const ALL: &'static [Self] = &[Appearance::Dark, Appearance::Light];

    fn key(self) -> &'static str {
        match self {
            Appearance::Dark => "dark",
            Appearance::Light => "light",
        }
    }
}

/// How the selected row stands out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionStyle {
    #[default]
    Filled,
    /// A border with nothing behind the row.
    Outline,
    /// Filled, with a bar down the leading edge.
    Bar,
}

impl Choice for SelectionStyle {
    const ALL: &'static [Self] = &[
        SelectionStyle::Filled,
        SelectionStyle::Outline,
        SelectionStyle::Bar,
    ];

    fn key(self) -> &'static str {
        match self {
            SelectionStyle::Filled => "filled",
            SelectionStyle::Outline => "outline",
            SelectionStyle::Bar => "bar",
        }
    }
}

/// Generic family names a theme may use instead of a font's own name.
pub(crate) const SANS: &str = "sans";
pub(crate) const SERIF: &str = "serif";
pub(crate) const MONO: &str = "mono";

pub(crate) struct Fonts {
    pub sans: &'static str,
    pub serif: &'static str,
    pub mono: &'static str,
}

impl Fonts {
    /// The family to draw `family` with: a generic name mapped, anything else
    /// taken as the font's own name.
    pub fn named(&self, family: &str) -> String {
        match family.to_ascii_lowercase().as_str() {
            SANS => self.sans,
            SERIF => self.serif,
            MONO => self.mono,
            _ => family,
        }
        .to_string()
    }
}

/// What a platform falls back to for anything no theme says: the Custom look,
/// and the alpha a `#rrggbb` colour gets.
pub(crate) struct Defaults {
    /// Where an empty or unknown `ui_theme` lands.
    pub theme: &'static str,
    pub tint: Rgba,
    pub text: Rgba,
    pub border: Rgba,
    /// None derives it from the selection colour.
    pub divider: Option<Rgba>,
    pub divider_alpha: f32,
    pub fonts: Fonts,
    pub border_width: f32,
}

/// The same on every platform.
pub(crate) const PANEL: Rgba = Rgba::new(0.10, 0.10, 0.12, 0.30);
pub(crate) const CONTROL: Rgba = Rgba::new(0.18, 0.18, 0.20, 0.30);
pub(crate) const SELECTION: Rgba = Rgba::new(0.50, 0.50, 0.58, 0.25);
pub(crate) const SUCCESS: Rgba = Rgba::new(0.65, 0.90, 0.62, 1.0);
pub(crate) const WARNING: Rgba = Rgba::new(0.96, 0.86, 0.66, 1.0);
pub(crate) const DANGER: Rgba = Rgba::new(0.94, 0.50, 0.55, 1.0);
pub(crate) const OPAQUE: f32 = 1.0;
const SYNTAX_CHANNEL_MAX: f32 = 255.0;
const fn syntax(r: u8, g: u8, b: u8) -> Rgba {
    Rgba::new(
        r as f32 / SYNTAX_CHANNEL_MAX,
        g as f32 / SYNTAX_CHANNEL_MAX,
        b as f32 / SYNTAX_CHANNEL_MAX,
        OPAQUE,
    )
}
/// Keyword, string, comment, number.
pub(crate) const SYNTAX: [Rgba; 4] = [
    syntax(209, 125, 201),
    syntax(232, 168, 107),
    syntax(115, 120, 115),
    syntax(140, 199, 214),
];
pub(crate) const SURFACE: Surface = Surface::HighContrast;
pub(crate) const BLUR_OPACITY: f32 = 0.95;
pub(crate) const FONT_SIZE: f32 = 14.0;
pub(crate) const RADIUS: f32 = 1.5;
pub(crate) const RADIUS_MAX: f32 = 2.5;
pub(crate) const GAP: f32 = 7.0;
pub(crate) const GAP_MAX: f32 = 24.0;

/// The theme with no file: the defaults and the user's own keys.
pub const CUSTOM: &str = "custom";
const LINOWS_DEFAULT_THEME: &str = "kanagawa";

const MACOS: Defaults = Defaults {
    theme: CUSTOM,
    tint: Rgba::new(0.08, 0.10, 0.12, 0.55),
    text: Rgba::new(0.96, 0.96, 0.98, 0.96),
    border: Rgba::new(1.0, 1.0, 1.0, 0.12),
    divider: Some(Rgba::new(0.40, 0.40, 0.44, 0.20)),
    divider_alpha: 0.20,
    fonts: Fonts {
        sans: "SF Pro Text",
        serif: "Charter",
        mono: "SF Mono",
    },
    border_width: 1.0,
};

/// Custom on linows has always borrowed Kanagawa's tint, text and border.
const LINUX: Defaults = Defaults {
    theme: LINOWS_DEFAULT_THEME,
    tint: Rgba::new(0.09, 0.09, 0.11, 0.96),
    text: Rgba::new(0.94, 0.85, 0.57, 0.96),
    border: Rgba::new(0.86, 0.84, 0.73, 0.5),
    divider: None,
    divider_alpha: 0.32,
    fonts: Fonts {
        sans: "Adwaita Sans",
        serif: "Noto Serif",
        mono: "Adwaita Mono",
    },
    border_width: 2.0,
};

const WINDOWS: Defaults = Defaults {
    fonts: Fonts {
        sans: "Segoe UI",
        serif: "Noto Serif",
        mono: "Cascadia Code",
    },
    ..LINUX
};
