//! 01 L-3 in the window: the 审查队列 page. A label put on in the reader takes the row off on
//! the way back, the cursor on the next; the query box takes its keys. Synthetic sessions only.

use std::rc::Rc;

use fixtures_gen::{Fixture, START, Session};
use gpui::{TestAppContext, VisualTestContext};
use tscope_gpui::AppView;
use tscope_gpui::app::{AppOpts, Screen};
use tscope_gpui::theme::Theme;

#[gpui::test]
fn the_review_queue(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let projects = home.join(".claude/projects/-work-demo");
    let files: Vec<_> = (0..3)
        .map(|i| {
            let mut s = Session::new(&format!("s{i:02}"), "/w", START + i * 60_000);
            s.prompt(&format!("任务 {i}"));
            s.bash("./run.sh", "Run", "ok\n", 0);
            Fixture { path: format!("s{i:02}.jsonl").into(), body: s.finish() }
        })
        .collect();
    fixtures_gen::write_all(&projects, &files).unwrap();
    let data = dir.path().join("index");
    let mut store = tscope_service::index::open_store(&data).unwrap();
    for s in tscope_service::sources::defaults(&home) {
        tscope_service::index::index_scan(&mut store, &tscope_service::index::scan(&s), &mut |_| {}).unwrap();
    }
    drop(store);
    let o = AppOpts {
        theme: Rc::new(Theme::load(&[])),
        forced_dark: Some(false),
        home: Some(home.clone()),
        config: Some(dir.path().join("config")),
        data: data.clone(),
        hold_at: None,
        tz_offset_min: 0,
        start_search: None,
        start_dataset: None,
        start_open: None,
        start_drop: None,
        start_task: None,
        report: None,
        llm: None,
    };
    cx.update(gpui_kit::init);
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(o, window, cx));
    app.update_in(cx, |v, window, cx| v.enter_review(window, cx));
    cx.run_until_parked();
    let vm = |cx: &mut VisualTestContext| app.read_with(cx, |v, _| (v.review_vm().unwrap(), v.cursor));
    let titles = |cx: &mut VisualTestContext| {
        vm(cx).0.rows.iter().map(|r| r["title"].as_str().unwrap().to_string()).collect::<Vec<_>>()
    };
    assert_eq!(vm(cx).0.progress, "0 条看过了 · 还有 3 条");
    assert_eq!(titles(cx), ["任务 2", "任务 1", "任务 0"]);
    // The selected one's preview beside, as on 会话.
    let previewed = |cx: &mut VisualTestContext| {
        app.read_with(cx, |v, _| v.preview().map(|p| p.path.clone()).zip(v.selected_session().map(|r| r.path.clone())))
    };
    let (p, r) = previewed(cx).expect("a preview");
    assert_eq!(p, r);

    cx.simulate_keystrokes("j enter");
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Reader);
    cx.simulate_keystrokes("G backspace");
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Review);
    assert_eq!(vm(cx).0.progress, "2 条看过了 · 还有 1 条");
    assert_eq!(titles(cx), ["任务 2", "任务 0"]);
    assert_eq!(vm(cx).1, 1, "on the next one");
    assert_eq!(vm(cx).0.took.unwrap().text, "整条标了 通过，从队里拿掉了");
    // Ctrl+Z puts it back, the cursor on it.
    cx.simulate_keystrokes("ctrl-z");
    assert_eq!(titles(cx), ["任务 2", "任务 1", "任务 0"]);
    assert_eq!(vm(cx).1, 1);
    // A capital labels it here; M writes a note on the next (typed into its box), and that
    // takes it off too.
    cx.simulate_keystrokes("B");
    assert_eq!(titles(cx), ["任务 2", "任务 0"]);
    assert_eq!(vm(cx).0.took.unwrap().text, "整条标了 失败，从队里拿掉了");
    cx.simulate_keystrokes("M");
    assert!(app.read_with(cx, |v, _| v.review_noting()));
    cx.simulate_input("看过 j");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(!app.read_with(cx, |v, _| v.review_noting()));
    assert_eq!(titles(cx), ["任务 2"], "the j was typed into the note, not a skip");
    assert_eq!(vm(cx).0.took.unwrap().text, "写了一条笔记，从队里拿掉了");
    // Past the last one: seen through; Enter queues the skipped again.
    cx.simulate_keystrokes("k j");
    let e = vm(cx).0.empty.expect("seen through");
    assert_eq!(e.head, "这一队 3 条都看过了");
    assert!(e.again);
    cx.simulate_keystrokes("enter");
    assert!(vm(cx).0.empty.is_none());
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Review);

    cx.simulate_keystrokes("/");
    app.update_in(cx, |v, window, cx| {
        v.review_query_input().update(cx, |s, cx| s.set_value("", window, cx));
    });
    cx.simulate_input("| where path ~ \"s02\" | select traj_id, path");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Review, "Enter ran the query, it did not open a row");
    assert_eq!(titles(cx), ["任务 2"]);
    assert_eq!(vm(cx).0.progress, "0 条看过了 · 还有 1 条");
    cx.simulate_keystrokes("/");
    cx.simulate_input("xy");
    cx.simulate_keystrokes("backspace left");
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Review, "backspace in the box does not go home");
    let typed = app.read_with(cx, |v, cx| v.review_query_input().read(cx).value().to_string());
    assert_eq!(typed, "| where path ~ \"s02\" | select traj_id, pathx");
    cx.simulate_keystrokes("escape");
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Review);
    let shown = app.read_with(cx, |v, cx| v.review_query_input().read(cx).value().to_string());
    assert_eq!(shown, "| where path ~ \"s02\" | select traj_id, path");
    cx.simulate_keystrokes("escape");
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Home);
}
