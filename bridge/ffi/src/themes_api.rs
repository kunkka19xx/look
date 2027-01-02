//! Themes for the macOS shell, over `look_themes`. Both calls take the config's
//! key/value map as a JSON object.

use std::collections::HashMap;
use std::os::raw::c_char;
use std::path::PathBuf;

use look_themes::{Appearance, Platform};
use serde::Serialize;

use crate::state::{cstr_to_string, home_dir, json_cstring_or_null};

fn answer<T: Serialize>(
    entries_json: *const c_char,
    ask: impl Fn(&HashMap<String, String>, Platform, &PathBuf) -> T,
) -> *mut c_char {
    let entries = serde_json::from_str(&cstr_to_string(entries_json)).unwrap_or_default();
    let dir = home_dir()
        .map(|home| look_themes::themes_dir(&home))
        .unwrap_or_default();
    json_cstring_or_null(serde_json::to_string(&ask(&entries, Platform::MacOs, &dir)).ok())
}

pub(crate) fn look_themes_json_impl(entries_json: *const c_char) -> *mut c_char {
    answer(entries_json, |entries, platform, dir| {
        look_themes::list(entries, platform, dir)
    })
}

pub(crate) fn look_theme_resolve_json_impl(
    entries_json: *const c_char,
    system_is_light: bool,
) -> *mut c_char {
    let system = if system_is_light {
        Appearance::Light
    } else {
        Appearance::Dark
    };
    answer(entries_json, |entries, platform, dir| {
        look_themes::resolve(entries, platform, system, dir)
    })
}
