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
