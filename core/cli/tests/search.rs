//! Runs the built binary against a scratch database, as a client would.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use look_engine::QueryEngine;
use look_engine::config_path::ENV_CONFIG_PATH;
use look_engine::db_path::ENV_DB_PATH;
use look_storage::SqliteStore;

const DB_FILE: &str = "look.db";

/// A folder of its own per test, removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("looki-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create the scratch folder");
        Self(dir)
    }

    fn seeded(name: &str) -> Self {
        let scratch = Self::new(name);
        SqliteStore::open(scratch.db())
            .and_then(|mut store| store.replace_candidates(&QueryEngine::demo_candidates()))
            .expect("seed the scratch database");
        scratch
    }

    fn db(&self) -> PathBuf {
        self.0.join(DB_FILE)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The home is the scratch folder too, so nothing of the person running the
/// tests (config, sources) reaches the answer.
fn looki(home: &Path, db: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_looki"))
        .args(args)
        .env(ENV_DB_PATH, db)
        .env(ENV_CONFIG_PATH, home.join("config"))
        .env("HOME", home)
        .env("USERPROFILE", home)
        .output()
        .expect("run looki")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The outside shape of a result. A change here breaks clients, so it has to
/// be made on purpose, with the protocol number.
#[test]
fn a_json_result_keeps_its_shape() {
    let scratch = Scratch::seeded("json");
    let out = looki(
        &scratch.0,
        &scratch.db(),
        &["search", "safari", "--json", "--limit", "1"],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));

    let mut answer: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid json");
    // The score moves with every ranking change; only its type is fixed.
    let score = answer["results"][0]
        .as_object_mut()
        .and_then(|result| result.remove("score"))
        .expect("a score");
    assert!(score.is_i64());
    assert_eq!(
        answer,
        serde_json::json!({
            "results": [{
                "id": "app:safari",
                "kind": "app",
                "title": "Safari",
                "subtitle": "/Applications/Safari.app",
                "path": "/Applications/Safari.app",
                "action": { "type": "open", "path": "/Applications/Safari.app" },
            }]
        })
    );
}

#[test]
fn a_plain_search_prints_a_line_per_result() {
    let scratch = Scratch::seeded("plain");
    let out = looki(
        &scratch.0,
        &scratch.db(),
        &["search", "safari", "--limit", "1"],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "app\tSafari\t/Applications/Safari.app\n");
}

#[test]
fn a_missing_index_is_an_error_and_is_not_created() {
    let scratch = Scratch::new("missing");
    let out = looki(&scratch.0, &scratch.db(), &["search", "safari"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("no index at"));
    assert!(!scratch.db().exists());
}

#[test]
fn a_json_search_answers_a_failure_as_json_too() {
    let scratch = Scratch::new("missing-json");
    let out = looki(&scratch.0, &scratch.db(), &["search", "safari", "--json"]);
    assert_eq!(out.status.code(), Some(1));

    let answer: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid json");
    assert_eq!(answer["error"]["code"], "no_index");
    assert!(
        answer["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("no index at"))
    );
}

#[test]
fn bad_usage_exits_with_two() {
    let scratch = Scratch::new("usage");
    let out = looki(&scratch.0, &scratch.db(), &["serch"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("usage: looki"));
}

#[test]
fn version_names_look_and_its_license() {
    let scratch = Scratch::new("version");
    let out = looki(&scratch.0, &scratch.db(), &["version"]);
    let printed = text(&out.stdout);
    assert!(printed.starts_with(concat!("looki ", env!("CARGO_PKG_VERSION"))));
    assert!(printed.contains("protocol 1"));
    assert!(printed.contains("GPL-3.0-or-later"));
    assert!(printed.contains("github.com/kunkka19xx/look"));
}

#[test]
fn version_as_json_carries_what_a_client_checks() {
    let scratch = Scratch::new("version-json");
    let out = looki(&scratch.0, &scratch.db(), &["version", "--json"]);
    let answer: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid json");
    assert_eq!(
        answer,
        serde_json::json!({
            "name": "looki",
            "version": env!("CARGO_PKG_VERSION"),
            "protocol": 1,
            "license": "GPL-3.0-or-later",
            "repository": "https://github.com/kunkka19xx/look",
        })
    );
}
