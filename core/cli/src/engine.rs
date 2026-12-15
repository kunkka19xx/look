//! Opens the index the app keeps. Every command that reads it comes through here.

use look_engine::QueryEngine;
use look_engine::db_path::default_db_path;

use crate::error::CliError;

pub fn open() -> Result<QueryEngine, CliError> {
    let path = default_db_path();
    // Opening a missing database would create an empty one in its place.
    if !path.exists() {
        return Err(CliError::NoIndex(path));
    }
    QueryEngine::from_sqlite(&path).map_err(|err| CliError::IndexUnreadable {
        path,
        reason: err.to_string(),
    })
}
