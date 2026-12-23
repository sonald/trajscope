//! 06 M6-6 用一句话问: on the stats page and the review queue a sentence becomes a TQL query
//! in the box, shown and editable, not run; nothing shows without a key; the confirm box comes
//! first and nothing from any trajectory is sent. A stand-in answers; no real API, no real
//! keychain. Synthetic sessions only.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use serde_json::{Value, json};
use tscope_analysis::llm::Http;
use tscope_service::index::{index_scan, open_store, scan};
use tscope_service::llm::{Keys, MemoryKeys, Settings};
use tscope_service::shell::{LlmEnv, Shell};
use tscope_service::sources;
use tscope_service::tql_ask::{Target, extract, problem, prompt};

/// Answers with `reply` and keeps what was sent.
struct Stub {
    reply: Mutex<String>,
    sent: Mutex<Vec<Value>>,
}

impl Stub {
    fn new(reply: &str) -> Arc<Stub> {
        Arc::new(Stub { reply: Mutex::new(reply.into()), sent: Mutex::new(Vec::new()) })
    }
}

impl Http for Stub {
    fn post(&self, _url: &str, _h: &[(&str, String)], body: &Value) -> Result<(u16, Value)> {
        self.sent.lock().unwrap().push(body.clone());
        let text = self.reply.lock().unwrap().clone();
        Ok((
            200,
            json!({"model": "claude-opus-5-5", "stop_reason": "end_turn", "content": [{"type": "text", "text": text}],
                "usage": {"input_tokens": 900, "output_tokens": 20}}),
        ))
    }
}

fn setup(dir: &Path) -> std::path::PathBuf {
    let home = dir.join("home");
    let projects = home.join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    fixtures_gen::write_all(&projects, &fixtures_gen::basic()).unwrap();
    let data = dir.join("index");
    let mut store = open_store(&data).unwrap();
    for s in sources::defaults(&home) {
        index_scan(&mut store, &scan(&s), &mut |_| {}).unwrap();
    }
    data
}

fn shell(dir: &Path, data: &Path, stub: Arc<Stub>, ready: bool) -> Shell {
    let config = dir.join("config");
    let keys = Arc::new(MemoryKeys::default());
    if ready {
        let s = Settings { enabled: true, key_set: true, ..Settings::default() };
        s.save(&config).unwrap();
        keys.set(&s.key_name(), "sk-test-1").unwrap();
    }
    let mut sh = Shell::new(data, 0);
    sh.llm = Some(LlmEnv { config, keys, http: stub });
    sh
}

/// The 统计 page is worked out off the thread; wait for it as the front ends do.
fn settle(sh: &mut Shell) {
    while sh.busy() {
        sh.poll();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn nothing_shows_without_a_key() {
    let dir = tempfile::tempdir().unwrap();
    let data = setup(dir.path());
    let stub = Stub::new("| where cost > 1");
    let mut sh = shell(dir.path(), &data, stub.clone(), false);
    sh.enter_stats();
    settle(&mut sh);
    assert_eq!(sh.vm()["ask_tql"], false);
    assert!(!sh.key("a"));
    assert!(sh.vm()["tql_ask"].is_null());
    sh.enter_review();
    assert!(!sh.key("a"));
    // No LLM surroundings at all (a front end without them).
    let mut bare = Shell::new(&data, 0);
    bare.enter_stats();
    settle(&mut bare);
    assert_eq!(bare.vm()["ask_tql"], false);
    assert!(!bare.key("a"));
    assert!(stub.sent.lock().unwrap().is_empty());
}

#[test]
fn a_sentence_becomes_a_query_in_the_stats_box() {
    let dir = tempfile::tempdir().unwrap();
    let data = setup(dir.path());
    let stub = Stub::new("```\n| where cost > 1 and harness == \"claude_code\"\n```");
    let mut sh = shell(dir.path(), &data, stub.clone(), true);
    sh.enter_stats();
    settle(&mut sh);
    let before = sh.vm()["page"].clone();
    assert_eq!(sh.vm()["ask_tql"], true);
    assert!(sh.key("a"));
    sh.type_text("这周花费超过一美元的 Claude Code 会话");
    let vm = sh.vm()["tql_ask"].clone();
    assert_eq!(vm["stage"], "typing");
    assert_eq!(vm["draft"], "这周花费超过一美元的 Claude Code 会话");
    // Keys of the page are the box's while it shows: `w` is typed, not 本周.
    sh.type_text("w");
    sh.key("backspace");
    // Enter: what is sent, first.
    sh.key("enter");
    let vm = sh.vm()["tql_ask"].clone();
    assert_eq!(vm["stage"], "confirm");
    let send = &vm["send"];
    assert!(send["summary"].as_str().unwrap().contains("1 次请求"), "{send}");
    assert!(send["parts"][1].as_str().unwrap().contains("不含任何轨迹"), "{send}");
    assert!(stub.sent.lock().unwrap().is_empty());
    sh.key("enter");
    sh.settle();
    // The answer shows first; nothing is in the page's box yet.
    let vm = sh.vm();
    assert_eq!(vm["tql_ask"]["stage"], "answered", "{vm}");
    assert_eq!(vm["tql_ask"]["tql"], "| where cost > 1 and harness == \"claude_code\"");
    assert!(vm["tql_ask"]["answer_note"].as_str().unwrap().contains("放进统计页的查询框"), "{vm}");
    assert_eq!(vm["page"]["query"], before["query"]);
    // Tab asks again from the same sentence; Enter there sends again (no confirm: not ticked).
    sh.key("tab");
    let vm = sh.vm()["tql_ask"].clone();
    assert_eq!(vm["stage"], "typing");
    assert_eq!(vm["draft"], "这周花费超过一美元的 Claude Code 会话");
    assert!(vm["tql"].as_str().unwrap_or("").is_empty(), "{vm}");
    sh.key("escape");
    assert!(sh.vm()["tql_ask"].is_null());
    sh.key("a");
    sh.type_text("这周花费超过一美元的 Claude Code 会话");
    sh.key("enter");
    sh.key("enter");
    sh.settle();
    assert_eq!(sh.vm()["tql_ask"]["stage"], "answered");
    // Enter puts it in the box, being edited, not run: the page still shows what it showed.
    sh.key("enter");
    let vm = sh.vm();
    assert!(vm["tql_ask"].is_null(), "{vm}");
    assert_eq!(vm["editing"], true);
    assert_eq!(vm["page"]["query"], "| where cost > 1 and harness == \"claude_code\"");
    assert_eq!(vm["page"]["figures"], before["figures"]);
    assert_eq!(vm["page"]["range"], before["range"]);
    assert!(vm["notice"].as_str().unwrap().contains("按 Enter 运行"), "{vm}");
    // It can be edited, then Enter runs it.
    sh.type_text(" and cost > 10");
    sh.key("enter");
    let vm = sh.vm();
    assert_eq!(vm["editing"], false);
    assert_eq!(vm["page"]["query"], "| where cost > 1 and harness == \"claude_code\" and cost > 10");
    assert_eq!(vm["page"]["figures"][2]["big"], "0");

    // Two requests (asked again after Tab); nothing from the session in it.
    let sent = stub.sent.lock().unwrap();
    assert_eq!(sent.len(), 2, "asked twice: once more after Tab");
    let body = sent[0].to_string();
    assert!(body.contains("这周花费超过一美元的 Claude Code 会话"));
    assert!(body.contains("trajectories") && body.contains("n_tool_calls"));
    for words in ["修复解析器的空行问题", "parse_line", "/work/demo", "cargo test"] {
        assert!(!body.contains(words), "{words} was sent");
    }
}

#[test]
fn the_review_queue_and_what_goes_wrong() {
    let dir = tempfile::tempdir().unwrap();
    let data = setup(dir.path());
    let stub = Stub::new("TQL: | where n_tool_errors > 0 | sort -started_at, path | select traj_id, path, title");
    let mut sh = shell(dir.path(), &data, stub.clone(), true);
    sh.enter_review();
    let ran = sh.vm()["page"]["query"].clone();
    assert!(sh.key("a"));
    sh.type_text("出过错的会话");
    sh.key("enter");
    // "以后不用再问": ticked once, the next time sends at once.
    sh.key("x");
    assert_eq!(sh.vm()["tql_ask"]["never_again"], true);
    sh.key("enter");
    sh.settle();
    assert_eq!(sh.vm()["tql_ask"]["stage"], "answered");
    assert!(sh.vm()["tql_ask"]["answer_note"].as_str().unwrap().contains("审查页"));
    sh.key("enter");
    let vm = sh.vm();
    assert_eq!(vm["page"]["query"], "| where n_tool_errors > 0 | sort -started_at, path | select traj_id, path, title");
    assert_eq!(vm["editing"], true);
    // Esc drops the edit: the queue's own query comes back.
    sh.key("escape");
    assert_eq!(sh.vm()["page"]["query"], ran);
    assert!(Settings::load(&dir.path().join("config")).unwrap().confirmed.contains(&"tql:用一句话问".to_string()));

    // A query that would not run is still put in the box, with why.
    *stub.reply.lock().unwrap() = "| where nosuch > 1".into();
    sh.key("a");
    sh.type_text("随便");
    sh.key("enter");
    assert_eq!(sh.vm()["tql_ask"]["stage"], "waiting", "no confirm box the second time");
    sh.settle();
    assert!(sh.vm()["tql_ask"]["answer_note"].as_str().unwrap().contains("还不能运行"), "{}", sh.vm());
    sh.key("enter");
    let vm = sh.vm();
    assert_eq!(vm["page"]["query"], "| where nosuch > 1");
    assert!(vm["notice"].as_str().unwrap().contains("没有 nosuch 这一列"), "{vm}");
    sh.key("escape");

    // The service fails: said in the box, and Enter goes back to the sentence.
    *stub.reply.lock().unwrap() = String::new();
    sh.key("a");
    sh.type_text("空的");
    sh.key("enter");
    sh.settle();
    let vm = sh.vm()["tql_ask"].clone();
    assert_eq!(vm["stage"], "failed");
    assert!(vm["failed"].as_str().unwrap().contains("没有写出查询"), "{vm}");
    sh.key("enter");
    assert_eq!(sh.vm()["tql_ask"]["draft"], "空的");
    sh.key("escape");
    assert!(sh.vm()["tql_ask"].is_null());
    assert_eq!(stub.sent.lock().unwrap().len(), 3);
}

#[test]
fn answers_are_read_as_one_query() {
    assert_eq!(extract("```tql\n| where cost > 1\n| sort -cost\n```"), "| where cost > 1 | sort -cost");
    assert_eq!(extract("TQL：| where harness == \"pi\"  # pi 的会话"), "| where harness == \"pi\"");
    assert_eq!(extract("`| take 3`"), "| take 3");
    assert!(problem("| where cost > 1", Target::Stats, 0).is_none());
    assert!(problem("| group model | agg n = count()", Target::Stats, 0).unwrap().contains("只能写 where"));
    assert!(problem("| select title", Target::Review, 0).unwrap().contains("traj_id"));
    assert!(problem("select 1", Target::Review, 0).is_some());
    // The instructions say what the box takes, and every TQL source's columns.
    let (system, user) = prompt("x", Target::Stats);
    assert!(system.contains("只能写 `| where 条件`") && user.ends_with("x"));
    for s in tscope_query::tql::SOURCES {
        assert!(system.contains(&format!("- `{s}`：")), "{s}");
    }
    assert!(!system.contains("get_trajectory"), "no MCP tools in it");
}
