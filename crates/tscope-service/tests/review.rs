//! 01 L-3: the review queue as a page. Labelling what is opened from it takes it off, and the
//! cursor stays, on the next one; a new query makes a new queue. Synthetic sessions only.

use std::path::{Path, PathBuf};

use fixtures_gen::{Fixture, START, Session};
use tscope_service::shell::{Screen, Shell};

fn setup(dir: &Path) -> PathBuf {
    let home = dir.join("home");
    let projects = home.join(".claude/projects/-work-demo");
    let files: Vec<_> = (0..4)
        .map(|i| {
            let mut s = Session::new(&format!("s{i:02}"), "/w", START + i * 60_000);
            s.prompt(&format!("任务 {i}"));
            s.bash("./run.sh", "Run", "ok\n", 0);
            Fixture { path: format!("s{i:02}.jsonl").into(), body: s.finish() }
        })
        .collect();
    fixtures_gen::write_all(&projects, &files).unwrap();
    let data = dir.join("index");
    let mut store = tscope_service::index::open_store(&data).unwrap();
    for s in tscope_service::sources::defaults(&home) {
        tscope_service::index::index_scan(&mut store, &tscope_service::index::scan(&s), &mut |_| {}).unwrap();
    }
    data
}

#[test]
fn the_review_queue_in_the_shell() {
    let dir = tempfile::tempdir().unwrap();
    let data = setup(dir.path());
    let mut sh = Shell::new(&data, 0);
    sh.key("r");
    assert_eq!(sh.screen, Screen::Review);
    let vm = sh.vm();
    assert_eq!(vm["page"]["progress"], "0 条看过了 · 还有 4 条");
    assert_eq!(vm["page"]["lead"], "按查询排一个队，一条条看过去；标过的就离开队");
    // The default codebook's keys in capitals, but not 首个失败 (it is on a step).
    assert_eq!(vm["page"]["keys"]["labels"], serde_json::json!(["G", "B", "I"]));
    assert_eq!(vm["page"]["keys"]["undo"], "Ctrl+Z");
    let titles = |sh: &Shell| -> Vec<String> {
        sh.vm()["page"]["rows"].as_array().unwrap().iter().map(|r| r["title"].as_str().unwrap().to_string()).collect()
    };
    // Newest first, as rows of 会话; the selected one's preview beside.
    assert_eq!(titles(&sh), ["任务 3", "任务 2", "任务 1", "任务 0"]);
    assert_eq!(sh.vm()["page"]["preview"]["title"], "任务 3");
    // j skips; Enter opens the second; a whole-trajectory label, then back.
    sh.key("j");
    assert_eq!(sh.vm()["page"]["progress"], "1 条看过了 · 还有 3 条");
    assert_eq!(sh.vm()["page"]["preview"]["title"], "任务 2");
    sh.key("enter");
    assert_eq!(sh.screen, Screen::Reader);
    assert!(sh.key("G"));
    sh.key("backspace");
    assert_eq!(sh.screen, Screen::Review);
    let vm = sh.vm();
    assert_eq!(vm["page"]["progress"], "2 条看过了 · 还有 2 条");
    assert_eq!(titles(&sh), ["任务 3", "任务 1", "任务 0"]);
    assert_eq!(vm["cursor"], 1, "on the next one");
    // 刚才: what took it off, which Ctrl+Z puts back.
    assert_eq!(vm["page"]["took"]["text"], "整条标了 通过，从队里拿掉了");
    assert_eq!(vm["page"]["took"]["title"], "任务 2");
    sh.key("ctrl+z");
    assert_eq!(titles(&sh), ["任务 3", "任务 2", "任务 1", "任务 0"]);
    assert_eq!(sh.vm()["cursor"], 1, "on it again");
    assert!(sh.vm()["page"]["took"].is_null());
    // A capital labels it here, without opening it: it leaves, the cursor on the next one.
    assert!(sh.key("B"));
    let vm = sh.vm();
    assert_eq!(titles(&sh), ["任务 3", "任务 1", "任务 0"]);
    assert_eq!(vm["page"]["took"]["text"], "整条标了 失败，从队里拿掉了");
    assert_eq!(vm["page"]["preview"]["title"], "任务 1");
    // M: a note on the whole one (typed, Enter); that takes it off too.
    sh.key("M");
    assert!(sh.vm()["page"]["note"]["title"] == "任务 1");
    sh.type_text("看过");
    sh.key("enter");
    let vm = sh.vm();
    assert_eq!(titles(&sh), ["任务 3", "任务 0"]);
    assert_eq!(vm["page"]["took"]["text"], "写了一条笔记，从队里拿掉了");
    assert!(vm["page"]["note"].is_null());
    // Opened, labelled whole and a note: both said.
    sh.key("enter");
    sh.key("I");
    sh.key("M");
    sh.type_text("环境坏了");
    sh.key("enter");
    sh.key("backspace");
    assert_eq!(sh.vm()["page"]["took"]["text"], "整条标了 环境问题，写了一条笔记，从队里拿掉了");
    assert_eq!(titles(&sh), ["任务 3"]);
    // Past the last one: seen through; Enter queues the skipped again.
    sh.key("j");
    let vm = sh.vm();
    assert_eq!(vm["page"]["empty"]["head"], "这一队 4 条都看过了");
    assert_eq!(vm["page"]["empty"]["sub"], "这次标了 3 条、跳过 1 条；跳过的还能再排一队");
    assert!(vm["page"]["preview"].is_null());
    sh.key("enter");
    assert!(sh.vm()["page"]["empty"].is_null());
    assert_eq!(sh.screen, Screen::Review);
    // A query of its own: / edits it, Enter runs it.
    sh.key("/");
    for _ in 0..sh.review.as_ref().unwrap().query.chars().count() {
        sh.key("backspace");
    }
    sh.type_text("| where path ~ \"s03\" | select traj_id, path, title");
    sh.key("enter");
    let vm = sh.vm();
    assert_eq!(vm["page"]["progress"], "0 条看过了 · 还有 1 条");
    // One without traj_id says why and keeps the last queue.
    sh.key("/");
    sh.type_text("x");
    sh.key("enter");
    let vm = sh.vm();
    assert!(vm["page"]["failed"].is_string(), "{vm}");
    assert_eq!(titles(&sh), ["任务 3"]);
    // Esc drops an edit.
    sh.key("/");
    sh.type_text("y");
    sh.key("escape");
    assert_eq!(sh.review.as_ref().unwrap().query, sh.review.as_ref().unwrap().ran);
    // Everything labelled.
    sh.key("G");
    assert_eq!(sh.vm()["page"]["empty"]["head"], "这一队 1 条都标过了");
    sh.key("escape");
    assert_eq!(sh.screen, Screen::Home);
    // The labels are in the file: three whole ones and two notes (the undone one is not).
    let l = tscope_store::labels::Labels::open(&data).unwrap().list(None).unwrap();
    let mut codes: Vec<&str> = l.iter().map(|l| l.code.as_str()).collect();
    codes.sort();
    assert_eq!(codes, ["fail", "infra", "note", "note", "pass"]);
    assert!(l.iter().all(|l| l.seq.is_none()));
}
