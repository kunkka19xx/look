//! Everything the linows launcher does that is not drawing.
//!
//! Search, launching, clipboard, controls, config, health: the gpui shell
//! calls into here, so none of it is tied to the drawing layer. The crate owns
//! no window and no event loop; what it needs from the shell goes through
//! [`host`].

pub mod answers;
pub mod autostart;
pub mod calc;
pub mod cli_path;
pub mod clipboard;
pub mod clipimage;
pub mod clipsecret;
pub mod config;
pub mod connectors;
pub mod consts;
pub mod crash;
pub mod files;
pub mod geometry;
pub mod health;
pub mod highlight;
pub mod host;
pub mod hotkey;
pub mod launch;
pub mod launch_query;
pub mod lookbook;
pub mod lunar;
pub mod music;
pub mod netspeed;
pub mod nowplaying;
pub mod paste;
pub mod platform;
pub mod process;
pub mod qactions;
pub mod query_retention;
pub mod search;
pub mod shell;
pub mod sources;
pub mod sources_watch;
pub mod startup;
pub mod state;
pub mod sysinfo;
pub mod todo;
pub mod tools;
pub mod translate;
pub mod trash;
pub mod update;
pub mod weather;
pub mod weburl;

// The shells spell their request and reply types with these, so one import
// serves both instead of each pinning the core crates again.
pub use look_answers;
pub use look_calc;
pub use look_engine;
pub use look_lunar;
pub use look_markdown;
pub use look_matching;
pub use look_netspeed;
pub use look_qactions;
pub use look_snow;
pub use look_sources;
pub use look_storage;
pub use look_todo;
pub use look_tools;

/// The release version: the tag in CI, the workspace version otherwise (build.rs).
pub const APP_VERSION: &str = env!("APP_VERSION");

// Kept SQLite connections for the small reads and writes the shell makes while
// typing or picking a row (URL history, usage). Separate read/write slots in
// WAL mode so a lookup never waits behind a write.
static KEPT_READS: look_storage::KeptStore = look_storage::KeptStore::new();
static KEPT_WRITES: look_storage::KeptStore = look_storage::KeptStore::new();

pub(crate) fn kept_read<R>(
    f: impl FnOnce(&look_storage::SqliteStore) -> look_storage::StorageResult<R>,
) -> Option<R> {
    KEPT_READS.with(state::default_db_path(), f)
}

pub(crate) fn kept_write<R>(
    f: impl FnOnce(&look_storage::SqliteStore) -> look_storage::StorageResult<R>,
) -> Option<R> {
    KEPT_WRITES.with(state::default_db_path(), f)
}
