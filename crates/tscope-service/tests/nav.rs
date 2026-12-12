//! Key scripts against the reader (05 M1-7 `reader_keys`, front-end-independent half).
//! After each script, the state must print the same as `tscope read --dump` with the
//! matching flags. Synthetic sessions only.

use std::collections::{HashMap, HashSet};

use fixtures_gen::Fixture;
use tscope_service::dump::{DumpOpts, dump};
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

    // 5 and 2 switch tabs through the same history as o and Backspace.
    keys(&mut n, "5");
    assert_eq!(n.page, Page::Raw);
    keys(&mut n, "5 2");
    assert_eq!((n.page, n.selected()), (Page::Convo, Some((1, 2))));
    keys(&mut n, "backspace");
    assert_eq!(n.page, Page::Convo);
    // Moving on the 原文 page and tabbing back keeps the step you moved to (03 §8 C3).
    keys(&mut n, "5");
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
