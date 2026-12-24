//! What can go wrong, with a code a client can match on. One-shot commands
//! and `serve` answer with the same codes.

use std::fmt;
use std::path::PathBuf;

const EXIT_FAILED: u8 = 1;
const EXIT_USAGE: u8 = 2;

#[derive(Debug, PartialEq)]
pub enum CliError {
    Usage(String),
    NoIndex(PathBuf),
    IndexUnreadable { path: PathBuf, reason: String },
}

impl CliError {
    /// Part of the protocol: a code keeps its meaning once it has shipped.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Usage(_) => "usage",
            Self::NoIndex(_) => "no_index",
            Self::IndexUnreadable { .. } => "index_unreadable",
        }
    }

    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_) => EXIT_USAGE,
            Self::NoIndex(_) | Self::IndexUnreadable { .. } => EXIT_FAILED,
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "error": { "code": self.code(), "message": self.to_string() }
        })
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(problem) => f.write_str(problem),
            Self::NoIndex(path) => {
                write!(
                    f,
                    "no index at {}: open Look once to build it",
                    path.display()
                )
            }
            Self::IndexUnreadable { path, reason } => {
                write!(f, "cannot read {}: {reason}", path.display())
            }
        }
    }
}
