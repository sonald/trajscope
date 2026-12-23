//! 05 M5-6 in the window: 问这条会话 with a made-up model service (no network), a key held
//! in memory (no keychain) and settings in a throwaway folder. Synthetic sessions only.

use std::rc::Rc;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use gpui::TestAppContext;
use serde_json::{Value, json};
use tscope_analysis::llm::Http;
use tscope_gpui::ReaderView;
use tscope_gpui::theme::Theme;
use tscope_model::EventKind;
use tscope_service::ask::Stage;
use tscope_service::llm::{Keys, MemoryKeys, Settings};
use tscope_service::nav::{Page, ReaderNav};
use tscope_service::open;
use tscope_service::shell::LlmEnv;

/// Answers every request with two claims: one on `seq`, one with no grounds.
struct Stub {
    seq: u32,
    sent: Mutex<Vec<Value>>,
}

impl Http for Stub {
    fn post(&self, _url: &str, _h: &[(&str, String)], body: &Value) -> Result<(u16, Value)> {
        self.sent.lock().unwrap().push(body.clone());
        let text =
            json!({"claims": [{"text": "测试在这一步挂了", "seqs": [self.seq]}, {"text": "没说为什么", "seqs": []}]});
        Ok((
            200,
            json!({"model": "claude-opus-5-5", "stop_reason": "end_turn", "content": [{"type": "text", "text": text.to_string()}], "usage": {"input_tokens": 10, "output_tokens": 5}}),
        ))
    }
}

#[gpui::test]
fn asking_in_the_window(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures_gen::basic()).unwrap();
    let (config, data) = (dir.path().join("config"), dir.path().join("index"));
    std::fs::create_dir_all(&data).unwrap();
    let t = open(&dir.path().join("basic.jsonl")).unwrap();
    let seq = t.events.iter().find(|e| matches!(e.kind, EventKind::ToolCall(_))).unwrap().seq;
    let s = Settings { enabled: true, key_set: true, ..Default::default() };
    s.save(&config).unwrap();
    let keys = MemoryKeys::default();
    keys.set(&s.key_name(), "test-key-123").unwrap();
    let stub = Arc::new(Stub { seq, sent: Mutex::new(Vec::new()) });
    let env = LlmEnv { config: config.clone(), keys: Arc::new(keys), http: stub.clone() };
    let sent = || stub.sent.lock().unwrap().len();

    let nav = ReaderNav::new(t, false, 0);
    let theme = Rc::new(Theme::load(&[]));
    cx.update(gpui_kit::init);
    let (view, cx) = cx.add_window_view(|window, cx| ReaderView::new(nav, theme, Some(false), window, cx));
    view.update(cx, |v, cx| v.set_llm(env, data.clone(), cx));
    cx.run_until_parked();
    let stage = |cx: &mut gpui::VisualTestContext| view.read_with(cx, |v, _| v.nav.ask.as_ref().map(|a| a.stage));
    assert_eq!(stage(cx), None);
    assert_eq!(sent(), 0, "opening sends nothing");

    // a: the panel's box takes the keys, so j and 2 are typed.
    cx.simulate_keystrokes("a");
    assert_eq!(stage(cx), Some(Stage::Typing));
    cx.simulate_input("哪一步 j2");
    view.read_with(cx, |v, _| {
        assert_eq!(v.nav.ask.as_ref().unwrap().draft, "哪一步 j2");
        assert_eq!(v.nav.page, Page::Convo);
    });
    // Enter: the send box, and nothing sent.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(stage(cx), Some(Stage::Confirm));
    assert_eq!(sent(), 0);
    view.read_with(cx, |v, _| {
        let a = v.nav.ask_vm().unwrap();
        assert_eq!(a.asked, "哪一步 j2");
        assert!(a.send.as_ref().unwrap().to.contains("claude-opus-5-5"));
    });
    // Space ticks 这个项目以后不用再问; Enter sends.
    cx.simulate_keystrokes("space enter");
    cx.run_until_parked();
    assert_eq!(stage(cx), Some(Stage::Answer));
    assert_eq!(sent(), 1);
    view.read_with(cx, |v, _| {
        let a = v.nav.ask_vm().unwrap();
        assert_eq!(a.by.as_deref(), Some("模型写的 · claude-opus-5-5"));
        assert_eq!(a.claims[0].cites[0].seq, seq);
        assert!(a.claims[1].cites.is_empty());
        assert!(!serde_json::to_string(&a).unwrap().contains("test-key"));
    });
    assert!(std::fs::read_to_string(config.join("llm.toml")).unwrap().contains("confirmed"));
    // 1: to the first claim's grounds.
    cx.simulate_keystrokes("1");
    view.read_with(cx, |v, _| {
        assert_eq!(v.nav.page, Page::Convo);
        assert!(v.rows().iter().any(|r| r.focused && r.seq == Some(seq)), "the cited step is focused");
    });
    // Esc closes the panel; s asks for the turn summaries, with no box this time.
    cx.simulate_keystrokes("escape");
    assert_eq!(stage(cx), None);
    cx.simulate_keystrokes("s");
    cx.run_until_parked();
    assert_eq!(stage(cx), Some(Stage::Answer));
    assert_eq!(sent(), 2);
    cx.simulate_keystrokes("escape 1");
    view.read_with(cx, |v, _| {
        assert_eq!(v.nav.page, Page::Overview);
        assert_eq!(v.nav.summaries_vm().unwrap().0, "claude-opus-5-5");
    });
    // The key is in nothing kept on disk.
    let cache = std::fs::read_to_string(data.join("llm-cache.ndjson")).unwrap();
    assert!(!cache.contains("test-key"));
    // v4 6a: each send written down for 设置's month (问这条会话, 回合摘要), and when the
    // project was said not to be asked again.
    let spent = std::fs::read_to_string(tscope_service::spend::path(&data)).unwrap();
    assert_eq!(spent.lines().count(), 2, "{spent}");
    assert!(!spent.contains("test-key"));
    assert_eq!(Settings::load(&config).unwrap().confirmed_at.len(), 1);
}

/// Settings there but turned off: no model features in the window, and a and s are not the
/// reader's.
#[gpui::test]
fn nothing_without_settings(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures_gen::basic()).unwrap();
    let (config, data) = (dir.path().join("config"), dir.path().join("index"));
    Settings { enabled: false, key_set: true, ..Default::default() }.save(&config).unwrap();
    let stub = Arc::new(Stub { seq: 1, sent: Mutex::new(Vec::new()) });
    let env = LlmEnv { config, keys: Arc::new(MemoryKeys::default()), http: stub.clone() };
    let nav = ReaderNav::new(open(&dir.path().join("basic.jsonl")).unwrap(), false, 0);
    let theme = Rc::new(Theme::load(&[]));
    cx.update(gpui_kit::init);
    let (view, cx) = cx.add_window_view(|window, cx| ReaderView::new(nav, theme, Some(false), window, cx));
    view.update(cx, |v, cx| v.set_llm(env, data, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("a s 1");
    view.read_with(cx, |v, _| {
        assert!(!v.nav.llm_ready());
        assert!(v.nav.ask.is_none() && v.nav.summaries_vm().is_none());
        assert_eq!(v.nav.page, Page::Overview, "1 is the 概览 as usual");
    });
    assert!(stub.sent.lock().unwrap().is_empty());
}

/// 设置 › 模型 in the window: on, a key typed and kept (in memory here), 测试连接, another
/// address (the key is needed again). Nothing typed in a box is taken as a page key.
#[gpui::test]
fn the_settings_page(cx: &mut TestAppContext) {
    use tscope_gpui::AppView;
    use tscope_gpui::app::{AppOpts, Screen};
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    let keys = Arc::new(MemoryKeys::default());
    let stub = Arc::new(Stub { seq: 1, sent: Mutex::new(Vec::new()) });
    let o = AppOpts {
        theme: Rc::new(Theme::load(&[])),
        forced_dark: Some(false),
        home: Some(dir.path().join("home")),
        config: Some(config.clone()),
        data: dir.path().join("index"),
        hold_at: None,
        tz_offset_min: 0,
        start_search: None,
        start_dataset: None,
        start_open: None,
        start_drop: None,
        start_task: None,
        report: None,
        llm: Some(LlmEnv { config: config.clone(), keys: keys.clone(), http: stub.clone() }),
    };
    cx.update(gpui_kit::init);
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(o, window, cx));
    app.update_in(cx, |v, window, cx| v.enter_settings(window, cx));
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Settings);
    // Enter on the first row: on.
    cx.simulate_keystrokes("enter");
    assert!(Settings::load(&config).unwrap().enabled);
    // The key, typed into its box: "s" and "h" stay in the box, Enter keeps it.
    app.update_in(cx, |v, window, cx| v.settings.as_ref().unwrap().key_box().update(cx, |b, cx| b.focus(window, cx)));
    cx.simulate_input("sk-hidden-42");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Settings);
    app.read_with(cx, |v, cx| {
        let ui = v.settings.as_ref().unwrap();
        assert_eq!(ui.key_box().read(cx).value().as_ref(), "", "the box is emptied");
        assert_eq!(ui.key_note.as_ref().unwrap().1, "存好了");
    });
    let s = Settings::load(&config).unwrap();
    assert!(s.key_set && s.ready());
    assert_eq!(keys.get("anthropic").unwrap().as_deref(), Some("sk-hidden-42"));
    assert!(!std::fs::read_to_string(config.join("llm.toml")).unwrap().contains("sk-hidden"));
    // 测试连接: one short request.
    app.update(cx, |v, cx| v.test_connection(cx));
    cx.run_until_parked();
    let note = app.read_with(cx, |v, _| v.settings.as_ref().unwrap().test_note.clone());
    assert_eq!(note, Some((false, "连接正常 · claude-opus-5-5".to_string())));
    assert_eq!(stub.sent.lock().unwrap().len(), 1);
    // Another address: the key was for the old one.
    app.update_in(cx, |v, window, cx| {
        v.settings.as_ref().unwrap().url_box().update(cx, |b, cx| {
            b.set_value("https://proxy.example", window, cx);
            b.focus(window, cx);
        })
    });
    cx.simulate_keystrokes("enter");
    let s = Settings::load(&config).unwrap();
    assert_eq!(s.provider.base_url, "https://proxy.example");
    assert!(!s.key_set && !s.ready());
}
