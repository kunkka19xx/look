//! What the test files share: a scratch database and the binary under test.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use look_engine::QueryEngine;
use look_engine::config_path::ENV_CONFIG_PATH;
use look_engine::db_path::ENV_DB_PATH;
use look_storage::SqliteStore;

const DB_FILE: &str = "look.db";

/// A folder of its own per test, removed when the test ends.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("looki-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create the scratch folder");
        Self(dir)
    }

    pub fn seeded(name: &str) -> Self {
        let scratch = Self::new(name);
        SqliteStore::open(scratch.db())
            .and_then(|mut store| store.replace_candidates(&QueryEngine::demo_candidates()))
            .expect("seed the scratch database");
        scratch
    }

    pub fn db(&self) -> PathBuf {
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
pub fn command(home: &Path, db: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_looki"));
    command
        .env(ENV_DB_PATH, db)
        .env(ENV_CONFIG_PATH, home.join("config"))
        .env("HOME", home)
        .env("USERPROFILE", home);
    command
}

pub fn looki(home: &Path, db: &Path, args: &[&str]) -> Output {
    command(home, db).args(args).output().expect("run looki")
}

pub fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}
