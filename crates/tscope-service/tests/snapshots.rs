//! `--dump` text snapshots of the synthetic fixtures (05 M1-4). Review changes with
//! `cargo insta review`, or accept them with `INSTA_UPDATE=always cargo test -p tscope-service`.

use fixtures_gen::Fixture;
use tscope_service::dump::{DumpOpts, dump};
use tscope_service::{ReaderOpts, Rules, build, is_subagent_path, open};

fn dump_of(fixtures: Vec<Fixture>, name: &str, opts: ReaderOpts, o: DumpOpts) -> String {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures).unwrap();
    let path = dir.path().join(name);
    let t = open(&path).unwrap();
    let opts = ReaderOpts { subagent: is_subagent_path(&path), ..opts };
    dump(&build(&t, &Rules::builtin(), &opts), o)
}

#[test]
fn basic() {
    insta::assert_snapshot!(dump_of(fixtures_gen::basic(), "basic.jsonl", ReaderOpts::default(), DumpOpts::default()));
}

#[test]
fn basic_expanded_with_selection() {
    let opts = ReaderOpts { selected: Some((1, 6)), ..Default::default() };
    insta::assert_snapshot!(dump_of(
        fixtures_gen::basic(),
        "basic.jsonl",
        opts,
        DumpOpts { expand_all: true, turn: Some(1) }
    ));
}

#[test]
fn rounds() {
    insta::assert_snapshot!(dump_of(
        fixtures_gen::rounds(),
        "rounds.jsonl",
        ReaderOpts::default(),
        DumpOpts::default()
    ));
}

#[test]
fn rounds_flat() {
    let mut opts = ReaderOpts::default();
    opts.flat_turns.insert(1);
    insta::assert_snapshot!(dump_of(fixtures_gen::rounds(), "rounds.jsonl", opts, DumpOpts::default()));
}

#[test]
fn messy() {
    insta::assert_snapshot!(dump_of(fixtures_gen::messy(), "messy.jsonl", ReaderOpts::default(), DumpOpts::default()));
}

#[test]
fn subagent() {
    let id = "0b0e0000-0000-4000-8000-000000000003";
    insta::assert_snapshot!(
        "subagent_main",
        dump_of(
            fixtures_gen::subagent(),
            &format!("{id}.jsonl"),
            ReaderOpts::default(),
            DumpOpts { expand_all: true, turn: None }
        )
    );
    insta::assert_snapshot!(
        "subagent_own_file",
        dump_of(
            fixtures_gen::subagent(),
            &format!("{id}/subagents/agent-a5f3c2e1.jsonl"),
            ReaderOpts::default(),
            DumpOpts { expand_all: true, turn: None }
        )
    );
}

fn outline_of(fixtures: Vec<Fixture>, name: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures).unwrap();
    let path = dir.path().join(name);
    let nav = tscope_service::nav::ReaderNav::new(open(&path).unwrap(), is_subagent_path(&path), 0);
    tscope_service::dump::dump_outline(&nav.outline())
}

/// `tscope read --outline`: turns, the subagent under its turn, a compaction and a break.
#[test]
fn outlines() {
    let text = format!(
        "{}\n{}",
        outline_of(fixtures_gen::messy(), "messy.jsonl"),
        outline_of(fixtures_gen::subagent(), "0b0e0000-0000-4000-8000-000000000003.jsonl")
    );
    insta::assert_snapshot!(text);
}

/// A pi session that went back and tried again (`fixtures/pi`, written by pi's own
/// `SessionManager`): the route to the last entry, one note where another was left behind.
#[test]
fn pi_tree() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/pi/tree.jsonl");
    let t = open(&path).unwrap();
    let opts = ReaderOpts::default();
    insta::assert_snapshot!(dump(&build(&t, &Rules::builtin(), &opts), DumpOpts { expand_all: true, turn: None }));
}

/// `tscope read <file> --dump --tab overview` (05 M2-8).
fn overview_of(fixtures: Vec<Fixture>, name: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures).unwrap();
    let path = dir.path().join(name);
    let t = open(&path).unwrap();
    let opts = ReaderOpts { subagent: is_subagent_path(&path), ..Default::default() };
    tscope_service::overview::dump(&tscope_service::overview::build(&build(&t, &Rules::builtin(), &opts), &t))
}

#[test]
fn overviews() {
    let mut out = String::new();
    for (fx, name) in [
        (fixtures_gen::basic(), "basic.jsonl"),
        (fixtures_gen::messy(), "messy.jsonl"),
        (fixtures_gen::rounds(), "rounds.jsonl"),
        (fixtures_gen::subagent(), "0b0e0000-0000-4000-8000-000000000003.jsonl"),
    ] {
        out.push_str(&format!("=== {name}\n{}\n", overview_of(fx, name)));
    }
    let pi = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/pi/tree.jsonl");
    let t = open(&pi).unwrap();
    let m = build(&t, &Rules::builtin(), &ReaderOpts::default());
    out.push_str(&format!("=== pi tree\n{}", tscope_service::overview::dump(&tscope_service::overview::build(&m, &t))));
    insta::assert_snapshot!(out);
}

fn changes_of(path: &std::path::Path) -> String {
    let t = open(path).unwrap();
    let opts = ReaderOpts { subagent: is_subagent_path(path), ..Default::default() };
    tscope_service::changes::dump(&tscope_service::changes::changes(&build(&t, &Rules::builtin(), &opts), &t))
}

/// 05 M2-9: each change's hunks read back from the record, where it was made, and a file
/// provably back as it was (已撤销).
#[test]
fn changes() {
    let mut out = String::new();
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures_gen::changes()).unwrap();
    out.push_str(&format!(
        "=== changes\n{}\n",
        changes_of(&dir.path().join("0b0e0000-0000-4000-8000-000000000006.jsonl"))
    ));
    // Codex: one patch that changes two files, and one outside any call.
    let rec = |ty: &str, payload: &str| {
        format!(r#"{{"timestamp":"2026-01-01T00:00:00.000Z","type":"{ty}","payload":{payload}}}"#)
    };
    let codex = dir.path().join("rollout-2026-01-01T00-00-00-x.jsonl");
    let lines = [
        rec("session_meta", r#"{"id":"th1","cwd":"/w","thread_source":"user"}"#),
        r#"{"timestamp":"2026-01-01T00:00:01.000Z","type":"response_item","metadata":{"user_input_order":0},"payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"go"}]}}"#.to_string(),
        rec("response_item", r#"{"type":"custom_tool_call","call_id":"c1","name":"exec","input":"tools.apply_patch(...)"}"#),
        rec("event_msg", r#"{"type":"item_completed","item":{"type":"FileChange","id":"y","changes":{"/w/src/a.rs":{"type":"update","unified_diff":"@@ -4,3 +4,3 @@\n fn a() {\n-    1\n+    2\n }\n"},"/w/src/b.rs":{"type":"add","unified_diff":"@@ -0,0 +1,2 @@\n+pub fn b() {}\n+\n"}},"status":"completed"}}"#),
        rec("response_item", r#"{"type":"custom_tool_call_output","call_id":"c1","output":"ok"}"#),
        rec("event_msg", r#"{"type":"item_completed","item":{"type":"FileChange","id":"z","changes":{"/w/src/a.rs":{"type":"update","unified_diff":"--- a\n+++ b\n-    2\n+    3\n"}},"status":"completed"}}"#),
    ];
    std::fs::write(&codex, lines.join("\n") + "\n").unwrap();
    out.push_str(&format!("=== codex\n{}\n", changes_of(&codex)));
    let pi = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/pi/tree.jsonl");
    out.push_str(&format!("=== pi tree\n{}", changes_of(&pi)));
    insta::assert_snapshot!(out);
}

/// 05 M5-1: the timeline's lanes as characters, and they add up to the session.
#[test]
fn timelines() {
    let mut out = String::new();
    for (fx, name) in [
        (fixtures_gen::basic(), "basic.jsonl"),
        (fixtures_gen::messy(), "messy.jsonl"),
        (fixtures_gen::rounds(), "rounds.jsonl"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        fixtures_gen::write_all(dir.path(), &fx).unwrap();
        let t = open(&dir.path().join(name)).unwrap();
        let m = build(&t, &Rules::builtin(), &ReaderOpts::default());
        let tl = tscope_service::lanes::timeline(&m, &t, 960.0);
        // Lanes, squeezed absences and waits for background tasks make up the whole session.
        let (shares, total) = tscope_service::overview::time_shares(&t);
        let background: i64 = shares.iter().filter(|s| s.label == "等后台任务").map(|s| s.ms).sum();
        let lanes: i64 =
            tl.lanes.iter().map(|l| l.total_ms).sum::<i64>() + tl.breaks.iter().map(|b| b.ms).sum::<i64>() + background;
        assert_eq!(lanes, total, "{name}");
        // Bars stay on the track, in order.
        for l in &tl.lanes {
            assert!(l.bars.windows(2).all(|w| w[0].x1 <= w[1].x0 + 1e-6), "{name} {}", l.name);
            assert!(l.bars.iter().all(|b| b.x0 >= -1e-6 && b.x1 <= 960.0 + 1e-6), "{name}");
        }
        out.push_str(&format!("=== {name}\n{}\n", tscope_service::lanes::dump(&tl, 96)));
    }
    insta::assert_snapshot!(out);
}
