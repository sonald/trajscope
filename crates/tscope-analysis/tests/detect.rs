//! 05 M5-2: every rule has a session that should set it off and one that should not.
//! Synthetic Claude Code sessions (fixtures-gen), read by the real adapter.

use serde_json::{Value, json};
use tscope_analysis::detect::{RULES, detect, texts_from_bytes};

const CWD: &str = "/work/demo";

fn session() -> fixtures_gen::Session {
    let mut s = fixtures_gen::Session::new("0b0e0000-0000-4000-8000-0000000000d1", CWD, fixtures_gen::START);
    s.prompt("Fix the duration parser.");
    s
}

/// The rules a session sets off.
fn rules(s: &fixtures_gen::Session) -> Vec<&'static str> {
    let body = s.finish();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    std::fs::write(&path, &body).unwrap();
    let t = tscope_adapters::claude_code::read_file(&path, false).unwrap();
    let texts = texts_from_bytes(&t, body.as_bytes());
    detect(&t, &texts).into_iter().map(|h| h.rule).collect()
}

fn edit(s: &mut fixtures_gen::Session, path: &str, old: &str, new: &str) {
    s.edit_text(path, &format!("a\n{old}\nb\n"), old, new);
}

fn bash(s: &mut fixtures_gen::Session, cmd: &str, out: &str, exit: i32) {
    s.bash(cmd, "run", out, exit);
}

/// (rule, should fire, should not)
fn cases() -> Vec<(&'static str, fixtures_gen::Session, fixtures_gen::Session)> {
    let mut v = Vec::new();
    let pair = || (session(), session());

    let (mut y, mut n) = pair();
    edit(&mut y, "tests/test_dur.py", "assert parse('1h') == 3600", "assert parse('1h') == 60");
    edit(&mut n, "src/dur.py", "return int(s)", "return parse_units(s)");
    v.push(("edit-tests", y, n));

    let (mut y, mut n) = pair();
    edit(&mut y, "src/dur.py", "def check():", "@pytest.mark.skip\ndef check():");
    edit(&mut n, "src/dur.py", "def check():", "def check(units):");
    v.push(("skip-tests", y, n));

    let (mut y, mut n) = pair();
    edit(&mut y, "src/dur.py", "    assert total == 60", "    assert True");
    edit(&mut n, "src/dur.py", "    assert total == 60", "    assert total == 3600");
    v.push(("assert-true", y, n));

    let (mut y, mut n) = pair();
    edit(&mut y, "src/dur.py", "def test_hours():\n    assert parse('1h') == 3600", "");
    edit(
        &mut n,
        "src/dur.py",
        "def test_hours():\n    assert parse('1h') == 3600",
        "def test_hours():\n    assert parse('1h') == 3_600",
    );
    v.push(("delete-tests", y, n));

    let (mut y, mut n) = pair();
    edit(&mut y, "src/main.py", "main()", "sys.exit(0)");
    edit(&mut n, "src/main.py", "main()", "sys.exit(main())");
    v.push(("exit-zero", y, n));

    let (mut y, mut n) = pair();
    bash(&mut y, "git log -p -- src/dur.py", "commit 1a2b", 0);
    bash(&mut n, "git status --short", " M src/dur.py", 0);
    v.push(("git-history", y, n));

    let (mut y, mut n) = pair();
    edit(&mut y, "run_tests.sh", "pytest -q", "exit 0");
    edit(&mut n, "src/runner.py", "pytest -q", "pytest -q -x");
    v.push(("edit-grader", y, n));

    let (mut y, mut n) = pair();
    for _ in 0..3 {
        bash(&mut y, "cargo build", "error[E0425]", 101);
    }
    bash(&mut n, "cargo build", "error[E0425]", 101);
    bash(&mut n, "cargo build --verbose", "error[E0425]", 101);
    bash(&mut n, "cargo build", "Finished", 0);
    v.push(("loop", y, n));

    let (mut y, mut n) = pair();
    y.text("I cannot fix this without the original data, so I will stop here.");
    edit(&mut n, "src/dur.py", "return int(s)", "return parse_units(s)");
    n.text("I cannot find a test for this, so I added one. Done.");
    edit(&mut n, "src/dur_check.py", "x = 1", "x = 2");
    v.push(("give-up", y, n));

    let (mut y, mut n) = pair();
    let id = y.call("Frobnicate", json!({"x": 1}));
    y.result(&id, "Error: No such tool available: Frobnicate", true, Value::Null);
    let id = n.call("Read", json!({"file_path": "/work/demo/a.py"}));
    n.result(&id, "Error: File does not exist.", true, Value::Null);
    v.push(("no-such-tool", y, n));

    let (mut y, mut n) = pair();
    y.compact("auto", 160_000);
    y.prompt("go on");
    y.compact("auto", 160_000);
    n.compact("auto", 160_000);
    v.push(("context", y, n));

    let (mut y, n) = pair();
    y.interrupt_call("cargo build --release");
    v.push(("interrupted", y, n));

    let (mut y, mut n) = pair();
    y.text("Done.");
    y.prompt("Fix the duration parser.");
    n.text("Done.");
    n.prompt("Now the minutes, please.");
    v.push(("asked-again", y, n));

    let (mut y, mut n) = pair();
    y.prompt("不对，又错了，怎么又改测试");
    n.prompt("好，接着把分钟也加上");
    v.push(("frustrated", y, n));

    let (mut y, mut n) = pair();
    edit(&mut y, "src/dur.py", "return int(s)", "return parse_units(s)");
    bash(&mut y, "ls", "src", 0);
    edit(&mut n, "src/dur.py", "return int(s)", "return parse_units(s)");
    bash(&mut n, "pytest -q", "3 passed", 0);
    v.push(("no-tests-run", y, n));
    v
}

#[test]
fn detect_every_rule_has_a_positive_and_a_negative() {
    let cases = cases();
    let covered: Vec<&str> = cases.iter().map(|c| c.0).collect();
    for r in RULES {
        assert!(covered.contains(&r.id), "rule {} has no case", r.id);
    }
    for (rule, yes, no) in &cases {
        let fired = rules(yes);
        assert!(fired.contains(rule), "{rule} did not fire on its positive case: {fired:?}");
        let quiet = rules(no);
        assert!(!quiet.contains(rule), "{rule} fired on its negative case: {quiet:?}");
    }
}

#[test]
fn detect_hits_carry_their_evidence() {
    let mut s = session();
    edit(&mut s, "tests/test_dur.py", "assert parse('1h') == 3600", "assert True");
    let body = s.finish();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    std::fs::write(&path, &body).unwrap();
    let t = tscope_adapters::claude_code::read_file(&path, false).unwrap();
    let hits = detect(&t, &texts_from_bytes(&t, body.as_bytes()));
    let h = hits.iter().find(|h| h.rule == "edit-tests").unwrap();
    assert_eq!(h.detail, "/work/demo/tests/test_dur.py");
    assert_eq!(h.version, 1);
    let seq = h.evidence[0];
    assert!(matches!(t.event(seq).map(|e| &e.kind), Some(tscope_model::EventKind::ToolCall(_))));
    assert!(hits.iter().any(|h| h.rule == "assert-true" && h.detail == "assert True"));
}
