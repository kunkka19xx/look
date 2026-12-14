//! looki: command line access to Look's engine, for programs that want its
//! search without its window.

use std::process::ExitCode;

use look_engine::QueryEngine;
use look_engine::db_path::default_db_path;

/// What a client checks. Goes up only when an existing command or field
/// changes meaning; new commands and new fields leave it alone.
const PROTOCOL_VERSION: u32 = 1;
const DEFAULT_LIMIT: usize = 40;
const EXIT_FAILED: u8 = 1;
const EXIT_USAGE: u8 = 2;

const USAGE: &str = "\
usage: looki <command>

  search <query> [--limit N] [--json]   ranked results for a query
  version                               version, license and protocol
  help                                  this text";

#[derive(Debug, PartialEq)]
enum Command {
    Search {
        query: String,
        limit: usize,
        json: bool,
    },
    Version,
    Help,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Command, String> {
    let Some(command) = args.next() else {
        return Err("no command given".into());
    };
    match command.as_str() {
        "search" => parse_search(args),
        "version" | "--version" | "-V" => Ok(Command::Version),
        "help" | "--help" | "-h" => Ok(Command::Help),
        other => Err(format!("unknown command: {other}")),
    }
}

fn parse_search(mut args: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut words = Vec::new();
    let mut limit = DEFAULT_LIMIT;
    let mut json = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--json" => json = true,
            "--limit" => {
                let value = args.next().ok_or("--limit needs a number")?;
                limit = value
                    .parse()
                    .map_err(|_| format!("--limit needs a number, got {value}"))?;
            }
            // Everything after it is the query, dashes and all.
            "--" => words.extend(args.by_ref()),
            flag if flag.starts_with("--") => return Err(format!("unknown option: {flag}")),
            _ => words.push(arg),
        }
    }
    if words.is_empty() {
        return Err("search needs a query".into());
    }
    Ok(Command::Search {
        query: words.join(" "),
        limit,
        json,
    })
}

fn search(query: &str, limit: usize, json: bool) -> Result<(), String> {
    let path = default_db_path();
    // Opening a missing database would create an empty one in its place.
    if !path.exists() {
        return Err(format!(
            "no index at {}: open Look once to build it",
            path.display()
        ));
    }
    let engine = QueryEngine::from_sqlite(&path)
        .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    let results = engine.search(query, limit);
    if json {
        println!("{}", serde_json::json!({ "results": results }));
    } else {
        for result in &results {
            println!("{}\t{}\t{}", result.kind, result.title, result.path);
        }
    }
    Ok(())
}

fn version() {
    println!(
        "looki {} (protocol {PROTOCOL_VERSION})",
        env!("CARGO_PKG_VERSION")
    );
    println!("Part of Look, {}", env!("CARGO_PKG_REPOSITORY"));
    println!("License {}", env!("CARGO_PKG_LICENSE"));
}

fn main() -> ExitCode {
    let command = match parse(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(problem) => {
            eprintln!("looki: {problem}\n\n{USAGE}");
            return ExitCode::from(EXIT_USAGE);
        }
    };
    let done = match command {
        Command::Search { query, limit, json } => search(&query, limit, json),
        Command::Version => {
            version();
            Ok(())
        }
        Command::Help => {
            println!("{USAGE}");
            Ok(())
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("looki: {problem}");
            ExitCode::from(EXIT_FAILED)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Result<Command, String> {
        parse(line.split_whitespace().map(str::to_string))
    }

    #[test]
    fn a_search_takes_its_words_and_options_in_any_order() {
        assert_eq!(
            parsed("search --json fire fox --limit 5"),
            Ok(Command::Search {
                query: "fire fox".into(),
                limit: 5,
                json: true,
            })
        );
    }

    #[test]
    fn a_search_defaults_to_plain_text_and_the_usual_limit() {
        assert_eq!(
            parsed("search fire"),
            Ok(Command::Search {
                query: "fire".into(),
                limit: DEFAULT_LIMIT,
                json: false,
            })
        );
    }

    #[test]
    fn a_double_dash_ends_the_options() {
        assert_eq!(
            parsed("search -- --json"),
            Ok(Command::Search {
                query: "--json".into(),
                limit: DEFAULT_LIMIT,
                json: false,
            })
        );
    }

    #[test]
    fn bad_input_is_refused() {
        assert!(parsed("").is_err());
        assert!(parsed("serch fire").is_err());
        assert!(parsed("search").is_err());
        assert!(parsed("search fire --limit").is_err());
        assert!(parsed("search fire --limit many").is_err());
        assert!(parsed("search fire --jsno").is_err());
    }
}
