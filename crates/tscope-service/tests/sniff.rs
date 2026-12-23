//! 06 M6-10 拖入任意文件: what a dropped file or folder is, by what is in it, not its name.
//! Sessions of each harness (a Codex rollout renamed too), a dataset's trajectory, rows a preset
//! recognises (JSON Lines and Parquet, a file or a folder), JSON nothing recognises (read as
//! records, every one kept), and what is not JSON. Then the terminal's drop: a pasted path, and
//! what Shell does with each. Synthetic files only.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tscope_model::{EventKind, Harness};
use tscope_service::shell::{Screen, Shell};
use tscope_service::sniff::{Kind, pasted_path, sniff};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn jsonl(path: &Path, rows: &[Value]) {
    std::fs::write(path, rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
}

fn codex_lines() -> String {
    let rec =
        |ty: &str, payload: Value| json!({"timestamp": "2026-01-01T00:00:00.000Z", "type": ty, "payload": payload});
    [
        rec("session_meta", json!({"id": "th1", "cwd": "/w"})),
        rec(
            "response_item",
            json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "go"}]}),
        ),
    ]
    .iter()
    .map(|r| r.to_string() + "\n")
    .collect()
}

/// verifiers' `vf-eval` results (0.3): a preset recognises them by their columns.
fn vf_rows(n: usize) -> Vec<Value> {
    (0..n)
        .map(|i| {
            json!({"example_id": 7, "prompt": [{"role": "user", "content": "Question 7"}], "task": "t", "answer": "a",
                "completion": [{"role": "assistant", "content": format!("answer {i}")}],
                "reward": i as f64, "metrics": {}, "num_turns": 1.0, "generation_ms": 12.0,
                "is_completed": true, "is_truncated": false, "stop_condition": "done", "timing": {}, "info": {}})
        })
        .collect()
}

#[test]
fn files_are_known_by_what_is_in_them() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let at = |n: &str| d.join(n);

    // Sessions.
    let cc = repo().join("fixtures/claude_code/basic.jsonl");
    assert_eq!(sniff(&cc, None), Kind::Session(Harness::ClaudeCode));
    let pi = repo().join("fixtures/pi/tree.jsonl");
    assert_eq!(sniff(&pi, None), Kind::Session(Harness::Pi));
    // A Codex rollout by its first record, whatever it is called; and by its name.
    std::fs::write(at("renamed.jsonl"), codex_lines()).unwrap();
    assert_eq!(sniff(&at("renamed.jsonl"), None), Kind::Session(Harness::Codex));
    std::fs::write(at("rollout-2026-01-01T00-00-00-0198a0b0-0000-7000-8000-000000000001.jsonl"), codex_lines())
        .unwrap();
    assert_eq!(
        sniff(&at("rollout-2026-01-01T00-00-00-0198a0b0-0000-7000-8000-000000000001.jsonl"), None),
        Kind::Session(Harness::Codex)
    );
    // A Claude Code session renamed to anything still is one.
    std::fs::copy(&cc, at("notes.txt")).unwrap();
    assert_eq!(sniff(&at("notes.txt"), None), Kind::Session(Harness::ClaudeCode));
    // Still empty: as Claude Code writes them.
    std::fs::write(at("empty.jsonl"), "").unwrap();
    assert_eq!(sniff(&at("empty.jsonl"), None), Kind::Session(Harness::ClaudeCode));

    // Rows of a dataset: JSON Lines, a JSON list, Parquet, a folder of them.
    jsonl(&at("results.jsonl"), &vf_rows(3));
    assert_eq!(sniff(&at("results.jsonl"), None), Kind::Rows { preset: "verifiers/vf-eval".into() });
    std::fs::write(at("results.json"), serde_json::to_string(&vf_rows(2)).unwrap()).unwrap();
    assert_eq!(sniff(&at("results.json"), None), Kind::Rows { preset: "verifiers/vf-eval".into() });
    let dump = at("completions");
    std::fs::create_dir(&dump).unwrap();
    let db = tscope_query::duckdb::Connection::open_in_memory().unwrap();
    db.execute_batch(&format!(
        "COPY (SELECT * FROM (VALUES (10, 'What is 2+2?', '4', 1.0::DOUBLE, 0.5::DOUBLE)) t(step, prompt, completion, accuracy_reward, advantage)) TO '{}' (FORMAT parquet);",
        dump.join("completions_00010.parquet").display()
    ))
    .unwrap();
    let trl = sniff(&dump.join("completions_00010.parquet"), None);
    assert!(matches!(&trl, Kind::Rows { preset } if preset.starts_with("trl")), "{trl:?}");
    assert_eq!(sniff(&dump, None), trl);

    // A trajectory a dataset import wrote: read as a session.
    let data = d.join("index");
    tscope_service::datasets::import_with(&data, &[at("results.jsonl")], None, Some("vf"), &[]).unwrap();
    let toml = tscope_service::datasets::source(&data).files();
    let written = tscope_service::datasets::row_files(&toml[0]);
    assert_eq!(written.len(), 3);
    assert_eq!(sniff(&written[0], None), Kind::Session(Harness::Dataset));

    // A folder of sessions.
    let sessions = d.join("sessions/proj");
    std::fs::create_dir_all(&sessions).unwrap();
    std::fs::copy(&cc, sessions.join("0b0e0000-0000-4000-8000-0000000000aa.jsonl")).unwrap();
    assert_eq!(sniff(&d.join("sessions"), None), Kind::Folder(Harness::ClaudeCode));

    // JSON nothing recognises: read as records. A log that only has a `sessionId` is not a
    // Claude Code session.
    for (name, text) in [
        ("svc.jsonl", "{\"sessionId\":\"s1\",\"level\":\"info\"}\n{\"sessionId\":\"s1\",\"level\":\"warn\"}\n"),
        ("log.jsonl", "{\"level\":\"info\",\"msg\":\"a\"}\n{\"level\":\"warn\",\"msg\":\"b\"}\n"),
        ("chat.json", "{\"messages\": [{\"role\": \"user\", \"content\": \"hi\"}]}"),
        ("list.json", "[{\"step\": 1}, {\"step\": 2}, {\"step\": 3}]"),
    ] {
        std::fs::write(at(name), text).unwrap();
        assert!(matches!(sniff(&at(name), None), Kind::Unknown(_)), "{name}");
        assert!(sniff(&at(name), None).reads());
    }

    // Not JSON, or not there.
    std::fs::write(at("pic.png"), [0x89, b'P', b'N', b'G', 0, 1, 2]).unwrap();
    assert!(matches!(sniff(&at("pic.png"), None), Kind::No(_)));
    std::fs::write(at("blank.txt"), "").unwrap();
    assert!(matches!(sniff(&at("blank.txt"), None), Kind::No(_)));
    assert!(matches!(sniff(&at("missing.jsonl"), None), Kind::No(_)));
    std::fs::create_dir(at("nothing")).unwrap();
    assert!(matches!(sniff(&at("nothing"), None), Kind::No(_)));
}

#[test]
fn what_nothing_recognises_is_read_record_by_record() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    // Lines, with one that is not JSON at the end: every record is an event, the rest one
    // broken event, nothing dropped.
    std::fs::write(d.join("log.jsonl"), "{\"type\":\"start\",\"ts\":1}\n{\"event\":\"step\"}\n[1,2]\n{\"oops\": \n")
        .unwrap();
    let t = tscope_service::open(&d.join("log.jsonl")).unwrap();
    assert_eq!(t.harness, Harness::Other);
    let kinds: Vec<String> = t
        .events
        .iter()
        .map(|e| match &e.kind {
            EventKind::Unknown { record_type } => format!("? {record_type}"),
            EventKind::Broken { .. } => "broken".into(),
            k => format!("{k:?}"),
        })
        .collect();
    assert_eq!(kinds.len(), 4, "{kinds:?}");
    assert_eq!(kinds[3], "broken");
    assert!(kinds[..3].iter().all(|k| k.starts_with("? ")), "{kinds:?}");
    // A list: one event per item.
    std::fs::write(d.join("list.json"), "[{\"step\": 1}, {\"step\": 2}, {\"step\": 3}]").unwrap();
    assert_eq!(tscope_service::open(&d.join("list.json")).unwrap().events.len(), 3);
    // One object: one event.
    std::fs::write(d.join("one.json"), "{\"messages\": []}").unwrap();
    assert_eq!(tscope_service::open(&d.join("one.json")).unwrap().events.len(), 1);
}

#[test]
fn a_pasted_path_is_read_as_terminals_paste_a_dropped_file() {
    assert_eq!(pasted_path("/a/b.jsonl"), Some(PathBuf::from("/a/b.jsonl")));
    assert_eq!(pasted_path("  /a/b.jsonl \n"), Some(PathBuf::from("/a/b.jsonl")));
    assert_eq!(pasted_path("'/a/my file.jsonl'"), Some(PathBuf::from("/a/my file.jsonl")));
    assert_eq!(pasted_path("\"/a/my file.jsonl\""), Some(PathBuf::from("/a/my file.jsonl")));
    assert_eq!(pasted_path("/a/my\\ file.jsonl"), Some(PathBuf::from("/a/my file.jsonl")));
    assert_eq!(pasted_path("file:///a/my%20file.jsonl"), Some(PathBuf::from("/a/my file.jsonl")));
    assert_eq!(pasted_path("/a/one.jsonl\n/a/two.jsonl"), Some(PathBuf::from("/a/one.jsonl")));
    // Several dropped at once, on one line: the first.
    assert_eq!(pasted_path("'/a/my one.jsonl' '/a/two.jsonl'"), Some(PathBuf::from("/a/my one.jsonl")));
    assert_eq!(pasted_path("/a/my\\ one.jsonl /a/two.jsonl"), Some(PathBuf::from("/a/my one.jsonl")));
    assert_eq!(pasted_path("file:///a/one.jsonl file:///a/two.jsonl"), Some(PathBuf::from("/a/one.jsonl")));
    assert_eq!(pasted_path("hello world"), None);
    assert_eq!(pasted_path("relative/path.jsonl"), None);
    assert_eq!(pasted_path(""), None);
}

fn wait(sh: &mut Shell) {
    let t = Instant::now();
    while sh.busy() {
        sh.poll();
        assert!(t.elapsed() < Duration::from_secs(60), "still busy");
        std::thread::sleep(Duration::from_millis(20));
    }
    sh.poll();
}

#[test]
fn the_shell_opens_what_is_dropped_by_what_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let data = d.join("index");
    let mut sh = Shell::new(&data, 0);
    sh.config_dir = Some(d.join("config"));

    // A session: the reader.
    let kind = sh.open_dropped(&repo().join("fixtures/claude_code/basic.jsonl"));
    assert_eq!(kind, Kind::Session(Harness::ClaudeCode));
    assert_eq!(sh.screen, Screen::Reader);
    // What it was taken for shows at the foot until the next key.
    let n = sh.vm()["drop_note"].clone();
    assert_eq!(n["kind"], "一个会话");
    assert_eq!(n["name"], "basic.jsonl");
    assert!(n["about"].as_str().unwrap().starts_with("认出来是"), "{n}");
    assert_eq!(n["status"], "已经打开");
    sh.key("backspace");
    assert!(sh.vm()["drop_note"].is_null());

    // JSON nothing recognises: the reader, on the conversation, marked 未识别.
    std::fs::write(d.join("log.jsonl"), "{\"level\":\"info\"}\n{\"level\":\"warn\"}\n").unwrap();
    assert!(matches!(sh.open_dropped(&d.join("log.jsonl")), Kind::Unknown(_)));
    assert_eq!(sh.vm()["drop_note"]["kind"], "认不出来");
    assert_eq!(sh.screen, Screen::Reader);
    let vm = sh.vm();
    assert_eq!(vm["page"]["harness"], "未识别");
    assert!(vm["notice"].as_str().unwrap().starts_with("未识别"), "{}", vm["notice"]);
    // A record opens as its tree (01 RDR-9): j onto the second, Enter, the 原文 page shows it.
    sh.key("j");
    sh.key("enter");
    let page = sh.vm()["page"].clone();
    assert_eq!(page["page"], "raw");
    let tree = page["content"].to_string();
    assert!(tree.contains("\"level\"") && page["content"]["tree"][1]["value"] == "\"warn\"", "{tree}");
    sh.key("escape");
    sh.key("backspace");

    // Not something to open: said why, where it was.
    std::fs::write(d.join("pic.png"), [0x89, b'P', b'N', b'G', 0]).unwrap();
    let before = sh.screen;
    assert!(matches!(sh.open_dropped(&d.join("pic.png")), Kind::No(_)));
    assert_eq!(sh.vm()["drop_note"]["kind"], "打不开");
    assert_eq!(sh.screen, before);
    assert!(sh.notice.as_deref().unwrap().contains("打不开"));

    // Rows: imported under the file's name, then its task table.
    jsonl(&d.join("vf-results.jsonl"), &vf_rows(3));
    assert!(matches!(sh.open_dropped(&d.join("vf-results.jsonl")), Kind::Rows { .. }));
    assert!(sh.notice.as_deref().unwrap().starts_with("正在导入 vf-results"));
    wait(&mut sh);
    assert_eq!(sh.screen, Screen::Tasks);
    assert_eq!(sh.dataset.as_deref(), Some("vf-results"));
    assert_eq!(sh.notice.as_deref(), Some("vf-results 导入好了"));
    let page = &sh.vm()["page"];
    // One task, three samples (a bar each).
    assert_eq!(
        (page["rows"][0]["bars"].as_array().map(Vec::len), page["rows"][0]["task"].as_str()),
        (Some(3), Some("7"))
    );

    // Another run's file of the same name does not replace it: its folder's name goes in front.
    let other = d.join("run-b");
    std::fs::create_dir(&other).unwrap();
    jsonl(&other.join("vf-results.jsonl"), &vf_rows(2));
    sh.open_dropped(&other.join("vf-results.jsonl"));
    wait(&mut sh);
    assert_eq!(sh.dataset.as_deref(), Some("run-b-vf-results"));
    jsonl(&d.join("vf-results.jsonl"), &vf_rows(1));
    sh.open_dropped(&d.join("vf-results.jsonl"));
    wait(&mut sh);
    sh.enter_datasets();
    let names: Vec<(String, usize)> = sh.datasets.iter().map(|d| (d.name.clone(), d.trajectories)).collect();
    assert_eq!(
        names.iter().map(|(n, t)| (n.as_str(), *t)).collect::<Vec<_>>(),
        // In the order they came in (design/v4 b3-datasets).
        [("vf-results", 3), ("run-b-vf-results", 2), ("vf-results-2", 1)]
    );

    // Over a box nothing opens underneath it.
    sh.open_hub();
    let before = sh.screen;
    assert!(matches!(sh.open_dropped(&repo().join("fixtures/claude_code/basic.jsonl")), Kind::No(_)));
    assert_eq!(sh.screen, before);
    assert!(sh.notice.as_deref().unwrap().contains("先关掉上面的框"));
    sh.hub_open = None;

    // A folder of sessions: added (to this config folder) and indexed; home lists them.
    let sessions = d.join("sessions/proj");
    std::fs::create_dir_all(&sessions).unwrap();
    std::fs::copy(
        repo().join("fixtures/claude_code/basic.jsonl"),
        sessions.join("0b0e0000-0000-4000-8000-0000000000aa.jsonl"),
    )
    .unwrap();
    assert_eq!(sh.open_dropped(&d.join("sessions")), Kind::Folder(Harness::ClaudeCode));
    wait(&mut sh);
    assert_eq!(sh.screen, Screen::Home);
    assert!(sh.notice.as_deref().unwrap().contains("1 个会话"), "{:?}", sh.notice);
    let added = std::fs::read_to_string(d.join("config/sources.toml")).unwrap_or_default()
        + &std::fs::read_to_string(d.join("config/sources.json")).unwrap_or_default();
    assert!(added.contains("sessions"), "the folder is remembered in the config folder");
    assert!(sh.vm().to_string().contains("0b0e0000-0000-4000-8000-0000000000aa"), "home lists the session");
}
