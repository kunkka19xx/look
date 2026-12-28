//! `looki serve`: one process, many searches. A client writes one JSON request
//! per line on stdin and reads one JSON answer per line on stdout, in order.
//! The process ends when stdin closes.

use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use look_engine::QueryEngine;
use look_engine::config::RuntimeConfig;
use look_storage::{SqliteStore, StorageError};
use serde_json::{Value, json};

use crate::engine;
use crate::error::CliError;
use crate::search::DEFAULT_LIMIT;
use crate::version;

const METHOD_SEARCH: &str = "search";
const METHOD_RELOAD: &str = "reload";

const KEY_ID: &str = "id";
const KEY_METHOD: &str = "method";
const KEY_PARAMS: &str = "params";
const KEY_QUERY: &str = "query";
const KEY_LIMIT: &str = "limit";
const KEY_RESULT: &str = "result";
const KEY_ERROR: &str = "error";

pub fn parse(mut args: impl Iterator<Item = String>) -> Result<(), CliError> {
    match args.next() {
        None => Ok(()),
        Some(other) => Err(CliError::Usage(format!("unknown option: {other}"))),
    }
}

/// SQLite in WAL mode appends here, so a write by the app can leave the
/// database file itself untouched.
const WAL_SUFFIX: &str = "-wal";

/// What a file looked like when last seen: when it changed and how long it was.
/// This sees a database replaced at the same path (deleted and recreated, or a
/// retargeted symlink), which `data_version` on a held connection cannot.
type FileStamp = Option<(SystemTime, u64)>;

fn stamp(path: &Path) -> FileStamp {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn wal_path(db: &Path) -> PathBuf {
    let mut name = db.as_os_str().to_owned();
    name.push(WAL_SUFFIX);
    PathBuf::from(name)
}

/// What the held connection last saw: the file stamps and its change count.
struct Seen {
    stamps: [FileStamp; 2],
    version: i64,
}

/// The engine, and a connection kept open beside it to tell when the app wrote.
struct Index {
    path: PathBuf,
    engine: QueryEngine,
    watch: SqliteStore,
    seen: Seen,
}

impl Index {
    fn open() -> Result<Self, CliError> {
        let path = engine::path();
        engine::require(&path)?;
        let stamps = Self::stamps(&path);
        let watch = Self::watch(&path)?;
        let version = Self::version(&path, &watch)?;
        let engine = engine::open_at(&path)?;
        Ok(Self {
            path,
            engine,
            watch,
            seen: Seen { stamps, version },
        })
    }

    fn stamps(path: &Path) -> [FileStamp; 2] {
        [stamp(path), stamp(&wal_path(path))]
    }

    fn watch(path: &Path) -> Result<SqliteStore, CliError> {
        SqliteStore::open(path).map_err(|err| Self::unreadable(path, err))
    }

    fn version(path: &Path, watch: &SqliteStore) -> Result<i64, CliError> {
        watch
            .data_version()
            .map_err(|err| Self::unreadable(path, err))
    }

    fn unreadable(path: &Path, err: StorageError) -> CliError {
        CliError::IndexUnreadable {
            path: path.to_path_buf(),
            reason: err.to_string(),
        }
    }

    /// The stamps and version are read before the load, so a write that lands
    /// during it shows up as a change on the next request. The connection is
    /// opened again, so a database replaced on disk is followed.
    fn reload(&mut self) -> Result<(), CliError> {
        RuntimeConfig::invalidate_cache();
        engine::require(&self.path)?;
        let stamps = Self::stamps(&self.path);
        let watch = Self::watch(&self.path)?;
        let version = Self::version(&self.path, &watch)?;
        self.engine = engine::open_at(&self.path)?;
        self.watch = watch;
        self.seen = Seen { stamps, version };
        Ok(())
    }

    /// Reloads when the file at this path was replaced, or when another
    /// connection committed.
    fn refresh(&mut self) -> Result<(), CliError> {
        engine::require(&self.path)?;
        if Self::stamps(&self.path) != self.seen.stamps {
            return self.reload();
        }
        let version = Self::version(&self.path, &self.watch)?;
        if version == self.seen.version {
            return Ok(());
        }
        self.reload()
    }
}

struct Request {
    id: Value,
    method: String,
    params: Value,
}

/// A request that cannot be read still gets an answer, under whatever id it carried.
fn read_request(line: &[u8]) -> Result<Request, (Value, CliError)> {
    let value: Value = serde_json::from_slice(line)
        .map_err(|err| (Value::Null, CliError::BadJson(err.to_string())))?;
    let Value::Object(mut fields) = value else {
        let problem = "a request is a JSON object".to_string();
        return Err((Value::Null, CliError::BadJson(problem)));
    };
    let id = fields.remove(KEY_ID).unwrap_or(Value::Null);
    let method = match fields.remove(KEY_METHOD) {
        Some(Value::String(method)) => method,
        _ => {
            let problem = format!("a request needs a string \"{KEY_METHOD}\"");
            return Err((id, CliError::BadJson(problem)));
        }
    };
    let params = fields.remove(KEY_PARAMS).unwrap_or(Value::Null);
    Ok(Request { id, method, params })
}

fn search_params(params: &Value) -> Result<(&str, usize), CliError> {
    let query = params
        .get(KEY_QUERY)
        .and_then(Value::as_str)
        .ok_or_else(|| CliError::BadParams(format!("search needs a string \"{KEY_QUERY}\"")))?;
    let limit = match params.get(KEY_LIMIT) {
        None | Some(Value::Null) => DEFAULT_LIMIT,
        Some(value) => value
            .as_u64()
            .and_then(|limit| usize::try_from(limit).ok())
            .ok_or_else(|| {
                CliError::BadParams(format!("\"{KEY_LIMIT}\" must be a non-negative integer"))
            })?,
    };
    Ok((query, limit))
}

fn handle(index: &mut Index, request: &Request) -> Result<Value, CliError> {
    match request.method.as_str() {
        METHOD_SEARCH => {
            let (query, limit) = search_params(&request.params)?;
            index.refresh()?;
            Ok(json!(index.engine.search(query, limit)))
        }
        METHOD_RELOAD => {
            index.reload()?;
            Ok(Value::Null)
        }
        other => Err(CliError::UnknownMethod(other.to_string())),
    }
}

fn answer(index: &mut Index, line: &[u8]) -> Value {
    let request = match read_request(line) {
        Ok(request) => request,
        Err((id, problem)) => return json!({ KEY_ID: id, KEY_ERROR: problem.to_object() }),
    };
    match handle(index, &request) {
        Ok(result) => json!({ KEY_ID: request.id, KEY_RESULT: result }),
        Err(problem) => json!({ KEY_ID: request.id, KEY_ERROR: problem.to_object() }),
    }
}

/// One line, flushed, so a client reading line by line never waits on a buffer.
fn write_line(out: &mut impl Write, value: &Value) -> io::Result<()> {
    writeln!(out, "{value}")?;
    out.flush()
}

/// A client that stops reading has gone; that ends the session, it is not a failure.
pub fn run() -> Result<(), CliError> {
    let mut index = Index::open()?;
    let mut out = io::stdout().lock();
    if write_line(&mut out, &version::to_json()).is_err() {
        return Ok(());
    }
    let mut input = io::stdin().lock();
    let mut line = Vec::new();
    loop {
        line.clear();
        match input.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return Ok(()),
            Ok(_) => {}
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        if write_line(&mut out, &answer(&mut index, &line)).is_err() {
            return Ok(());
        }
    }
}
