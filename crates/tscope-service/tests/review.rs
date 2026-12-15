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
    assert_eq!(vm["page"]["progress"], "已标 0 / 4 · 还有 4 条");
    let titles = |sh: &Shell| -> Vec<String> {
        sh.vm()["page"]["rows"].as_array().unwrap().iter().map(|r| r["title"].as_str().unwrap().to_string()).collect()
    };
    // Newest first; with no title, the file's name.
    assert_eq!(titles(&sh), ["s03.jsonl", "s02.jsonl", "s01.jsonl", "s00.jsonl"]);
    // j skips; Enter opens the second; a whole-trajectory label, then back.
    sh.key("j");
    sh.key("enter");
    assert_eq!(sh.screen, Screen::Reader);
    assert!(sh.key("G"));
    sh.key("backspace");
    assert_eq!(sh.screen, Screen::Review);
    let vm = sh.vm();
    assert_eq!(vm["page"]["progress"], "已标 1 / 4 · 还有 3 条");
    assert_eq!(titles(&sh), ["s03.jsonl", "s01.jsonl", "s00.jsonl"]);
    assert_eq!(vm["cursor"], 1, "on the next one");
    // A note counts as a label too.
    sh.key("enter");
    sh.key("M");
    sh.type_text("看过");
    sh.key("enter");
    sh.key("backspace");
    assert_eq!(titles(&sh), ["s03.jsonl", "s00.jsonl"]);
    // The last one: the cursor stays on the list.
    sh.key("j");
    sh.key("enter");
    sh.key("B");
    sh.key("backspace");
    assert_eq!(sh.vm()["cursor"], 0);
    // A query of its own: / edits it, Enter runs it.
    sh.key("/");
    for _ in 0..sh.review.as_ref().unwrap().query.chars().count() {
        sh.key("backspace");
    }
    sh.type_text("| where path ~ \"s03\" | select traj_id, path, title");
    sh.key("enter");
    let vm = sh.vm();
    assert_eq!(vm["page"]["progress"], "已标 0 / 1 · 还有 1 条");
    // One without traj_id says why and keeps the last queue.
    sh.key("/");
    sh.type_text("x");
    sh.key("enter");
    let vm = sh.vm();
    assert!(vm["page"]["failed"].is_string(), "{vm}");
    assert_eq!(titles(&sh), ["s03.jsonl"]);
    // Esc drops an edit.
    sh.key("/");
    sh.type_text("y");
    sh.key("escape");
    assert_eq!(sh.review.as_ref().unwrap().query, sh.review.as_ref().unwrap().ran);
    // Everything labelled.
    sh.key("enter");
    sh.key("G");
    sh.key("backspace");
    assert_eq!(sh.vm()["page"]["empty"], "都标过了");
    sh.key("escape");
    assert_eq!(sh.screen, Screen::Home);
}
