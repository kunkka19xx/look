//! `looki serve` held open, the way a UI holds it.

mod common;

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};

use common::{Scratch, command, looki, text};
use look_engine::QueryEngine;
use look_storage::SqliteStore;
use serde_json::{Value, json};

const FIRST_ID: u64 = 1;

struct Session {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
}

impl Session {
    fn start(scratch: &Scratch) -> Self {
        let mut child = command(&scratch.0, &scratch.db())
            .arg("serve")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start looki serve");
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().expect("piped stdout"));
        Self {
            child,
            stdin,
            stdout,
        }
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        self.stdout.read_line(&mut line).expect("read an answer");
        serde_json::from_str(&line).unwrap_or_else(|_| panic!("not json: {line:?}"))
    }

    /// Sends the line as it is and reads the one answer to it.
    fn ask_raw(&mut self, line: &str) -> Value {
        let stdin = self.stdin.as_mut().expect("stdin is open");
        writeln!(stdin, "{line}").expect("write a request");
        stdin.flush().expect("flush a request");
        self.read()
    }

    fn ask(&mut self, request: Value) -> Value {
        self.ask_raw(&request.to_string())
    }

    fn search(&mut self, query: &str) -> Value {
        self.ask(json!({
            "id": FIRST_ID,
            "method": "search",
            "params": { "query": query }
        }))
    }

    /// Closes stdin and waits for the process to end.
    fn finish(mut self) -> Option<i32> {
        drop(self.stdin.take());
        self.child.wait().expect("wait for looki serve").code()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn titles(answer: &Value) -> Vec<&str> {
    answer["result"]
        .as_array()
        .expect("a result list")
        .iter()
        .filter_map(|result| result["title"].as_str())
        .collect()
}

#[test]
fn it_greets_answers_in_order_and_ends_with_its_input() {
    let scratch = Scratch::seeded("serve-flow");
    let mut session = Session::start(&scratch);

    let hello = session.read();
    assert_eq!(hello["name"], "looki");
    assert_eq!(hello["protocol"], 1);

    let found = session.search("safari");
    assert_eq!(found["id"], FIRST_ID);
    assert_eq!(titles(&found).first(), Some(&"Safari"));

    let unknown = session.ask(json!({ "id": 2, "method": "nope" }));
    assert_eq!(unknown["id"], 2);
    assert_eq!(unknown["error"]["code"], "unknown_method");

    assert_eq!(session.finish(), Some(0));
}

#[test]
fn an_id_comes_back_as_it_was_sent() {
    let scratch = Scratch::seeded("serve-id");
    let mut session = Session::start(&scratch);
    session.read();

    let answer = session.ask(json!({
        "id": "abc",
        "method": "search",
        "params": { "query": "safari" }
    }));
    assert_eq!(answer["id"], "abc");
}

#[test]
fn a_limit_caps_the_results() {
    let scratch = Scratch::seeded("serve-limit");
    let mut session = Session::start(&scratch);
    session.read();

    let answer = session.ask(json!({
        "id": 1,
        "method": "search",
        "params": { "query": "", "limit": 2 }
    }));
    assert!(titles(&answer).len() <= 2);
}

#[test]
fn bad_json_gets_an_answer_and_the_next_request_still_works() {
    let scratch = Scratch::seeded("serve-bad-json");
    let mut session = Session::start(&scratch);
    session.read();

    let bad = session.ask_raw("{not json");
    assert_eq!(bad["id"], Value::Null);
    assert_eq!(bad["error"]["code"], "bad_json");

    let not_an_object = session.ask_raw("[1, 2]");
    assert_eq!(not_an_object["error"]["code"], "bad_json");

    let no_method = session.ask(json!({ "id": 7 }));
    assert_eq!(no_method["id"], 7);
    assert_eq!(no_method["error"]["code"], "bad_json");

    // A blank line is skipped, not answered.
    let found = session.ask_raw(&format!(
        "\n{}",
        json!({ "id": 3, "method": "search", "params": { "query": "safari" } })
    ));
    assert_eq!(found["id"], 3);
    assert_eq!(titles(&found).first(), Some(&"Safari"));
}

#[test]
fn bad_params_are_named_and_do_not_end_the_session() {
    let scratch = Scratch::seeded("serve-bad-params");
    let mut session = Session::start(&scratch);
    session.read();

    for params in [
        json!(null),
        json!({}),
        json!({ "query": 5 }),
        json!({ "query": "safari", "limit": -1 }),
        json!({ "query": "safari", "limit": "many" }),
    ] {
        let answer = session.ask(json!({ "id": 1, "method": "search", "params": params }));
        assert_eq!(answer["error"]["code"], "bad_params", "{params}");
    }
    assert_eq!(titles(&session.search("safari")).first(), Some(&"Safari"));
}

#[test]
fn reload_answers_null() {
    let scratch = Scratch::seeded("serve-reload");
    let mut session = Session::start(&scratch);
    session.read();

    let answer = session.ask(json!({ "id": 2, "method": "reload" }));
    assert_eq!(answer, json!({ "id": 2, "result": null }));
    assert_eq!(titles(&session.search("safari")).first(), Some(&"Safari"));
}

#[test]
fn reload_picks_up_a_changed_config() {
    let scratch = Scratch::seeded("serve-config");
    let mut session = Session::start(&scratch);
    session.read();
    assert!(titles(&session.search("zzqx")).is_empty());

    std::fs::write(scratch.0.join("config"), "alias_zzqx=Safari\n").expect("write the config");
    session.ask(json!({ "id": 2, "method": "reload" }));

    assert_eq!(titles(&session.search("zzqx")).first(), Some(&"Safari"));
}

#[test]
fn a_change_to_the_index_is_found_without_a_reload() {
    let scratch = Scratch::seeded("serve-changed");
    let mut session = Session::start(&scratch);
    session.read();
    assert!(titles(&session.search("zzqx")).is_empty());

    let mut candidates = QueryEngine::demo_candidates();
    let mut added = candidates[0].clone();
    added.id = "app:zzqx".into();
    added.title = "Zzqx".into();
    candidates.push(added);
    SqliteStore::open(scratch.db())
        .and_then(|mut store| store.replace_candidates(&candidates))
        .expect("change the index");

    assert_eq!(titles(&session.search("zzqx")).first(), Some(&"Zzqx"));
}

#[test]
fn a_replaced_database_is_followed_without_a_reload() {
    let scratch = Scratch::seeded("serve-replaced");
    let mut session = Session::start(&scratch);
    session.read();
    assert!(titles(&session.search("zzqx")).is_empty());

    // `make db-reset` deletes the file; the app then seeds a new one at the
    // same path. The held connection still sees the old (unlinked) file, so
    // only a change of file identity can catch the replacement.
    std::fs::remove_file(scratch.db()).expect("remove the database");
    let _ = std::fs::remove_file(scratch.db().with_extension("db-wal"));
    let _ = std::fs::remove_file(scratch.db().with_extension("db-shm"));

    let mut candidates = QueryEngine::demo_candidates();
    let mut added = candidates[0].clone();
    added.id = "app:zzqx".into();
    added.title = "Zzqx".into();
    candidates.push(added);
    SqliteStore::open(scratch.db())
        .and_then(|mut store| store.replace_candidates(&candidates))
        .expect("reseed the database");

    assert_eq!(titles(&session.search("zzqx")).first(), Some(&"Zzqx"));
}

#[test]
fn without_an_index_it_answers_the_error_as_json_and_creates_nothing() {
    let scratch = Scratch::new("serve-missing");
    let out = looki(&scratch.0, &scratch.db(), &["serve"]);
    assert_eq!(out.status.code(), Some(1));

    let answer: Value = serde_json::from_slice(&out.stdout).expect("valid json");
    assert_eq!(answer["error"]["code"], "no_index");
    assert!(!scratch.db().exists());
}

#[test]
fn serve_takes_no_options() {
    let scratch = Scratch::seeded("serve-usage");
    let out = looki(&scratch.0, &scratch.db(), &["serve", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("usage: looki"));
}
