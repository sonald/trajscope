//! 05 M4-1: the shell over JSON-RPC, on a synthetic home folder.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use tscope_rpc::{handle, serve};
use tscope_service::index::{index_scan, open_store, scan};
use tscope_service::shell::Shell;
use tscope_service::sources;

fn indexed(dir: &Path) -> std::path::PathBuf {
    let home_dir = dir.join("home");
    let projects = home_dir.join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    for f in [fixtures_gen::basic(), fixtures_gen::messy()] {
        fixtures_gen::write_all(&projects, &f).unwrap();
    }
    let data = dir.join("index");
    let mut store = open_store(&data).unwrap();
    for s in sources::defaults(&home_dir) {
        index_scan(&mut store, &scan(&s), &mut |_| {}).unwrap();
    }
    data
}

fn call(shell: &mut Shell, method: &str, params: Value) -> Value {
    let r = handle(shell, &json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}));
    assert!(r.get("error").is_none(), "{method}: {r}");
    r["result"].clone()
}

#[test]
fn home_search_reader_and_back() {
    let dir = tempfile::tempdir().unwrap();
    let data = indexed(dir.path());
    let mut sh = Shell::new(&data, 0);
    sh.now = Some(fixtures_gen::START + 3_600_000);
    assert_eq!(call(&mut sh, "hello", Value::Null)["protocol"], 1);
    let st = call(&mut sh, "state", Value::Null);
    assert_eq!(st["screen"], "home");
    assert_eq!(st["page"]["recent"].as_array().unwrap().len(), 2);
    // `/` goes to the search page; typed text searches.
    let st = call(&mut sh, "key", json!({"key": "/"}))["state"].clone();
    assert_eq!(st["screen"], "sessions");
    let st = call(&mut sh, "type", json!({"text": "parse_line"}))["state"].clone();
    let found = st["page"]["found"].as_array().unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["hits"][0]["label"], "第 1 回合 · 第 2 步");
    // Enter: the reader, in the conversation at the hit, the words marked.
    let st = call(&mut sh, "key", json!({"key": "enter"}))["state"].clone();
    assert_eq!(st["screen"], "reader");
    assert_eq!(st["page"]["page"], "convo");
    assert_eq!(st["page"]["selected"], json!([1, 2]));
    assert_eq!(st["page"]["search"]["query"], "parse_line");
    let rows = call(&mut sh, "rows", json!({"from": 0, "count": 500}));
    assert!(rows["rows"].as_array().unwrap().len() <= 100);
    assert_eq!(rows["rows"][0]["kind"], "prompt");
    // Backspace at the start goes back to the search page.
    let st = call(&mut sh, "key", json!({"key": "backspace"}))["state"].clone();
    assert_eq!(st["screen"], "sessions");
    // Errors are JSON-RPC errors.
    let r = handle(&mut sh, &json!({"jsonrpc": "2.0", "id": 7, "method": "nope"}));
    assert_eq!(r["error"]["code"], -32601);
}

#[test]
fn serve_answers_each_line() {
    let dir = tempfile::tempdir().unwrap();
    let data = indexed(dir.path());
    let mut sh = Shell::new(&data, 0);
    let input = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"hello\"}\nnot json\n\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"state\"}\n";
    let mut out = Vec::new();
    serve(&mut sh, input.as_bytes(), &mut out).unwrap();
    let lines: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0]["id"], 1);
    assert_eq!(lines[1]["error"]["code"], -32700);
    assert_eq!(lines[2]["result"]["screen"], "home");
}
