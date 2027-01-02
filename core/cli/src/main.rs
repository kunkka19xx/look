//! looki: command line access to Look's engine, for programs that want its
//! search without its window.
//!
//! A command is a module with its own `parse` and `run`, plus one line each in
//! `Command`, `parse`, `run` and `USAGE` below.

mod engine;
mod error;
mod search;
mod serve;
mod version;

use std::process::ExitCode;

use error::CliError;
use search::SearchArgs;

const USAGE: &str = "\
usage: looki <command>

  search <query> [--limit N] [--json]   ranked results for a query
  serve                                 answer searches read from stdin, one JSON per line
  version [--json]                      version, license and protocol
  help                                  this text";

#[derive(Debug, PartialEq)]
enum Command {
    Search(SearchArgs),
    Serve,
    Version { json: bool },
    Help,
}

impl Command {
    /// Whether a failure is also answered as a JSON object on stdout.
    fn json(&self) -> bool {
        match self {
            Self::Search(args) => args.json,
            Self::Serve => true,
            Self::Version { json } => *json,
            Self::Help => false,
        }
    }
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Command, CliError> {
    let Some(command) = args.next() else {
        return Err(CliError::Usage("no command given".into()));
    };
    match command.as_str() {
        "search" => search::parse(args).map(Command::Search),
        "serve" => serve::parse(args).map(|()| Command::Serve),
        "version" | "--version" | "-V" => {
            version::parse(args).map(|json| Command::Version { json })
        }
        "help" | "--help" | "-h" => Ok(Command::Help),
        other => Err(CliError::Usage(format!("unknown command: {other}"))),
    }
}

fn run(command: &Command) -> Result<(), CliError> {
    match command {
        Command::Search(args) => search::run(args),
        Command::Serve => serve::run(),
        Command::Version { json } => {
            version::run(*json);
            Ok(())
        }
        Command::Help => {
            println!("{USAGE}");
            Ok(())
        }
    }
}

fn main() -> ExitCode {
    let command = match parse(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(problem) => {
            eprintln!("looki: {problem}\n\n{USAGE}");
            return ExitCode::from(problem.exit_code());
        }
    };
    match run(&command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("looki: {problem}");
            if command.json() {
                println!("{}", problem.to_json());
            }
            ExitCode::from(problem.exit_code())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use search::DEFAULT_LIMIT;

    fn parsed(line: &str) -> Result<Command, CliError> {
        parse(line.split_whitespace().map(str::to_string))
    }

    #[test]
    fn a_search_takes_its_words_and_options_in_any_order() {
        assert_eq!(
            parsed("search --json fire fox --limit 5"),
            Ok(Command::Search(SearchArgs {
                query: "fire fox".into(),
                limit: 5,
                json: true,
            }))
        );
    }

    #[test]
    fn a_search_defaults_to_plain_text_and_the_usual_limit() {
        assert_eq!(
            parsed("search fire"),
            Ok(Command::Search(SearchArgs {
                query: "fire".into(),
                limit: DEFAULT_LIMIT,
                json: false,
            }))
        );
    }

    #[test]
    fn a_double_dash_ends_the_options() {
        assert_eq!(
            parsed("search -- --json"),
            Ok(Command::Search(SearchArgs {
                query: "--json".into(),
                limit: DEFAULT_LIMIT,
                json: false,
            }))
        );
    }

    #[test]
    fn serve_takes_no_options() {
        assert_eq!(parsed("serve"), Ok(Command::Serve));
        assert!(matches!(parsed("serve --json"), Err(CliError::Usage(_))));
    }

    #[test]
    fn version_takes_json_and_nothing_else() {
        assert_eq!(parsed("version"), Ok(Command::Version { json: false }));
        assert_eq!(
            parsed("version --json"),
            Ok(Command::Version { json: true })
        );
        assert!(parsed("version extra").is_err());
    }

    #[test]
    fn bad_input_is_a_usage_error() {
        for line in [
            "",
            "serch fire",
            "search",
            "search fire --limit",
            "search fire --limit many",
            "search fire --jsno",
        ] {
            assert!(
                matches!(parsed(line), Err(CliError::Usage(_))),
                "accepted: {line}"
            );
        }
    }
}
