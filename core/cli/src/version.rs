//! Who is answering: the name, version, license and protocol a client checks.
//! `looki version` prints it and `serve` opens with it.

use crate::error::CliError;

/// Goes up only when an existing command or field changes meaning; new
/// commands and new fields leave it alone.
const PROTOCOL_VERSION: u32 = 1;
const NAME: &str = env!("CARGO_PKG_NAME");
const VERSION: &str = env!("CARGO_PKG_VERSION");
const LICENSE: &str = env!("CARGO_PKG_LICENSE");
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

pub fn parse(args: impl Iterator<Item = String>) -> Result<bool, CliError> {
    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            other => return Err(CliError::Usage(format!("unknown option: {other}"))),
        }
    }
    Ok(json)
}

pub fn to_json() -> serde_json::Value {
    serde_json::json!({
        "name": NAME,
        "version": VERSION,
        "protocol": PROTOCOL_VERSION,
        "license": LICENSE,
        "repository": REPOSITORY,
    })
}

pub fn run(json: bool) {
    if json {
        println!("{}", to_json());
    } else {
        println!("{NAME} {VERSION} (protocol {PROTOCOL_VERSION})");
        println!("Part of Look, {REPOSITORY}");
        println!("License {LICENSE}");
    }
}
