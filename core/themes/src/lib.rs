//! Themes as data. A theme file describes the whole look; the built-ins are
//! the same kind of file, compiled in. Core resolves every token, and each
//! app only decides how to draw what it is handed.

mod catalog;
mod color;
mod icons;
mod install;
mod layer;
mod platform;
mod resolve;

pub use catalog::{
    HIDDEN_THEMES_KEY, Listing, THEME_KEY, ThemeInfo, canonical_id, list, themes_dir,
};
pub use color::Rgba;
pub use icons::{ICONS, Icon, IconWeight};
pub use install::{check, install};
pub use platform::{Appearance, CUSTOM, Platform, SelectionStyle, Surface};
pub use resolve::{
    Colors, Command, Font, Gradient, Icons, Message, Resolved, Selection, Shape, Syntax,
    default_theme, resolve,
};
