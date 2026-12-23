//! 05 M2-6: searching every session through the full-text index. Synthetic sessions only.

use std::fs;
use std::io::Write;
use std::path::Path;

use tscope_service::find::search;
use tscope_service::index::{index_scan, open_store, open_store_reader, scan};
use tscope_service::sources;

fn home_with_sessions(home: &Path) {
    let projects = home.join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    fixtures_gen::write_all(&projects, &fixtures_gen::basic()).unwrap();
    fixtures_gen::write_all(&projects, &fixtures_gen::subagent()).unwrap();
    let pi = home.join(".pi/agent/sessions/--work-demo--");
    fs::create_dir_all(&pi).unwrap();
    let pi_fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/pi");
    for f in ["tree.jsonl", "fork.jsonl"] {
        fs::copy(pi_fixtures.join(f), pi.join(format!("2026-03-01T10-00-00-000Z_{f}"))).unwrap();
    }
}

fn index_all(home: &Path, data: &Path) {
    let mut store = open_store(data).unwrap();
    for s in sources::defaults(home) {
        index_scan(&mut store, &scan(&s), &mut |_| {}).unwrap();
    }
}

#[test]
fn finds_a_name_in_every_harness_with_where_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let (home, data) = (dir.path().join("home"), dir.path().join("index"));
    home_with_sessions(&home);
    index_all(&home, &data);
    let mut store = open_store_reader(&data).unwrap();

    // A substring of a name, any case: the grep step of the Claude Code session.
    let found = search(&mut store, "PARSE_LINE", 0, 0).unwrap().sessions;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].session.title, "修复解析器的空行问题");
    let h = &found[0].hits[0];
    assert_eq!((h.turn, h.step, h.label.as_str()), (1, 2, "第 1 回合 · 第 2 步"));
    let (a, b) = h.mark.unwrap();
    let marked: String = h.excerpt.chars().skip(a).take(b - a).collect();
    assert_eq!(marked, "parse_line");

    // In pi sessions: the tree and the session forked from it.
    let found = search(&mut store, "parse_dur", 0, 0).unwrap().sessions;
    assert!(found.iter().all(|s| s.session.harness == "pi"), "{found:?}");
    assert!(!found.is_empty());
    assert!(found[0].hits.iter().any(|h| h.label.starts_with("第 1 回合")));

    // Chinese words, as words: the prompt of the first turn.
    let found = search(&mut store, "空行", 0, 0).unwrap().sessions;
    assert_eq!(found[0].session.title, "修复解析器的空行问题");
    assert!(found[0].hits.iter().any(|h| h.label == "第 1 回合 · 你的提问"), "{:?}", found[0].hits);

    // A subagent's command shows under its session.
    let found = search(&mut store, "Count queries", 0, 0).unwrap().sessions;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].session.title, "查一下慢查询");
    assert_eq!(found[0].hits[0].label, "子代理 · 第 1 回合 · 第 4 步");
    assert!(found[0].hits[0].path.ends_with("agent-a5f3c2e1.jsonl"));

    // A test run: what it is, how it went, and where the session's hits are on its strip.
    let found = search(&mut store, "cargo test", 0, 0).unwrap().sessions;
    let s = found.iter().find(|s| s.session.title == "修复解析器的空行问题").unwrap();
    let runs: Vec<_> = s.hits.iter().filter(|h| h.tag == "测试").collect();
    assert_eq!(runs.len(), 2, "{:?}", s.hits);
    assert!(runs.iter().all(|h| h.code && h.excerpt.contains("cargo test")));
    assert!(runs[0].failed && runs[0].outcome.as_deref().is_some_and(|o| o.contains("2 项失败")), "{:?}", runs[0]);
    assert_eq!((runs[1].failed, runs[1].outcome.as_deref()), (false, Some("通过")));
    assert!(runs[0].at.is_some_and(|a| a > 0) && runs[0].at < runs[1].at);
    assert_eq!(s.ticks.len(), s.hits.len() + s.more);
    assert!(s.ticks.contains(&runs[0].at.unwrap()));

    assert!(search(&mut store, "没有这个词组合xyzzy", 0, 0).unwrap().sessions.is_empty());
    assert!(search(&mut store, "  ", 0, 0).unwrap().sessions.is_empty());
}

#[test]
fn text_added_to_a_session_is_found_after_the_next_index() {
    let dir = tempfile::tempdir().unwrap();
    let (home, data) = (dir.path().join("home"), dir.path().join("index"));
    home_with_sessions(&home);
    index_all(&home, &data);
    let file = home.join(".claude/projects/-work-demo/basic.jsonl");
    let docs = open_store(&data).unwrap().fts_count(&file).unwrap();
    assert!(docs > 10, "{docs}");

    // Another turn, as Claude Code writes it.
    let mut more = fixtures_gen::Session::new("0b0e0000-0000-4000-8000-000000000001", "/work/demo", 1_797_070_440_000);
    more.prompt("再加一个 quuxfrobnicate 的测试");
    fs::OpenOptions::new().append(true).open(&file).unwrap().write_all(more.finish().as_bytes()).unwrap();
    index_all(&home, &data);
    let mut store = open_store_reader(&data).unwrap();
    let found = search(&mut store, "quuxfrobnicate", 0, 0).unwrap().sessions;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].hits[0].label, "第 4 回合 · 你的提问");
    // Each event once: the file's documents were made again, not added to.
    assert_eq!(store.fts_count(&file).unwrap(), docs + 1);

    // Deleted from disk: gone from the index too.
    fs::remove_file(&file).unwrap();
    drop(store);
    index_all(&home, &data);
    let mut store = open_store_reader(&data).unwrap();
    assert!(search(&mut store, "quuxfrobnicate", 0, 0).unwrap().sessions.is_empty());
    assert_eq!(store.fts_count(&file).unwrap(), 0);
}

#[test]
fn a_lost_full_text_index_is_built_again() {
    let dir = tempfile::tempdir().unwrap();
    let (home, data) = (dir.path().join("home"), dir.path().join("index"));
    home_with_sessions(&home);
    index_all(&home, &data);
    fs::remove_dir_all(data.join("fts")).unwrap();
    index_all(&home, &data);
    let mut store = open_store_reader(&data).unwrap();
    assert_eq!(search(&mut store, "parse_line", 0, 0).unwrap().sessions.len(), 1);
}

#[test]
fn indexing_stopped_before_the_commit_is_finished_next_time() {
    let dir = tempfile::tempdir().unwrap();
    let (home, data) = (dir.path().join("home"), dir.path().join("index"));
    home_with_sessions(&home);
    {
        // The catalog takes every file; the process stops before the full-text commit.
        let mut store = open_store(&data).unwrap();
        for s in sources::defaults(&home) {
            for f in scan(&s).files {
                tscope_service::index::sync_one(&mut store, s.harness, &f).unwrap();
            }
        }
    }
    index_all(&home, &data);
    let mut store = open_store_reader(&data).unwrap();
    assert_eq!(search(&mut store, "parse_line", 0, 0).unwrap().sessions.len(), 1);
    assert!(!search(&mut store, "parse_dur", 0, 0).unwrap().sessions.is_empty());
}
