//! Key scripts against the reader (05 M1-7 `reader_keys`, front-end-independent half).
//! After each script, the state must print the same as `tscope read --dump` with the
//! matching flags. Synthetic sessions only.

use std::collections::{HashMap, HashSet};

use fixtures_gen::Fixture;
use tscope_service::dump::{DumpOpts, dump};
use tscope_service::follow::{Follower, Poll};
use tscope_service::nav::{BUILTIN_KEYMAP, Page, ReaderNav, RowKind, keymap};
use tscope_service::{ReaderOpts, Rules, build, open};

struct Fx {
    _dir: tempfile::TempDir,
    path: std::path::PathBuf,
}

fn fx(fixtures: Vec<Fixture>, name: &str) -> Fx {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures).unwrap();
    let path = dir.path().join(name);
    Fx { _dir: dir, path }
}

fn nav(f: &Fx) -> ReaderNav {
    ReaderNav::new(open(&f.path).unwrap(), false, 0)
}

fn keys(n: &mut ReaderNav, script: &str) {
    for k in script.split_whitespace() {
        assert!(n.key(k), "key {k} not bound");
    }
}

/// What `tscope read <file> --dump --turn T [--select ..] [--flat ..] [--open ..] [--close ..]` prints.
fn cli_dump(f: &Fx, turn: usize, opts: ReaderOpts) -> String {
    let t = open(&f.path).unwrap();
    dump(&build(&t, &Rules::builtin(), &opts), DumpOpts { expand_all: false, turn: Some(turn) })
}

fn nav_dump(n: &ReaderNav) -> String {
    dump(&n.model, n.dump_opts())
}

#[test]
fn keymap_parses_and_covers_03_section_7() {
    let k = keymap(BUILTIN_KEYMAP).unwrap();
    for key in ["j", "k", "down", "up", "enter", "escape", "backspace", "[", "]", "n", "p", "o", "v", "?"] {
        assert!(k.contains_key(key), "{key}");
    }
    assert!(keymap("[reader]\nx = \"fly\"").is_err());
}

#[test]
fn opens_on_the_first_turn_with_focus_on_the_first_segment() {
    let f = fx(fixtures_gen::basic(), "basic.jsonl");
    let n = nav(&f);
    assert_eq!(n.current().unwrap().index, 1);
    let rows = n.rows();
    assert_eq!(rows[0].kind, RowKind::Prompt);
    let focused: Vec<_> = rows.iter().filter(|r| r.focused).collect();
    assert_eq!(focused.len(), 1);
    assert_eq!(focused[0].kind, RowKind::Segment);
    assert_eq!(nav_dump(&n), cli_dump(&f, 1, ReaderOpts::default()));
}

#[test]
fn enter_folds_and_selects_like_the_cli_flags() {
    let f = fx(fixtures_gen::basic(), "basic.jsonl");
    let mut n = nav(&f);
    // Open the first segment, go down into it, open the second step's detail.
    keys(&mut n, "enter j j enter");
    assert_eq!(n.selected(), Some((1, 2)));
    let mut expand = HashMap::new();
    expand.insert("t1.s1".to_string(), true);
    let want = ReaderOpts { selected: Some((1, 2)), expand: expand.clone(), ..Default::default() };
    assert_eq!(nav_dump(&n), cli_dump(&f, 1, want));
    // Esc closes the detail; the segment stays open because it was opened by hand.
    keys(&mut n, "escape");
    assert_eq!(n.selected(), None);
    let want = ReaderOpts { expand, ..Default::default() };
    assert_eq!(nav_dump(&n), cli_dump(&f, 1, want));
}

#[test]
fn with_detail_open_j_and_k_walk_steps() {
    let f = fx(fixtures_gen::basic(), "basic.jsonl");
    let mut n = nav(&f);
    keys(&mut n, "enter j enter");
    assert_eq!(n.selected(), Some((1, 1)));
    keys(&mut n, "j");
    assert_eq!(n.selected(), Some((1, 2)));
    let d = n.detail().unwrap().unwrap();
    assert_eq!(d.name, "Grep");
    keys(&mut n, "k");
    assert_eq!(n.selected(), Some((1, 1)));
}

#[test]
fn turns_flat_view_and_highlights() {
    let f = fx(fixtures_gen::basic(), "basic.jsonl");
    let mut n = nav(&f);
    keys(&mut n, "] ]");
    assert_eq!(n.current().unwrap().index, 3);
    keys(&mut n, "]");
    assert_eq!(n.current().unwrap().index, 3, "stays on the last turn");
    keys(&mut n, "[ v");
    let mut flat = HashSet::new();
    flat.insert(2);
    assert_eq!(nav_dump(&n), cli_dump(&f, 2, ReaderOpts { flat_turns: flat.clone(), ..Default::default() }));
    assert!(n.rows().iter().any(|r| r.kind == RowKind::Step && r.depth == 0));
    // n jumps to the failed test in turn 1 and opens it.
    keys(&mut n, "n");
    assert_eq!(n.current().unwrap().index, 1);
    assert_eq!(n.selected(), Some((1, 4)));
    let mut expand = HashMap::new();
    expand.insert("t1.s3".to_string(), true);
    let want = ReaderOpts { selected: Some((1, 4)), flat_turns: flat, expand, ..Default::default() };
    assert_eq!(nav_dump(&n), cli_dump(&f, 1, want));
}

#[test]
fn rounds_open_and_close() {
    let f = fx(fixtures_gen::rounds(), "rounds.jsonl");
    let mut n = nav(&f);
    let first = n.rows().into_iter().find(|r| r.focused).unwrap();
    assert_eq!((first.kind, first.open), (RowKind::Round, Some(false)));
    keys(&mut n, "enter");
    let mut expand = HashMap::new();
    expand.insert("t1.r1".to_string(), true);
    assert_eq!(nav_dump(&n), cli_dump(&f, 1, ReaderOpts { expand: expand.clone(), ..Default::default() }));
    // The last round is open by default; closing it is an override too.
    let last = n.rows().into_iter().rfind(|r| r.kind == RowKind::Round).unwrap();
    assert_eq!(last.open, Some(true));
    n.click(&last.key);
    expand.insert(last.key.clone(), false);
    assert_eq!(nav_dump(&n), cli_dump(&f, 1, ReaderOpts { expand, ..Default::default() }));
}

#[test]
fn raw_page_and_back() {
    let f = fx(fixtures_gen::basic(), "basic.jsonl");
    let mut n = nav(&f);
    keys(&mut n, "enter j enter o");
    assert_eq!(n.page, Page::Raw);
    let raw = n.raw().unwrap().unwrap();
    assert_eq!(raw.status, "有效");
    assert!(raw.focus.is_some());
    keys(&mut n, "backspace");
    assert_eq!(n.page, Page::Convo);
    assert_eq!(n.selected(), Some((1, 1)));
    keys(&mut n, "o escape");
    assert_eq!(n.page, Page::Convo);
}

#[test]
fn help_toggles_and_unknown_keys_are_ignored() {
    let f = fx(fixtures_gen::basic(), "basic.jsonl");
    let mut n = nav(&f);
    let before = nav_dump(&n);
    assert!(!n.key("z"));
    keys(&mut n, "?");
    assert!(n.help);
    keys(&mut n, "escape");
    assert!(!n.help);
    assert_eq!(nav_dump(&n), before);
}

#[test]
fn enter_a_subagent_and_come_back() {
    let main = "0b0e0000-0000-4000-8000-000000000003";
    let f = fx(fixtures_gen::subagent(), &format!("{main}.jsonl"));
    let sub_path = f.path.with_extension("").join("subagents/agent-a5f3c2e1.jsonl");
    let mut n = nav(&f);
    let before = nav_dump(&n);
    // Open the subagent segment and press Enter on its one step.
    keys(&mut n, "enter j");
    let focused = n.rows().into_iter().find(|r| r.focused).unwrap();
    assert_eq!((focused.kind, focused.tag.as_str()), (RowKind::Step, "子代理"));
    let at_parent = nav_dump(&n);
    keys(&mut n, "enter");
    assert_eq!(n.depth(), 1);
    assert_eq!(n.trail(), ["主会话", "子代理 Find slow queries"]);
    assert!(n.selected().is_none());
    // Inside, the reader is the subagent file's own reader.
    let t = open(&sub_path).unwrap();
    let opts = ReaderOpts { subagent: true, ..Default::default() };
    let want = dump(&build(&t, &Rules::builtin(), &opts), DumpOpts { expand_all: false, turn: Some(1) });
    assert_eq!(nav_dump(&n), want);
    // Fold state inside is its own: opening the subagent's segment leaves the parent's alone.
    keys(&mut n, "enter j enter o");
    assert_eq!(n.page, Page::Raw);
    assert!(n.raw().unwrap().unwrap().path.ends_with("agent-a5f3c2e1.jsonl"));
    // Backspace walks back the same history: raw page, then out of the subagent.
    keys(&mut n, "backspace");
    assert_eq!((n.page, n.depth()), (Page::Convo, 1));
    keys(&mut n, "backspace");
    assert_eq!(n.depth(), 0);
    assert!(n.trail().is_empty());
    assert_eq!(nav_dump(&n), at_parent);
    assert_eq!(n.rows().into_iter().find(|r| r.focused).unwrap().key, focused.key);
    keys(&mut n, "backspace");
    assert_eq!(nav_dump(&n), at_parent, "nothing left to go back to");
    assert_ne!(before, at_parent);
}

#[test]
fn outline_clicks() {
    use tscope_service::nav::OutlineKind;
    let f = fx(fixtures_gen::messy(), "messy.jsonl");
    let mut n = nav(&f);
    let items = n.outline();
    assert_eq!(items.iter().filter(|i| i.kind == OutlineKind::Turn).count(), n.model.turns.len());
    // A compaction: its turn comes up, and the row to bring into view is the compaction's own.
    let c = items.iter().find(|i| i.kind == OutlineKind::Compaction).unwrap().clone();
    let row = n.open_outline(&c).unwrap();
    assert_eq!(n.turn, c.turn);
    assert!(n.rows().iter().any(|r| r.key == row && r.tag == "压缩"));
    assert!(n.outline().iter().filter(|i| i.on).all(|i| i.turn == c.turn));

    // A subagent: it opens, and Backspace comes back to its turn.
    let main = "0b0e0000-0000-4000-8000-000000000003";
    let f = fx(fixtures_gen::subagent(), &format!("{main}.jsonl"));
    let mut n = nav(&f);
    let s = n.outline().into_iter().find(|i| i.kind == OutlineKind::Subagent).unwrap();
    assert_eq!(s.sub, "4 步");
    assert_eq!(n.open_outline(&s), None);
    assert_eq!(n.trail(), ["主会话", "子代理 Find slow queries"]);
    keys(&mut n, "backspace");
    assert_eq!((n.depth(), n.turn), (0, s.turn));
}

#[test]
fn tabs_footer_and_more_output() {
    use fixtures_gen::{Fixture, START, Session};
    let mut s = Session::new("m", "/w", START);
    s.prompt("跑三遍");
    let long: String = (1..=3000).map(|i| format!("line {i}\n")).collect();
    s.bash("./a.sh", "First", "ok", 0);
    s.bash("./b.sh", "Second", &long, 1);
    s.bash("./c.sh", "Third", "ok", 0);
    let f = fx(vec![Fixture { path: "m.jsonl".into(), body: s.finish() }], "m.jsonl");
    let mut n = nav(&f);
    n.select_step(2);
    assert_eq!(n.selected(), Some((1, 2)));
    let (prev, next) = n.neighbours();
    assert_eq!((prev.map(|s| s.n), next.map(|s| s.n)), (Some(1), Some(3)));
    // The selected step's row is visible: select_step opened its segment.
    assert!(n.rows().iter().any(|r| r.key == "t1.n2" && r.selected));

    let hidden = |n: &ReaderNav| n.detail().unwrap().unwrap().output_hidden_lines;
    let folded = hidden(&n);
    assert!(folded > 2000);
    n.more_output();
    assert_eq!(hidden(&n), folded - 2000);
    // Another step starts folded again.
    n.select_step(3);
    n.select_step(2);
    assert_eq!(hidden(&n), folded);

    // 4 and 2 switch tabs through the same history as o and Backspace.
    keys(&mut n, "4");
    assert_eq!(n.page, Page::Raw);
    keys(&mut n, "4 2");
    assert_eq!((n.page, n.selected()), (Page::Convo, Some((1, 2))));
    keys(&mut n, "backspace");
    assert_eq!(n.page, Page::Convo);
    // Moving on the 原文 page and tabbing back keeps the step you moved to (03 §8 C3).
    keys(&mut n, "4");
    for _ in 0..6 {
        if n.selected() != Some((1, 2)) {
            break;
        }
        keys(&mut n, "j");
    }
    let moved = n.selected();
    assert_eq!(n.page, Page::Raw);
    assert!(moved.is_some() && moved != Some((1, 2)), "j on the 原文 page moved to another step");
    keys(&mut n, "2");
    assert_eq!((n.page, n.selected()), (Page::Convo, moved));
}

#[test]
fn copy_menu_takes_number_keys() {
    let f = fx(fixtures_gen::basic(), "basic.jsonl");
    let mut n = nav(&f);
    keys(&mut n, "c");
    assert!(!n.copy_menu, "no step selected, no menu");
    keys(&mut n, "enter j j enter c");
    assert!(n.copy_menu);
    let items = n.copy_items();
    assert!(items.len() >= 3);
    // 2 copies the second entry instead of switching tabs.
    keys(&mut n, "2");
    assert_eq!((n.page, n.copy_menu), (Page::Convo, false));
    assert_eq!(n.take_copied(), Some(items[1].clone()));
    assert_eq!(n.take_copied(), None);
    // Esc closes the menu first, then the detail.
    keys(&mut n, "c escape");
    assert!(!n.copy_menu && n.selected().is_some());
    keys(&mut n, "escape");
    assert!(n.selected().is_none());
}

#[test]
fn search_this_session() {
    let f = fx(fixtures_gen::basic(), "basic.jsonl");
    let mut n = nav(&f);
    // `/` hands the keys to the search box: letters are not reader keys then.
    keys(&mut n, "/");
    assert!(n.searching);
    assert!(!n.key("j") && !n.key("n"));
    // Case does not matter; the words are only in the tool output, not in the model.
    n.set_query("FAILED. 41 PASSED");
    assert_eq!(n.hits(), (1, None));
    n.set_query("test result");
    let (count, _) = n.hits();
    assert!(count >= 2, "every cargo test prints it: {count}");
    // Enter leaves the box and jumps to the first hit: that step is selected and marked.
    keys(&mut n, "enter");
    assert!(!n.searching);
    assert_eq!(n.hits(), (count, Some(1)));
    let first = n.selected().unwrap();
    assert!(n.rows().iter().any(|r| r.selected && r.hit));
    assert_eq!(n.selected_step().unwrap().detail.as_deref(), Some("cargo test"));
    // n and p walk the hits, across turns.
    keys(&mut n, "n");
    assert_eq!(n.hits().1, Some(2));
    keys(&mut n, "p");
    assert_eq!(n.selected(), Some(first));
    // Text that is not a step: its row comes into view, its turn is shown.
    n.set_query("README 已更新");
    keys(&mut n, "n");
    assert_eq!(n.current().unwrap().index, 2);
    let key = n.take_reveal().unwrap();
    assert!(n.rows().iter().any(|r| r.key == key && r.hit && matches!(r.kind, RowKind::Text | RowKind::Reply)));
    // Esc closes the detail first, then clears the search; n goes back to 值得看的地方.
    keys(&mut n, "escape");
    keys(&mut n, "escape");
    assert_eq!((n.query.as_str(), n.hits()), ("", (0, None)));
    assert!(n.rows().iter().all(|r| !r.hit));
    keys(&mut n, "n");
    assert_eq!(n.selected(), Some((1, 4)), "the failed test");
}

/// 05 M2-6: a hit from the index opens the reader at that event: a step is selected, text
/// inside a folded round is opened and brought into view.
#[test]
fn go_to_an_event_by_seq() {
    let f = fx(fixtures_gen::rounds(), "rounds.jsonl");
    let t = open(&f.path).unwrap();
    let seq_of = |text: &str| {
        t.events
            .iter()
            .find(|e| matches!(&e.kind, tscope_model::EventKind::AgentText { text: x } if x == text))
            .unwrap()
            .seq
    };
    let mut n = nav(&f);
    let seq = seq_of("第 3 层改好了。");
    assert!(n.go_to_seq(seq));
    let key = n.take_reveal().unwrap();
    assert!(n.rows().iter().any(|r| r.key == key), "the row is shown, its round opened");
    let call = t.events.iter().filter(|e| matches!(e.kind, tscope_model::EventKind::ToolCall(_))).nth(9).unwrap().seq;
    assert!(n.go_to_seq(call));
    assert_eq!(n.selected().map(|s| s.0), Some(1));
    assert!(n.rows().iter().any(|r| r.selected));
    assert!(!n.go_to_seq(u32::MAX));
}

fn line_ends(b: &[u8]) -> Vec<usize> {
    b.iter().enumerate().filter(|(_, c)| **c == b'\n').map(|(i, _)| i + 1).collect()
}

fn append(path: &std::path::Path, bytes: &[u8]) {
    use std::io::Write;
    std::fs::OpenOptions::new().append(true).open(path).unwrap().write_all(bytes).unwrap();
}

fn poll(f: &mut Follower, n: &mut ReaderNav) -> bool {
    match f.poll().unwrap() {
        Poll::Grew { delta, subagents } => {
            n.grow(delta.map(|d| *d), subagents);
            true
        }
        Poll::Reread(t) => {
            n.replace(*t);
            true
        }
        Poll::Nothing => false,
        Poll::Rewritten => panic!("not rewritten"),
    }
}

fn json(t: &tscope_model::Trajectory) -> serde_json::Value {
    serde_json::to_value(t).unwrap()
}

/// 01 LV-2: a session being written. Following stays on the latest turn; moving to another
/// turn stops it, End starts it again; a half line waits; the result is the whole file's.
#[test]
fn following_a_growing_session() {
    let f = fx(fixtures_gen::big_with(3, 1000, "g.jsonl"), "g.jsonl");
    let all = std::fs::read(&f.path).unwrap();
    let ends = line_ends(&all);
    std::fs::write(&f.path, &all[..ends[ends.len() / 3]]).unwrap();
    let (t, mut fol) = Follower::open(&f.path).unwrap();
    assert!(fol.is_live());
    let mut n = ReaderNav::new(t, false, 0);
    keys(&mut n, "end");
    assert!(n.following);
    assert_eq!(n.turn, n.model.turns.len() - 1);
    n.set_query("cargo");
    let turns_before = n.model.turns.len();
    // Grow a line at a time to two thirds, with a half line on the way.
    let mut at = ends[ends.len() / 3];
    let half = at + (ends[ends.len() / 3 + 1] - at) / 2;
    append(&f.path, &all[at..half]);
    assert!(!poll(&mut fol, &mut n), "a half line waits for its newline");
    at = half;
    // A few lines at a time, so the test stays quick.
    let next: Vec<usize> =
        ends.iter().copied().filter(|&e| e > half && e <= ends[2 * ends.len() / 3]).step_by(4).collect();
    for e in next {
        append(&f.path, &all[at..e]);
        at = e;
        assert!(poll(&mut fol, &mut n));
        assert_eq!(n.turn, n.model.turns.len() - 1, "following keeps the latest turn");
    }
    assert!(n.model.turns.len() > turns_before + 1, "the fixture adds turns");
    // Move back a turn: no longer following, and growth leaves the place alone.
    keys(&mut n, "[");
    assert!(!n.following);
    let (turn, focus) = (n.turn, n.rows().into_iter().find(|r| r.focused).map(|r| r.key));
    append(&f.path, &all[at..]);
    assert!(poll(&mut fol, &mut n));
    assert_eq!(n.turn, turn);
    assert_eq!(n.rows().into_iter().find(|r| r.focused).map(|r| r.key), focus);
    keys(&mut n, "end");
    assert_eq!(n.turn, n.model.turns.len() - 1);
    // Everything read in pieces is what one read of the finished file gives.
    let whole = open(&f.path).unwrap();
    assert_eq!(json(&n.traj), json(&whole));
    let mut fresh = ReaderNav::new(whole, false, 0);
    fresh.set_query("cargo");
    assert_eq!(n.hits().0, fresh.hits().0);
    assert!(n.hits().0 > 0);
    // Cut back: the follower says to open it again.
    std::fs::write(&f.path, &all[..ends[3]]).unwrap();
    assert!(matches!(fol.poll().unwrap(), Poll::Rewritten));
}

/// Growth while a subagent is open waits until you come back out.
#[test]
fn growth_inside_a_subagent_waits() {
    let main = "0b0e0000-0000-4000-8000-000000000003";
    let f = fx(fixtures_gen::subagent(), &format!("{main}.jsonl"));
    let all = std::fs::read(&f.path).unwrap();
    let ends = line_ends(&all);
    std::fs::write(&f.path, &all[..ends[ends.len() - 2]]).unwrap();
    let (t, mut fol) = Follower::open(&f.path).unwrap();
    let mut n = ReaderNav::new(t, false, 0);
    keys(&mut n, "enter j enter");
    assert_eq!(n.depth(), 1);
    let inside = nav_dump(&n);
    append(&f.path, &all[ends[ends.len() - 2]..]);
    assert!(poll(&mut fol, &mut n));
    assert_eq!(nav_dump(&n), inside);
    keys(&mut n, "backspace");
    assert_eq!(n.depth(), 0);
    assert_eq!(json(&n.traj), json(&open(&f.path).unwrap()));
}

/// A pi session is read again whole on every change (a new entry can move the route to
/// another branch): the place, the open step and following carry over.
#[test]
fn following_a_pi_session_read_whole() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/pi/tree.jsonl");
    let all = std::fs::read(&src).unwrap();
    let ends = line_ends(&all);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("2026-03-01T10-00-00-000Z_s.jsonl");
    // Up to the failing test of turn 1 (line 10).
    std::fs::write(&path, &all[..ends[9]]).unwrap();
    let (t, mut fol) = Follower::open(&path).unwrap();
    let mut n = ReaderNav::new(t, false, 0);
    keys(&mut n, "end");
    assert!(n.following);
    let mut at = ends[9];
    for &e in &ends[10..] {
        append(&path, &all[at..e]);
        at = e;
        assert!(poll(&mut fol, &mut n));
        assert_eq!(n.turn, n.model.turns.len() - 1, "following keeps the latest turn");
        assert_eq!(json(&n.traj), json(&open(&path).unwrap()));
    }
    assert_eq!(n.model.turns.len(), 3);
    // Open a step of turn 1, stop following; a reread keeps it open.
    keys(&mut n, "[ [");
    assert!(!n.following);
    assert_eq!(n.turn, 0);
    let before = n.rows();
    let last: serde_json::Value = serde_json::from_slice(&all[ends[ends.len() - 2]..ends[ends.len() - 1]]).unwrap();
    let label = format!(
        r#"{{"type":"label","id":"zz000001","parentId":"{}","timestamp":"2026-03-01T10:09:00.000Z","targetId":"{}","label":"x"}}"#,
        last["id"].as_str().unwrap(),
        last["id"].as_str().unwrap()
    ) + "\n";
    append(&path, label.as_bytes());
    assert!(poll(&mut fol, &mut n));
    assert_eq!(n.turn, 0);
    assert_eq!(n.rows(), before);
}

/// 05 M2-8: the 概览 tab. Its rows open the conversation there, and Backspace comes back
/// (03 §8 C6); n goes to the first place worth a look.
#[test]
fn overview_tab_and_back() {
    let f = fx(fixtures_gen::basic(), "basic.jsonl");
    let mut n = nav(&f);
    keys(&mut n, "1");
    assert_eq!(n.page, Page::Overview);
    let o = n.overview();
    assert_eq!(o.result, "改了 2 个文件，测试失败 1 次后全部通过。已提交 1a2b3c4。");
    assert_eq!(o.asks.len(), 3);
    // The file row: the conversation at its first edit.
    let file = o.files.iter().find(|f| f.path == "src/parser.rs").unwrap();
    n.open_at(file.seq);
    assert_eq!(n.page, Page::Convo);
    assert_eq!(n.selected().map(|s| s.0), Some(1));
    keys(&mut n, "backspace");
    assert_eq!(n.page, Page::Overview);
    // j does nothing here; n opens the failed test in the conversation.
    keys(&mut n, "j n");
    assert_eq!((n.page, n.selected()), (Page::Convo, Some((1, 4))));
    keys(&mut n, "backspace");
    assert_eq!(n.page, Page::Overview);
    keys(&mut n, "2");
    assert_eq!(n.page, Page::Convo);
}

/// 05 M2-9: the 改动 tab. j/k pick a file, Enter shows its first change in the conversation and
/// Backspace comes back to the same file; a file row of the 概览 opens that file here.
#[test]
fn changes_tab_and_back() {
    let f = fx(fixtures_gen::changes(), "0b0e0000-0000-4000-8000-000000000006.jsonl");
    let mut n = nav(&f);
    keys(&mut n, "3");
    assert_eq!(n.page, Page::Changes);
    let files: Vec<String> = n.changed_files().into_iter().map(|f| f.path).collect();
    assert_eq!(files, ["src/main.rs", "src/config.rs", "tests/timeout.rs", "CHANGELOG.md"]);
    let c = n.changes();
    assert!(c.files[1].undone && !c.files[2].undone);
    assert_eq!(c.files[3].changes[0].change.place(), "第 2 回合 · 第 4 步 · 子代理 Add a changelog entry");
    keys(&mut n, "j k j");
    assert_eq!(n.changes_file, 1);
    keys(&mut n, "enter");
    assert_eq!((n.page, n.selected()), (Page::Convo, Some((1, 2))));
    keys(&mut n, "backspace");
    assert_eq!((n.page, n.changes_file), (Page::Changes, 1));
    // From the overview's file row, and back.
    keys(&mut n, "1");
    n.show_file("tests/timeout.rs");
    assert_eq!((n.page, n.changes_file), (Page::Changes, 2));
    keys(&mut n, "backspace");
    assert_eq!(n.page, Page::Overview);
    // 原文 and back keeps the page.
    keys(&mut n, "3 4");
    assert_eq!(n.page, Page::Raw);
    keys(&mut n, "backspace");
    assert_eq!(n.page, Page::Changes);
}

/// 05 M5-4, 01 L-1: one key labels what is focused; capitals label the whole trajectory.
#[test]
fn codebook_keys_label_the_focused_row() {
    let f = fx(fixtures_gen::basic(), "basic.jsonl");
    let mut n = nav(&f);
    // Without the index's labels the keys are not the reader's.
    assert!(!n.key("b"));
    let data = tempfile::tempdir().unwrap();
    n.attach_labels(data.path());
    // Opening and reading do not make the labels file; the first mark does.
    assert!(n.rows().iter().all(|r| r.marks.is_empty()));
    assert!(!tscope_store::labels::Labels::exists(data.path()));
    // Off the 对话 page a lowercase key labels nothing (the row is not on screen).
    n.show_page(Page::Overview);
    assert!(!n.key("b"));
    n.show_page(Page::Convo);
    // Focus is on a segment: the mark goes on the turn's message.
    keys(&mut n, "b");
    assert_eq!(n.marked.as_deref(), Some("标了 失败"));
    assert_eq!(n.rows()[0].marks, ["失败"]);
    // Into the segment, on its second step.
    keys(&mut n, "enter j j u");
    let rows = n.rows();
    let on: Vec<_> = rows.iter().filter(|r| !r.marks.is_empty()).map(|r| (r.key.clone(), r.marks.clone())).collect();
    assert_eq!(
        on,
        [("t1.p".to_string(), vec!["失败".to_string()]), ("t1.n2".to_string(), vec!["首个失败".to_string()])]
    );
    n.show_page(Page::Overview);
    keys(&mut n, "G");
    assert_eq!(n.trajectory_marks(), ["通过"]);
    n.show_page(Page::Convo);
    keys(&mut n, "G");
    assert_eq!(n.marked.as_deref(), Some("去掉整条 通过"));
    assert!(n.trajectory_marks().is_empty());
    // Another key clears the message.
    keys(&mut n, "j");
    assert_eq!(n.marked, None);
    let all = tscope_store::labels::Labels::open(data.path()).unwrap().list(None).unwrap();
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|l| l.traj == tscope_service::index::traj_id_of(&n.traj)));
}

/// 01 L-1: `m` writes a note on the focused step, `M` on the whole trajectory; the box is
/// modal, Esc drops the edit, an empty note takes it off.
#[test]
fn notes_on_a_step_and_on_the_trajectory() {
    let f = fx(fixtures_gen::basic(), "basic.jsonl");
    let mut n = nav(&f);
    // Without the index's labels there is nowhere to keep a note.
    assert!(!n.key("m"));
    let data = tempfile::tempdir().unwrap();
    n.attach_labels(data.path());
    n.show_page(Page::Convo);
    keys(&mut n, "enter j j m");
    let b = n.note.clone().expect("open");
    assert_eq!((b.what.as_str(), b.draft.as_str()), ("第 1.2 步", ""));
    // Keys are the box's: j does not move, b does not label.
    n.note_type("超时没重试");
    keys(&mut n, "j b backspace");
    assert_eq!(n.note.as_ref().unwrap().draft, "超时没重");
    keys(&mut n, "enter");
    assert_eq!(n.marked.as_deref(), Some("记下了第 1.2 步的笔记"));
    let on: Vec<_> = n.rows().into_iter().filter(|r| !r.marks.is_empty()).map(|r| (r.key, r.marks)).collect();
    assert_eq!(on, [("t1.n2".to_string(), vec!["笔记：超时没重".to_string()])]);
    // Opening again shows the note; Esc keeps it as it was.
    keys(&mut n, "m");
    assert_eq!(n.note.as_ref().unwrap().draft, "超时没重");
    n.set_note_draft("别的");
    keys(&mut n, "escape");
    assert!(n.note.is_none());
    assert_eq!(n.rows().iter().filter(|r| !r.marks.is_empty()).count(), 1);
    // On the whole trajectory, from any page.
    n.show_page(Page::Overview);
    keys(&mut n, "M");
    n.note_type("值得复盘");
    keys(&mut n, "enter");
    assert_eq!(n.trajectory_marks(), ["笔记：值得复盘"]);
    assert_eq!(n.marked.as_deref(), Some("记下了整条会话的笔记"));
    // Lowercase m off the 对话 page notes nothing.
    assert!(!n.key("m"));
    // Emptied, the note goes.
    n.show_page(Page::Convo);
    keys(&mut n, "m");
    n.set_note_draft("  ");
    keys(&mut n, "enter");
    assert_eq!(n.marked.as_deref(), Some("删了第 1.2 步的笔记"));
    let all = tscope_store::labels::Labels::open(data.path()).unwrap().list(None).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].code.as_str(), all[0].note.as_str(), all[0].seq), ("note", "值得复盘", None));
    // A long note is cut beside its step; the box opens it whole.
    let long = "这一步其实没有失败，是测试本身写错了断言，后面那次修改才是真正的问题所在";
    keys(&mut n, "M");
    n.set_note_draft(long);
    keys(&mut n, "enter");
    assert_eq!(n.trajectory_marks(), [format!("笔记：{}…", long.chars().take(24).collect::<String>())]);
    keys(&mut n, "M");
    assert_eq!(n.note.as_ref().unwrap().draft, long);
}

#[test]
fn rows_other_than_the_text_have_a_tag_and_a_target() {
    // design/v4 b3-states 对话页 · 正文以外的行: a small tag, the line, Enter's target on the right.
    let f = fx(fixtures_gen::messy(), "messy.jsonl");
    let mut n = nav(&f);
    keys(&mut n, "v");
    let rows = n.rows();
    let reads = rows.iter().find(|r| r.kind == RowKind::Reads).expect("读了 row in the flat view");
    assert_eq!((reads.tag.as_str(), reads.right.as_str()), ("读了", "第 1–2 步 ▸"));
    assert!(!reads.title.starts_with("读 "), "{}", reads.title);
    let stop = rows.iter().find(|r| r.tag == "中断").expect("中断 row");
    assert_eq!(stop.title, "你中断了，模型停在第 5 步");
    assert!(stop.failed);
    // Turn 2: a broken line and a compaction open the raw record.
    keys(&mut n, "]");
    let rows = n.rows();
    let broken = rows.iter().find(|r| r.tag == "坏行").expect("坏行 row");
    assert!(broken.title.ends_with("行不是有效的 JSON，跳过了"), "{}", broken.title);
    for r in [broken, rows.iter().find(|r| r.tag == "压缩").expect("压缩 row")] {
        assert!(r.focusable && r.seq.is_some(), "{r:?}");
        assert_eq!(r.right, "在原文里看 ▸");
    }
    // Turn 3 ends with the 43 minutes before turn 4: 离开, with both clock times.
    keys(&mut n, "]");
    let rows = n.rows();
    let quiet = rows.last().unwrap();
    assert_eq!(quiet.tag, "离开");
    assert!(quiet.title.ends_with("没有动静"), "{}", quiet.title);
    assert!(quiet.right.contains('–'), "{}", quiet.right);
    // Turn 4 is the last: nothing after it.
    keys(&mut n, "]");
    assert!(n.rows().iter().all(|r| r.tag != "离开"));
}
