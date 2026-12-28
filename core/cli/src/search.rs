//! `looki search`: the ranked results the launcher shows for a plain query.

use crate::engine;
use crate::error::CliError;

pub const DEFAULT_LIMIT: usize = 40;

#[derive(Debug, PartialEq)]
pub struct SearchArgs {
    pub query: String,
    pub limit: usize,
    pub json: bool,
}

pub fn parse(mut args: impl Iterator<Item = String>) -> Result<SearchArgs, CliError> {
    let mut words = Vec::new();
    let mut limit = DEFAULT_LIMIT;
    let mut json = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--json" => json = true,
            "--limit" => {
                let value = args
                    .next()
                    .ok_or_else(|| CliError::Usage("--limit needs a number".into()))?;
                limit = value
                    .parse()
                    .map_err(|_| CliError::Usage(format!("--limit needs a number, got {value}")))?;
            }
            // Everything after it is the query, dashes and all.
            "--" => words.extend(args.by_ref()),
            flag if flag.starts_with("--") => {
                return Err(CliError::Usage(format!("unknown option: {flag}")));
            }
            _ => words.push(arg),
        }
    }
    if words.is_empty() {
        return Err(CliError::Usage("search needs a query".into()));
    }
    Ok(SearchArgs {
        query: words.join(" "),
        limit,
        json,
    })
}

pub fn run(args: &SearchArgs) -> Result<(), CliError> {
    let results = engine::open()?.search(&args.query, args.limit);
    if args.json {
        println!("{}", serde_json::json!({ "results": results }));
    } else {
        for result in &results {
            println!("{}\t{}\t{}", result.kind, result.title, result.path);
        }
    }
    Ok(())
}
