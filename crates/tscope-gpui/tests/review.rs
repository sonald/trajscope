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
        start_task: None,
        report: None,
        llm: None,
    };
    cx.update(gpui_kit::init);
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(o, window, cx));
    app.update_in(cx, |v, window, cx| v.enter_review(window, cx));
    cx.run_until_parked();
    let vm = |cx: &mut VisualTestContext| app.read_with(cx, |v, _| (v.review.as_ref().unwrap().vm(), v.cursor));
    let titles = |cx: &mut VisualTestContext| vm(cx).0.rows.iter().map(|r| r.title.clone()).collect::<Vec<_>>();
    assert_eq!(vm(cx).0.progress, "已标 0 / 3 · 还有 3 条");
    assert_eq!(titles(cx), ["s02.jsonl", "s01.jsonl", "s00.jsonl"]);

    // j skips; Enter opens; a whole-trajectory label; back.
    cx.simulate_keystrokes("j enter");
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Reader);
    cx.simulate_keystrokes("G backspace");
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Review);
    assert_eq!(vm(cx).0.progress, "已标 1 / 3 · 还有 2 条");
    assert_eq!(titles(cx), ["s02.jsonl", "s00.jsonl"]);
    assert_eq!(vm(cx).1, 1, "on the next one");

    // The query box: / focuses it, letters are typed (r is not a page key there), Enter runs.
    cx.simulate_keystrokes("/");
    app.update_in(cx, |v, window, cx| {
        v.review_query_input().update(cx, |s, cx| s.set_value("", window, cx));
    });
    cx.simulate_input("| where path ~ \"s02\" | select traj_id, path");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Review, "Enter ran the query, it did not open a row");
    assert_eq!(titles(cx), ["s02.jsonl"]);
    assert_eq!(vm(cx).0.progress, "已标 0 / 1 · 还有 1 条");
    // Backspace and arrows in the box are the box's: the page stays, one character goes.
    cx.simulate_keystrokes("/");
    cx.simulate_input("xy");
    cx.simulate_keystrokes("backspace left");
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Review, "backspace in the box does not go home");
    let typed = app.read_with(cx, |v, cx| v.review_query_input().read(cx).value().to_string());
    assert_eq!(typed, "| where path ~ \"s02\" | select traj_id, pathx");
    // An edit dropped with Esc: the page stays, the box shows the query that ran.
    cx.simulate_keystrokes("escape");
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Review);
    let shown = app.read_with(cx, |v, cx| v.review_query_input().read(cx).value().to_string());
    assert_eq!(shown, "| where path ~ \"s02\" | select traj_id, path");
    // Esc on the page: home.
    cx.simulate_keystrokes("escape");
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Home);
}
