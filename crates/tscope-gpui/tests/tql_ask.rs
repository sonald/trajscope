//! 06 M6-6 in the window: 用一句话问 on 统计 and 审查, with a made-up model service (no
//! network), a key held in memory (no keychain), settings and index in a throwaway folder.
//! The query comes back into the page's box, focused and not run. Synthetic sessions only.

use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use fixtures_gen::{Fixture, Session};
use gpui::{Focusable, TestAppContext, VisualTestContext};
use serde_json::{Value, json};
use tscope_analysis::llm::Http;
use tscope_gpui::AppView;
use tscope_gpui::app::{AppOpts, Screen};
use tscope_gpui::theme::Theme;
use tscope_service::llm::{Keys, MemoryKeys, Settings};
use tscope_service::shell::LlmEnv;
use tscope_service::tql_ask::Stage;

/// Answers with `reply`; a reply of "500" is a failed request.
struct Stub {
    reply: Mutex<String>,
    sent: Mutex<Vec<String>>,
}

impl Http for Stub {
    fn post(&self, _url: &str, _h: &[(&str, String)], body: &Value) -> Result<(u16, Value)> {
        self.sent.lock().unwrap().push(body.to_string());
        let reply = self.reply.lock().unwrap().clone();
        if reply == "500" {
            return Ok((500, json!({"type": "error", "error": {"type": "api_error", "message": "boom"}})));
        }
        Ok((
            200,
            json!({"model": "claude-opus-5-5", "stop_reason": "end_turn", "content": [{"type": "text", "text": reply}], "usage": {"input_tokens": 800, "output_tokens": 20}}),
        ))
    }
}

fn wait(app: &gpui::Entity<AppView>, cx: &mut VisualTestContext) {
    let start = Instant::now();
    loop {
        cx.run_until_parked();
        if !app.read_with(cx, |v, _| v.is_asking_tql() || v.is_loading_stats()) {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "still working");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn open(
    cx: &mut TestAppContext,
    ready: bool,
) -> (tempfile::TempDir, Arc<Stub>, gpui::Entity<AppView>, &mut VisualTestContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let projects = home.join(".claude/projects/-work-demo");
    let files: Vec<_> = (0..3)
        .map(|i| {
            // Within the stats page's 7 days whatever the date the test runs on.
            let start = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
                - 3_600_000;
            let mut s = Session::new(&format!("s{i:02}"), "/w", start + i * 60_000);
            s.prompt(&format!("SECRET_PROMPT {i}"));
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
    let config = dir.path().join("config");
    let s = Settings { enabled: ready, key_set: ready, ..Default::default() };
    s.save(&config).unwrap();
    let keys = Arc::new(MemoryKeys::default());
    if ready {
        keys.set(&s.key_name(), "test-key-9").unwrap();
    }
    let stub = Arc::new(Stub { reply: Mutex::new(String::new()), sent: Mutex::new(Vec::new()) });
    let o = AppOpts {
        theme: Rc::new(Theme::load(&[])),
        forced_dark: Some(false),
        home: Some(home),
        config: Some(config.clone()),
        data,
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
    let (app, vcx) = cx.add_window_view(|window, cx| AppView::new(o, window, cx));
    (dir, stub, app, vcx)
}

fn stage(app: &gpui::Entity<AppView>, cx: &mut VisualTestContext) -> Option<Stage> {
    app.read_with(cx, |v, _| v.tql_ask.as_ref().map(|a| a.vm().stage))
}

#[gpui::test]
fn nothing_shows_without_a_key(cx: &mut TestAppContext) {
    let (_dir, stub, app, cx) = open(cx, false);
    app.update_in(cx, |v, window, cx| v.enter_stats(window, cx));
    wait(&app, cx);
    assert!(!app.read_with(cx, |v, _| v.tql_ask_offered()));
    cx.simulate_keystrokes("a");
    assert_eq!(stage(&app, cx), None);
    assert!(stub.sent.lock().unwrap().is_empty());
}

#[gpui::test]
fn a_sentence_becomes_a_query_in_the_stats_box(cx: &mut TestAppContext) {
    let (_dir, stub, app, cx) = open(cx, true);
    *stub.reply.lock().unwrap() = "```\n| where cost > 1\n```".into();
    app.update_in(cx, |v, window, cx| v.enter_stats(window, cx));
    wait(&app, cx);
    assert!(app.read_with(cx, |v, _| v.tql_ask_offered()));

    // a: the box, its sentence box focused; letters go there, not to the page.
    cx.simulate_keystrokes("a");
    assert_eq!(stage(&app, cx), Some(Stage::Typing));
    assert!(app.update_in(cx, |v, window, cx| v.tql_typing(window, cx)));
    cx.simulate_input("花费超过一美元的会话 h");
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Stats);
    // Focus moved off the box (a click elsewhere) and a key: the sentence is still there.
    app.update_in(cx, |v, window, cx| window.focus(&v.focus_handle(cx), cx));
    cx.simulate_keystrokes("j");
    let kept =
        app.update_in(cx, |v, window, cx| (v.tql_input().read(cx).value().to_string(), v.tql_typing(window, cx)));
    assert_eq!(kept, ("花费超过一美元的会话 h".to_string(), true));

    // Enter: what goes out, nothing sent yet; the box is modal.
    cx.simulate_keystrokes("enter");
    assert_eq!(stage(&app, cx), Some(Stage::Confirm));
    let send = app.read_with(cx, |v, _| v.tql_ask.as_ref().unwrap().vm().send.unwrap());
    assert!(send.parts.iter().any(|p| p.contains("花费超过一美元的会话 h")), "{:?}", send.parts);
    cx.simulate_keystrokes("h");
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Stats);
    assert!(stub.sent.lock().unwrap().is_empty());

    // Esc goes back to the sentence; Enter, Enter sends.
    cx.simulate_keystrokes("escape");
    assert_eq!(stage(&app, cx), Some(Stage::Typing));
    cx.simulate_keystrokes("enter enter");
    wait(&app, cx);
    // The answer shows first; Tab asks again from the same sentence.
    assert_eq!(stage(&app, cx), Some(Stage::Answered));
    let vm = app.read_with(cx, |v, _| v.tql_ask.as_ref().unwrap().vm());
    assert_eq!(vm.tql, "| where cost > 1");
    assert!(vm.answer_note.contains("放进统计页的查询框"), "{}", vm.answer_note);
    cx.simulate_keystrokes("tab");
    assert_eq!(stage(&app, cx), Some(Stage::Typing));
    let draft = app.update_in(cx, |v, _, cx| v.tql_input().read(cx).value().to_string());
    assert_eq!(draft, "花费超过一美元的会话 h");
    cx.simulate_keystrokes("enter enter");
    wait(&app, cx);
    assert_eq!(stage(&app, cx), Some(Stage::Answered));
    // Enter puts it in the page's box.
    cx.simulate_keystrokes("enter");
    assert_eq!(stage(&app, cx), None);
    let sent = stub.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 2);
    assert!(sent[0].contains("花费超过一美元的会话 h"));
    assert!(!sent[0].contains("SECRET_PROMPT"), "no session content goes out");

    // In the box, focused, not run; the notice says so.
    let (q, focused, notice) = app.update_in(cx, |v, window, cx| {
        let i = v.stats_query_input().read(cx);
        (i.value().to_string(), i.focus_handle(cx).is_focused(window), v.notice.clone())
    });
    assert_eq!(q, "| where cost > 1");
    assert!(focused);
    assert!(notice.unwrap().contains("按 Enter 运行"));
    let before = app.read_with(cx, |v, _| v.stats.as_ref().map(|s| s.sessions));
    assert_eq!(before, Some(3), "the page was not re-run with the new query");

    // Enter in the box runs it: no session cost more than $1.
    cx.simulate_keystrokes("enter");
    wait(&app, cx);
    assert_eq!(app.read_with(cx, |v, _| v.stats.as_ref().map(|s| s.sessions)), Some(0));
}

#[gpui::test]
fn the_review_queue_and_what_goes_wrong(cx: &mut TestAppContext) {
    let (_dir, stub, app, cx) = open(cx, true);
    app.update_in(cx, |v, window, cx| v.enter_review(window, cx));
    cx.run_until_parked();

    // Esc in the sentence box closes it.
    cx.simulate_keystrokes("a");
    assert_eq!(stage(&app, cx), Some(Stage::Typing));
    cx.simulate_keystrokes("escape");
    assert_eq!(stage(&app, cx), None);

    // A failed request: the reason, then Enter gives the sentence back.
    *stub.reply.lock().unwrap() = "500".into();
    cx.simulate_keystrokes("a");
    cx.simulate_input("工具报错的轨迹");
    cx.simulate_keystrokes("enter enter");
    wait(&app, cx);
    assert_eq!(stage(&app, cx), Some(Stage::Failed));
    cx.simulate_keystrokes("enter");
    assert_eq!(stage(&app, cx), Some(Stage::Typing));
    let draft = app.update_in(cx, |v, _, cx| v.tql_input().read(cx).value().to_string());
    assert_eq!(draft, "工具报错的轨迹");

    // A query that cannot run here is still filled in, with why.
    *stub.reply.lock().unwrap() = "| where n_tool_errors > 0 | select path, title".into();
    cx.simulate_keystrokes("enter enter");
    wait(&app, cx);
    assert_eq!(stage(&app, cx), Some(Stage::Answered));
    cx.simulate_keystrokes("enter");
    assert_eq!(stage(&app, cx), None);
    let (q, notice) =
        app.update_in(cx, |v, _, cx| (v.review_query_input().read(cx).value().to_string(), v.notice.clone()));
    assert_eq!(q, "| where n_tool_errors > 0 | select path, title");
    assert!(notice.unwrap().contains("结果里要有 traj_id"));
    assert_eq!(stub.sent.lock().unwrap().len(), 2);
}
