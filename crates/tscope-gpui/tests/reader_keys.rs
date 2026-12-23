//! 05 M1-7: a key script runs on the real window (GPUI's TestAppContext, no screen); the reader
//! state read back from the view must print the same as `tscope read --dump` with the matching
//! flags, and the rows the view draws must be the service's rows. Synthetic sessions only.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::TestAppContext;
use tscope_gpui::ReaderView;
use tscope_gpui::theme::Theme;
use tscope_service::dump::{DumpOpts, dump};
use tscope_service::nav::{Page, ReaderNav};
use tscope_service::{ReaderOpts, Rules, build, open};

fn cli_dump(path: &std::path::Path, turn: usize, opts: ReaderOpts) -> String {
    let t = open(path).unwrap();
    dump(&build(&t, &Rules::builtin(), &opts), DumpOpts { expand_all: false, turn: Some(turn) })
}

#[gpui::test]
fn reader_keys(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures_gen::basic()).unwrap();
    let path = dir.path().join("basic.jsonl");
    let nav = ReaderNav::new(open(&path).unwrap(), false, 0);
    let theme = Rc::new(Theme::load(&[]));
    cx.update(gpui_kit::init);
    let (view, cx) = cx.add_window_view(|window, cx| ReaderView::new(nav, theme, Some(false), window, cx));

    let state = |cx: &mut gpui::VisualTestContext| {
        view.read_with(cx, |v, _| {
            assert_eq!(v.rows(), v.nav.rows().as_slice(), "the view draws the service's rows");
            (dump(&v.nav.model, v.nav.dump_opts()), v.nav.selected(), v.nav.page, v.nav.help)
        })
    };

    // Open the first segment, move to its second step, open the detail.
    cx.simulate_keystrokes("enter j j enter");
    let (text, selected, page, _) = state(cx);
    assert_eq!(selected, Some((1, 2)));
    assert_eq!(page, Page::Convo);
    let mut expand = HashMap::new();
    expand.insert("t1.s1".to_string(), true);
    assert_eq!(
        text,
        cli_dump(&path, 1, ReaderOpts { selected: Some((1, 2)), expand: expand.clone(), ..Default::default() })
    );

    // Close the detail, go to turn 2, switch it to one row per call.
    cx.simulate_keystrokes("escape ] v");
    let (text, selected, _, _) = state(cx);
    assert_eq!(selected, None);
    let mut flat = HashSet::new();
    flat.insert(2);
    assert_eq!(
        text,
        cli_dump(&path, 2, ReaderOpts { expand: expand.clone(), flat_turns: flat.clone(), ..Default::default() })
    );

    // Jump to the failed test, open the raw page, come back.
    cx.simulate_keystrokes("n o");
    let (_, selected, page, _) = state(cx);
    assert_eq!((selected, page), (Some((1, 4)), Page::Raw));
    cx.simulate_keystrokes("backspace");
    let (text, selected, page, _) = state(cx);
    assert_eq!((selected, page), (Some((1, 4)), Page::Convo));
    expand.insert("t1.s3".to_string(), true);
    assert_eq!(
        text,
        cli_dump(&path, 1, ReaderOpts { selected: Some((1, 4)), expand, flat_turns: flat, ..Default::default() })
    );

    // Help opens and closes; keys the reader does not use change nothing.
    cx.simulate_keystrokes("?");
    assert!(state(cx).3);
    cx.simulate_keystrokes("escape z ctrl-j");
    let (after, _, _, help) = state(cx);
    assert!(!help);
    assert_eq!(after, text);
}

/// Opening a round far down a long turn must not jump the list back to the top (05 M1-7:
/// folding re-lays out only that part).
#[gpui::test]
fn folding_keeps_the_scroll_position(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures_gen::long_turn(1, 1500)).unwrap();
    let path = dir.path().join("long-turn.jsonl");
    let nav = ReaderNav::new(open(&path).unwrap(), false, 0);
    let theme = Rc::new(Theme::load(&[]));
    cx.update(gpui_kit::init);
    let (view, cx) = cx.add_window_view(|window, cx| ReaderView::new(nav, theme, Some(false), window, cx));
    let rounds = view.read_with(cx, |v, _| v.rows().iter().filter(|r| r.open.is_some()).count());
    assert!(rounds > 80, "the long turn has many rounds: {rounds}");
    for _ in 0..60 {
        cx.simulate_keystrokes("j");
    }
    cx.run_until_parked();
    let before = view.read_with(cx, |v, _| v.scroll_top().item_ix);
    assert!(before > 20, "moving down scrolled the list: top item {before}");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let (after, opened) = view.read_with(cx, |v, _| {
        let f = v.rows().iter().find(|r| r.focused).unwrap();
        (v.scroll_top().item_ix, f.open)
    });
    assert_eq!(opened, Some(true));
    assert!(after + 5 >= before, "list jumped from item {before} to {after}");
}

/// Enter on a subagent step opens its own reader in the same window; Backspace comes back
/// (03 §6.1). A dropped file replaces the session; a file that cannot be read leaves it alone.
#[gpui::test]
fn subagent_and_open_path(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut all = fixtures_gen::subagent();
    all.extend(fixtures_gen::basic());
    fixtures_gen::write_all(dir.path(), &all).unwrap();
    let main = dir.path().join("0b0e0000-0000-4000-8000-000000000003.jsonl");
    let sub = dir.path().join("0b0e0000-0000-4000-8000-000000000003/subagents/agent-a5f3c2e1.jsonl");
    let nav = ReaderNav::new(open(&main).unwrap(), false, 0);
    let theme = Rc::new(Theme::load(&[]));
    cx.update(gpui_kit::init);
    let (view, cx) = cx.add_window_view(|window, cx| ReaderView::new(nav, theme, Some(false), window, cx));
    let state = |cx: &mut gpui::VisualTestContext| {
        view.read_with(cx, |v, _| {
            assert_eq!(v.rows(), v.nav.rows().as_slice(), "the view draws the service's rows");
            (dump(&v.nav.model, v.nav.dump_opts()), v.nav.depth())
        })
    };
    cx.simulate_keystrokes("enter j");
    let (parent, _) = state(cx);
    cx.simulate_keystrokes("enter");
    let (text, depth) = state(cx);
    assert_eq!(depth, 1);
    assert_eq!(text, cli_dump(&sub, 1, ReaderOpts { subagent: true, ..Default::default() }));
    cx.simulate_keystrokes("backspace");
    assert_eq!(state(cx), (parent, 0));

    // A search and an open copy menu belong to this session: entering a subagent from the
    // outline drops both, the box included.
    use tscope_service::nav::OutlineKind;
    view.update_in(cx, |v, window, cx| v.set_search("cargo", window, cx));
    view.update(cx, |v, cx| v.select_step(2, cx));
    cx.simulate_keystrokes("c");
    assert!(view.read_with(cx, |v, _| v.nav.copy_menu && !v.nav.query.is_empty()));
    let i =
        view.read_with(cx, |v, _| v.outline_items().iter().position(|it| it.kind == OutlineKind::Subagent).unwrap());
    view.update(cx, |v, cx| v.click_outline(i, cx));
    cx.run_until_parked();
    view.read_with(cx, |v, cx| {
        assert_eq!((v.nav.depth(), v.nav.query.as_str(), v.nav.copy_menu), (1, "", false));
        assert_eq!(v.search_input().read(cx).value().as_ref(), "");
    });
    cx.simulate_keystrokes("backspace");
    let (text, depth) = state(cx);
    assert_eq!(depth, 0);

    // A file that is not there: the session stays, the window says why.
    let missing = dir.path().join("missing.jsonl");
    view.update_in(cx, |v, window, cx| v.open_path(&missing, window, cx));
    assert!(view.read_with(cx, |v, _| v.notice().unwrap().contains("missing.jsonl")));
    assert_eq!(state(cx), (text.clone(), 0), "still the same session");
    // Another file: it opens on its first turn, and the old history is gone.
    let basic = dir.path().join("basic.jsonl");
    // A finished session (not written to lately), so it opens on its first turn.
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(600);
    std::fs::File::options().write(true).open(&basic).unwrap().set_modified(old).unwrap();
    view.update_in(cx, |v, window, cx| v.open_path(&basic, window, cx));
    let (now, depth) = state(cx);
    assert_eq!(depth, 0);
    assert_ne!(now, text);
    assert_eq!(now, cli_dump(&basic, 1, ReaderOpts::default()));
    assert!(view.read_with(cx, |v, _| v.notice().is_none()));
}

/// The outline the window draws is the service's; clicking a compaction shows its turn, and
/// clicking a subagent opens it.
#[gpui::test]
fn outline_clicks(cx: &mut TestAppContext) {
    use tscope_service::nav::OutlineKind;
    let dir = tempfile::tempdir().unwrap();
    let mut all = fixtures_gen::subagent();
    all.extend(fixtures_gen::messy());
    fixtures_gen::write_all(dir.path(), &all).unwrap();
    let theme = Rc::new(Theme::load(&[]));
    let nav = ReaderNav::new(open(&dir.path().join("messy.jsonl")).unwrap(), false, 0);
    cx.update(gpui_kit::init);
    let (view, cx) = cx.add_window_view(|window, cx| ReaderView::new(nav, theme.clone(), Some(false), window, cx));
    let i = view.read_with(cx, |v, _| {
        assert_eq!(v.outline_items(), v.nav.outline().as_slice());
        v.outline_items().iter().position(|it| it.kind == OutlineKind::Compaction).unwrap()
    });
    view.update(cx, |v, cx| v.click_outline(i, cx));
    view.read_with(cx, |v, _| {
        assert_eq!(v.nav.turn, v.outline_items()[i].turn);
        assert_eq!(v.rows(), v.nav.rows().as_slice());
    });

    let main = dir.path().join("0b0e0000-0000-4000-8000-000000000003.jsonl");
    view.update_in(cx, |v, window, cx| v.open_path(&main, window, cx));
    let i =
        view.read_with(cx, |v, _| v.outline_items().iter().position(|it| it.kind == OutlineKind::Subagent).unwrap());
    view.update(cx, |v, cx| v.click_outline(i, cx));
    assert_eq!(view.read_with(cx, |v, _| v.nav.depth()), 1);
    cx.simulate_keystrokes("backspace");
    assert_eq!(view.read_with(cx, |v, _| (v.nav.depth(), v.rows() == v.nav.rows().as_slice())), (0, true));
}

/// Tabs, the detail footer and "展开" go through the view's own handlers to the service.
#[gpui::test]
fn tabs_footer_and_more_output(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures_gen::basic()).unwrap();
    let nav = ReaderNav::new(open(&dir.path().join("basic.jsonl")).unwrap(), false, 0);
    let theme = Rc::new(Theme::load(&[]));
    cx.update(gpui_kit::init);
    let (view, cx) = cx.add_window_view(|window, cx| ReaderView::new(nav, theme, Some(false), window, cx));
    view.update(cx, |v, cx| v.select_step(3, cx));
    view.read_with(cx, |v, _| {
        assert_eq!(v.nav.selected(), Some((1, 3)));
        assert_eq!(v.rows(), v.nav.rows().as_slice());
    });
    view.update(cx, |v, cx| v.show_page(Page::Raw, cx));
    assert_eq!(view.read_with(cx, |v, _| v.nav.page), Page::Raw);
    cx.simulate_keystrokes("2");
    assert_eq!(view.read_with(cx, |v, _| (v.nav.page, v.nav.selected())), (Page::Convo, Some((1, 3))));
    // Nothing folded in this short output: "展开" changes nothing and does not fail.
    view.update(cx, |v, cx| v.more_output(cx));
    assert_eq!(view.read_with(cx, |v, _| v.nav.selected()), Some((1, 3)));
}

/// c opens the 复制 menu, a number copies that entry to the clipboard; the mode switch only
/// changes how the detail is drawn.
#[gpui::test]
fn copy_menu_writes_the_clipboard(cx: &mut TestAppContext) {
    use tscope_service::nav::Mode;
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures_gen::basic()).unwrap();
    let nav = ReaderNav::new(open(&dir.path().join("basic.jsonl")).unwrap(), false, 0);
    let theme = Rc::new(Theme::load(&[]));
    cx.update(gpui_kit::init);
    let (view, cx) = cx.add_window_view(|window, cx| ReaderView::new(nav, theme, Some(false), window, cx));
    cx.simulate_keystrokes("enter j j enter c");
    let items = view.read_with(cx, |v, _| {
        assert!(v.nav.copy_menu);
        v.nav.copy_items()
    });
    cx.simulate_keystrokes("3");
    assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()), Some(items[2].text.clone()));
    view.read_with(cx, |v, _| {
        assert!(!v.nav.copy_menu);
        assert_eq!(v.copied(), Some(format!("已复制：{}", items[2].label).as_str()));
    });
    for m in [Mode::Literal, Mode::Parsed, Mode::Source, Mode::Rendered] {
        view.update(cx, |v, cx| v.set_mode(m, cx));
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |v, _| v.nav.mode), m);
    }
}

/// `/` puts the keys in the search box: typed letters (j, n) go into the box, not to the
/// reader. Enter goes to the first hit and gives the keys back; Esc clears the search.
#[gpui::test]
fn search_box_takes_the_keys(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures_gen::basic()).unwrap();
    let nav = ReaderNav::new(open(&dir.path().join("basic.jsonl")).unwrap(), false, 0);
    let theme = Rc::new(Theme::load(&[]));
    cx.update(gpui_kit::init);
    let (view, cx) = cx.add_window_view(|window, cx| ReaderView::new(nav, theme, Some(false), window, cx));
    let before = view.read_with(cx, |v, _| v.rows().to_vec());
    cx.simulate_keystrokes("/");
    assert!(view.read_with(cx, |v, _| v.nav.searching));
    // Keys the reader binds (j n p c 2 5 o v [ ]) are letters in the box.
    cx.simulate_keystrokes("j n p c 2 5 o v [ ]");
    view.read_with(cx, |v, cx| {
        assert_eq!(v.search_input().read(cx).value().as_ref(), "jnpc25ov[]");
        assert_eq!((v.nav.selected(), v.nav.page, v.nav.copy_menu, v.nav.turn), (None, Page::Convo, false, 0));
        assert_eq!(v.rows(), before.as_slice());
    });
    view.update_in(cx, |v, window, cx| v.search_input().update(cx, |s, cx| s.set_value("", window, cx)));
    cx.simulate_input("test resu");
    cx.simulate_input("lt");
    view.read_with(cx, |v, _| {
        assert_eq!(v.nav.query, "test result");
        assert!(v.nav.hits().0 >= 2);
        assert_eq!(v.nav.selected(), None, "typing moved nothing in the reader");
        assert_eq!(v.rows().iter().filter(|r| r.focused).count(), 1);
        assert_ne!(v.rows(), before.as_slice(), "hit rows are marked");
    });
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |v, _| {
        assert!(!v.nav.searching);
        assert_eq!(v.nav.hits().1, Some(1));
        assert!(v.nav.selected().is_some());
        assert_eq!(v.rows(), v.nav.rows().as_slice());
    });
    // The keys are the reader's again: n goes to the next hit.
    cx.simulate_keystrokes("n");
    assert_eq!(view.read_with(cx, |v, _| v.nav.hits().1), Some(2));
    // Back in the box, Esc clears the search and leaves the box.
    cx.simulate_keystrokes("/ escape");
    view.read_with(cx, |v, cx| {
        assert!(!v.nav.searching);
        assert_eq!(v.nav.query, "");
        assert_eq!(v.search_input().read(cx).value().as_ref(), "");
    });
}

/// 01 LV-2 in the window: a file written to recently opens on its latest turn and follows
/// it as it grows; moving by hand stops that, End starts it again.
#[gpui::test]
fn follows_a_growing_file(cx: &mut TestAppContext) {
    use std::io::Write;
    use tscope_service::follow::Follower;
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures_gen::big_with(3, 1000, "g.jsonl")).unwrap();
    let path = dir.path().join("g.jsonl");
    let all = std::fs::read(&path).unwrap();
    let ends: Vec<usize> = all.iter().enumerate().filter(|(_, b)| **b == b'\n').map(|(i, _)| i + 1).collect();
    let cut = |k: usize| ends[ends.len() * k / 4];
    std::fs::write(&path, &all[..cut(1)]).unwrap();
    let grow_to = |to: usize, from: usize| {
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(&all[from..to]).unwrap();
    };
    let (traj, follower) = Follower::open(&path).unwrap();
    let nav = ReaderNav::new(traj, false, 0);
    let theme = Rc::new(Theme::load(&[]));
    cx.update(gpui_kit::init);
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut v = ReaderView::new(nav, theme, Some(false), window, cx);
        v.follow(follower, true, window, cx);
        v
    });
    let state = |cx: &mut gpui::VisualTestContext| {
        view.read_with(cx, |v, _| {
            assert_eq!(v.rows(), v.nav.rows().as_slice());
            (v.nav.turn, v.nav.model.turns.len(), v.following(), v.is_live())
        })
    };
    let (turn, turns, following, live) = state(cx);
    assert!(live && following);
    assert_eq!(turn, turns - 1, "opens on the latest turn");

    grow_to(cut(2), cut(1));
    cx.executor().advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    let (turn, turns2, following, _) = state(cx);
    assert!(turns2 > turns, "new turns were read");
    assert!(following);
    assert_eq!(turn, turns2 - 1, "and followed");

    cx.simulate_keystrokes("k");
    let (turn, _, following, _) = state(cx);
    assert!(!following);
    grow_to(cut(3), cut(2));
    cx.executor().advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    let (after, turns3, following, _) = state(cx);
    assert!(turns3 > turns2);
    assert_eq!((after, following), (turn, false), "not following: the place stays");

    cx.simulate_keystrokes("end");
    let (turn, turns, following, _) = state(cx);
    assert!(following);
    assert_eq!(turn, turns - 1);
    let whole = serde_json::to_value(open(&path).unwrap()).unwrap();
    let shown = view.read_with(cx, |v, _| serde_json::to_value(&v.nav.traj).unwrap());
    assert_eq!(shown, whole);
}

/// 01 L-1: m opens the note box, which takes the keys (j and b are typed); Enter keeps the
/// note on the focused step, Esc drops an edit.
#[gpui::test]
fn note_box_takes_the_keys(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures_gen::basic()).unwrap();
    let data = dir.path().join("index");
    let mut nav = ReaderNav::new(open(&dir.path().join("basic.jsonl")).unwrap(), false, 0);
    nav.attach_labels(&data);
    let theme = Rc::new(Theme::load(&[]));
    cx.update(gpui_kit::init);
    let (view, cx) = cx.add_window_view(|window, cx| ReaderView::new(nav, theme, Some(false), window, cx));
    cx.simulate_keystrokes("enter j j m");
    view.read_with(cx, |v, _| assert_eq!(v.nav.note.as_ref().unwrap().what, "第 1.2 步"));
    cx.simulate_input("jb 没重试");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |v, _| {
        assert!(v.nav.note.is_none());
        assert_eq!(v.nav.focus_key(), Some("t1.n2"), "j was typed, not a move");
        let on: Vec<_> = v.rows().iter().filter(|r| !r.marks.is_empty()).map(|r| r.marks.clone()).collect();
        assert_eq!(on, [vec!["笔记：jb 没重试".to_string()]]);
        assert_eq!(v.nav.marked.as_deref(), Some("记下了第 1.2 步的笔记"));
    });
    // Again: the box holds the note; Esc keeps it as it was, and the keys are the reader's.
    cx.simulate_keystrokes("m");
    cx.simulate_input("！");
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |v, _| {
        assert!(v.nav.note.is_none());
        assert!(v.rows().iter().any(|r| r.marks == ["笔记：jb 没重试"]));
    });
    cx.simulate_keystrokes("3");
    view.read_with(cx, |v, _| assert_eq!(v.nav.page, Page::Changes));
}

/// 06 M6-11 in the window: space starts the 回放 (on the session strip), which moves on by the clock; space
/// pauses, + and − change the speed, Esc stops it.
#[gpui::test]
fn the_timeline_replays(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures_gen::basic()).unwrap();
    let nav = ReaderNav::new(open(&dir.path().join("basic.jsonl")).unwrap(), false, 0);
    let theme = Rc::new(Theme::load(&[]));
    cx.update(gpui_kit::init);
    let (view, cx) = cx.add_window_view(|window, cx| ReaderView::new(nav, theme, Some(false), window, cx));
    cx.simulate_keystrokes("space");
    let (playing, line) = view.read_with(cx, |v, _| (v.nav.replay_playing(), v.nav.replay_line()));
    assert!(playing);
    assert!(line.unwrap().starts_with("▶ 回放 1× · "));
    cx.simulate_keystrokes("+ + space");
    let (speed, playing) = view.read_with(cx, |v, _| (v.nav.replay.as_ref().unwrap().speed, v.nav.replay_playing()));
    assert_eq!((speed, playing), (5, false));
    // Played on by hand (the window's timer reads the wall clock): the view draws the moment.
    cx.simulate_keystrokes("space");
    view.update(cx, |v, _| v.nav.replay_tick(60_000));
    cx.run_until_parked();
    let played = view.read_with(cx, |v, _| v.nav.replay.as_ref().unwrap().played);
    assert!(played > 0);
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |v, _| v.nav.replay.is_none()));
}
