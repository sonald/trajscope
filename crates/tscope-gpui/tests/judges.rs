//! 05 M5-7 in the window: the 判定列 page with a made-up model service (no network), a key
//! held in memory (no keychain), settings and index in a throwaway folder. Synthetic sessions
//! only.

use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use fixtures_gen::{Fixture, START, Session};
use gpui::{TestAppContext, VisualTestContext};
use serde_json::{Value, json};
use tscope_analysis::llm::Http;
use tscope_gpui::AppView;
use tscope_gpui::app::{AppOpts, Screen};
use tscope_gpui::theme::Theme;
use tscope_service::judge::Stage;
use tscope_service::llm::{Keys, MemoryKeys, Settings};
use tscope_service::shell::LlmEnv;
use tscope_store::labels::{Label, Labels};

/// "是" when the trajectory touched a test (`EDIT_TESTS`), else "否".
#[derive(Default)]
struct Stub(Mutex<Vec<String>>);

impl Http for Stub {
    fn post(&self, _url: &str, _h: &[(&str, String)], body: &Value) -> Result<(u16, Value)> {
        let b = body.to_string();
        self.0.lock().unwrap().push(b.clone());
        let text = if b.contains("EDIT_TESTS") {
            r#"{"claims": [{"text": "是：第 2 步改了测试", "seqs": [2]}]}"#
        } else {
            r#"{"claims": [{"text": "否", "seqs": []}]}"#
        };
        Ok((
            200,
            json!({"model": "claude-opus-5-5", "stop_reason": "end_turn", "content": [{"type": "text", "text": text}], "usage": {"input_tokens": 50, "output_tokens": 10}}),
        ))
    }
}

fn wait(app: &gpui::Entity<AppView>, cx: &mut VisualTestContext) {
    let start = Instant::now();
    loop {
        cx.run_until_parked();
        if !app.read_with(cx, |v, _| v.is_judging()) {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "still working");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[gpui::test]
fn the_judges_page(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let projects = home.join(".claude/projects/-work-demo");
    let mut files = Vec::new();
    for i in 0..10 {
        let name = if i < 5 { format!("EDIT_TESTS {i}") } else { format!("plain {i}") };
        let mut s = Session::new(&format!("s{i:02}"), "/w", START + i as i64 * 60_000);
        s.prompt(&format!("做任务 {name}"));
        s.bash("./run.sh", "Run", "ok\n", 0);
        files.push(Fixture { path: format!("s{i:02}.jsonl").into(), body: s.finish() });
    }
    fixtures_gen::write_all(&projects, &files).unwrap();
    let data = dir.path().join("index");
    let mut store = tscope_service::index::open_store(&data).unwrap();
    for s in tscope_service::sources::defaults(&home) {
        tscope_service::index::index_scan(&mut store, &tscope_service::index::scan(&s), &mut |_| {}).unwrap();
    }
    drop(store);
    let labels = Labels::open(&data).unwrap();
    for i in 0..10 {
        let t = tscope_service::open(&projects.join(format!("s{i:02}.jsonl"))).unwrap();
        let traj = tscope_service::index::traj_id_of(&t);
        let code = if i < 5 { "fail" } else { "pass" };
        labels
            .add(&Label { traj, path: t.path.clone(), seq: None, code: code.into(), note: String::new(), at: 1 })
            .unwrap();
    }
    labels.snapshot().unwrap();
    tscope_service::judge::new(&data, "改测试", "这条轨迹改过测试文件吗？", "fail", "pass").unwrap();

    let config = dir.path().join("config");
    let s = Settings { enabled: true, key_set: true, ..Default::default() };
    s.save(&config).unwrap();
    let keys = Arc::new(MemoryKeys::default());
    keys.set(&s.key_name(), "test-key-9").unwrap();
    let stub = Arc::new(Stub::default());
    let o = AppOpts {
        theme: Rc::new(Theme::load(&[])),
        forced_dark: Some(false),
        home: Some(home.clone()),
        config: Some(config.clone()),
        data: data.clone(),
        hold_at: None,
        tz_offset_min: 0,
        start_search: None,
        start_dataset: None,
        start_open: None,
        start_drop: None,
        start_task: None,
        report: None,
        llm: Some(LlmEnv { config, keys, http: stub.clone() }),
    };
    cx.update(gpui_kit::init);
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(o, window, cx));
    app.update_in(cx, |v, window, cx| v.enter_judges(window, cx));
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Judges);
    let vm = |cx: &mut VisualTestContext| app.read_with(cx, |v, _| v.judges.as_ref().unwrap().vm());
    // The size of the trial is worked out in the background (design/v4 B3); nothing goes.
    wait(&app, cx);
    let c = vm(cx).card.unwrap();
    assert_eq!(c.title, "在你标过的 10 条上试跑");
    assert!(c.lines[2].contains("10 次请求"), "{c:?}");
    assert_eq!(vm(cx).tabs[1].label, "试跑的 10 条");
    assert!(stub.0.lock().unwrap().is_empty());

    // Enter: planned, then the send box; nothing sent. Esc closes it; keys do not leak.
    cx.simulate_keystrokes("enter");
    wait(&app, cx);
    let v = vm(cx);
    assert_eq!(v.stage, Stage::Confirm);
    assert_eq!(v.send.as_ref().unwrap().what, "在人工标过的 10 条上试跑");
    assert!(v.send.as_ref().unwrap().to.ends_with("claude-opus-5-5"));
    cx.simulate_keystrokes("h");
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Judges, "the send box is modal");
    // A click elsewhere and back on 判定列 finds the same send box, not a new idle page.
    app.update_in(cx, |v, window, cx| {
        v.enter_home(window, cx);
        v.enter_judges(window, cx);
    });
    assert_eq!(vm(cx).stage, Stage::Confirm);
    cx.simulate_keystrokes("escape");
    assert_eq!(vm(cx).stage, Stage::Idle);
    assert!(stub.0.lock().unwrap().is_empty());

    // Again, and send: the trial runs and passes.
    cx.simulate_keystrokes("enter");
    wait(&app, cx);
    cx.simulate_keystrokes("enter");
    wait(&app, cx);
    assert_eq!(stub.0.lock().unwrap().len(), 10);
    let v = vm(cx);
    assert_eq!(v.stage, Stage::Idle);
    let t = v.trial.unwrap();
    assert!(t.passed && t.figures[0].big == "100%", "{t:?}");
    // Every session here was labelled: the trial answered all of them.
    assert!(v.judges[0].sub.starts_with("本机会话 · 已对 10 条运行 · "), "{}", v.judges[0].sub);
    assert!(v.steps[1].done && v.steps[2].done);
    let c = v.card.unwrap();
    assert_eq!((c.title.as_str(), c.go.is_none()), ("已对全部 10 条运行", true));
    assert_eq!(c.lines[0], "是 5 · 否 5 · 说不清 0 · 没判定 0");
    assert_eq!(v.tabs[0].label, "不一致 0");
    assert!(v.rows.is_empty());
    assert!(stub.0.lock().unwrap().iter().all(|b| !b.contains("test-key-9")));
    // Tab: the trial's rows; ↓ into the list, j/k there, Enter opens the trajectory.
    cx.simulate_keystrokes("tab");
    let v = vm(cx);
    assert_eq!(v.rows.len(), 10);
    assert!(v.rows.iter().all(|r| r.agree == Some(true)));
    cx.simulate_keystrokes("down j");
    let v = vm(cx);
    assert_eq!((v.focus, v.row, v.at), (tscope_service::judge::Focus::Rows, 1, 0));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Reader);
    // Back from the reader: the page as it was, on the same row.
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Judges);
    let v = vm(cx);
    assert_eq!((v.focus, v.row), (tscope_service::judge::Focus::Rows, 1));
    // Esc in the list goes back up to the columns, not away.
    cx.simulate_keystrokes("escape");
    assert_eq!(vm(cx).focus, tscope_service::judge::Focus::Judges);
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Judges);

    // 加一列: the question box takes the letters (j, h stay text), Enter goes on to the labels.
    cx.simulate_keystrokes("n");
    cx.simulate_input("hj 改过吗");
    let n = vm(cx).new.unwrap();
    assert_eq!(n.draft, "hj 改过吗");
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Judges);
    cx.simulate_keystrokes("enter");
    assert_eq!(vm(cx).new.unwrap().step, tscope_service::judge::NewStep::Yes);
    cx.simulate_keystrokes("j enter enter");
    let v = vm(cx);
    assert!(v.new.is_none(), "{:?}", v.failed);
    assert_eq!(v.name, "hj 改过吗");
    assert_eq!(v.judges.len(), 2);
    cx.simulate_keystrokes("escape");
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Home);
}
