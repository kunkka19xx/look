//! Opens the index the app keeps. Every command that reads it comes through here.

use std::path::{Path, PathBuf};

use look_engine::QueryEngine;
use look_engine::db_path::default_db_path;

use crate::error::CliError;

pub fn path() -> PathBuf {
    default_db_path()
}

pub fn open() -> Result<QueryEngine, CliError> {
    open_at(&path())
}

/// Opening a missing database would create an empty one in its place.
pub fn require(path: &Path) -> Result<(), CliError> {
    if path.exists() {
        Ok(())
    } else {
        Err(CliError::NoIndex(path.to_path_buf()))
    }
}

pub fn open_at(path: &Path) -> Result<QueryEngine, CliError> {
    require(path)?;
    QueryEngine::from_sqlite(path).map_err(|err| CliError::IndexUnreadable {
        path: path.to_path_buf(),
        reason: err.to_string(),
    })
}
