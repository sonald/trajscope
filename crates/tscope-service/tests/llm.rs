//! 05 M5-5: a trajectory written out for the model, the settings, and asking about one
//! trajectory with a stand-in for the network. Synthetic sessions only; no real API, no real
//! keychain.

use std::sync::Mutex;

use anyhow::Result;
use fixtures_gen::{Fixture, START, Session};
use serde_json::{Value, json};
use tscope_analysis::llm::Http;
use tscope_model::EventKind;
use tscope_service::llm::{Keys, MemoryKeys, Settings, ask, pieces, plan};

fn session(dir: &std::path::Path) -> tscope_model::Trajectory {
    let mut s = Session::new("d", "/w", START);
    s.prompt("跑一下测试");
    let long: String = (1..=300).map(|i| format!("out {i}\n")).collect();
    s.bash("./run.sh", "Run it", &long, 3);
    s.text("测试失败了，看看原因。");
    s.prompt("修好它");
    s.bash("./run.sh --fix", "Run again", "ok\n", 0);
    fixtures_gen::write_all(dir, &[Fixture { path: "d.jsonl".into(), body: s.finish() }]).unwrap();
    tscope_service::open(&dir.join("d.jsonl")).unwrap()
}

#[test]
fn pieces_carry_every_event_whole() {
    let dir = tempfile::tempdir().unwrap();
    let t = session(dir.path());
    let p = pieces(&t);
    assert!(p.iter().all(|x| x.text.starts_with(&format!("[#{}] ", x.seq))));
    // The long output is all there, not its head and tail.
    let result = p.iter().find(|x| x.text.contains("的结果")).unwrap();
    assert!(result.text.contains("out 1\n") && result.text.contains("out 150\n") && result.text.contains("out 300"));
    assert!(result.text.contains("出错") && result.text.contains("退出码 3"));
    assert!(p.iter().any(|x| x.text.contains("调用 Bash") && x.text.contains("./run.sh")));
    // Two turns; each prompt opens its own.
    let turns: Vec<u32> = p.iter().filter(|x| x.text.contains("用户：")).map(|x| x.turn).collect();
    assert_eq!(turns, [1, 2]);
    // Every call and result is there.
    let calls = t.events.iter().filter(|e| matches!(e.kind, EventKind::ToolCall(_))).count();
    assert_eq!(p.iter().filter(|x| x.text.contains("调用 ")).count(), calls);
}

/// Answers every request with one claim on the first seq it was sent.
#[derive(Default)]
struct Stub {
    sent: Mutex<Vec<Value>>,
}

impl Http for Stub {
    fn post(&self, _url: &str, _h: &[(&str, String)], body: &Value) -> Result<(u16, Value)> {
        self.sent.lock().unwrap().push(body.clone());
        let text = r#"{"claims": [{"text": "run.sh 退出码 3", "seqs": [3]}]}"#;
        Ok((
            200,
            json!({"model": "claude-opus-5-5", "stop_reason": "end_turn", "content": [{"type": "text", "text": text}], "usage": {"input_tokens": 10, "output_tokens": 5}}),
        ))
    }
}

#[test]
fn settings_and_asking_one_session() {
    let dir = tempfile::tempdir().unwrap();
    let (config, data) = (dir.path().join("config"), dir.path().join("index"));
    let t = session(&dir.path().join("proj"));
    // Off until turned on: nothing shows, nothing is sent.
    assert!(!Settings::configured(&config));
    let mut s = Settings::load(&config).unwrap();
    let keys = MemoryKeys::default();
    let stub = Stub::default();
    let e = format!("{:#}", ask(&stub, &s, &keys, &data, &t, "为什么失败", 1).unwrap_err());
    assert!(e.contains("没有打开"), "{e}");
    s.enabled = true;
    s.save(&config).unwrap();
    assert_eq!(Settings::load(&config).unwrap(), s);
    // On, but no key yet: still not shown, and asking says why.
    if std::env::var_os("TSCOPE_LLM_KEY").is_none() {
        assert!(!Settings::configured(&config));
        let e = format!("{:#}", ask(&stub, &s, &keys, &data, &t, "为什么失败", 1).unwrap_err());
        assert!(e.contains("API key"), "{e}");
    }
    assert!(stub.sent.lock().unwrap().is_empty());
    keys.set(&s.key_name(), "k").unwrap();
    s.key_set = true;
    s.save(&config).unwrap();
    assert!(Settings::configured(&config));
    assert!(!std::fs::read_to_string(Settings::path(&config)).unwrap().contains("\"k\""));
    // The manifest first: one request, what goes where.
    let pl = plan(&s, &t, "为什么失败");
    assert_eq!(pl.manifest.chunks.len(), 1);
    assert!(pl.manifest.summary().contains("claude-opus-5-5"));
    let a = ask(&stub, &s, &keys, &data, &t, "为什么失败", 1).unwrap();
    assert_eq!((a.claims[0].seqs.clone(), a.cached), (vec![3], false));
    // Asked again: the cache beside the index answers.
    assert!(ask(&stub, &s, &keys, &data, &t, "为什么失败", 2).unwrap().cached);
    assert_eq!(stub.sent.lock().unwrap().len(), 1);
    // v4 6a: what it cost is written down once per send (not for the cached answer).
    let m = tscope_service::spend::month(&data, 1, 0);
    assert_eq!(m.lines.iter().map(|l| l.count).collect::<Vec<_>>(), vec![1, 0, 0, 0], "{m:?}");
    assert!(tscope_service::llm::cache_path(&data).is_file());
    // Confirming: in a project until "以后不用再问" is ticked there; never with the switch off.
    let place = tscope_service::llm::place_of(&t);
    assert_eq!(place, "/w");
    assert!(s.must_confirm(&place));
    s.confirmed.push(place.clone());
    assert!(!s.must_confirm(&place) && s.must_confirm("/elsewhere"));
    s.confirm_first = false;
    assert!(!s.must_confirm("/elsewhere"));
    let text = tscope_service::llm::dump(&a);
    assert!(text.starts_with("模型写的 · claude-opus-5-5") && text.contains("#3"));
}

/// The output as the step detail reads it: once, without the record around it.
#[test]
fn a_result_piece_is_the_output_alone() {
    let dir = tempfile::tempdir().unwrap();
    let t = session(dir.path());
    let p = pieces(&t);
    let first = p.iter().find(|x| x.text.contains("的结果，出错")).unwrap();
    assert_eq!(first.text.matches("out 150\n").count(), 1);
    assert!(p.iter().all(|x| !x.text.contains("toolu_") && !x.text.contains("2026-") && !x.text.contains("/w\n")));
    // Calls made together: each result carries its own output only.
    let mut s = Session::new("p", "/w", START);
    s.prompt("look around");
    let ids = s.calls(&[("Read", json!({"file_path": "/w/a.rs"})), ("Read", json!({"file_path": "/w/b.rs"}))]);
    s.result(&ids[0], "File does not exist.", true, Value::Null);
    s.result(&ids[1], "fn b() {}", false, Value::Null);
    fixtures_gen::write_all(dir.path(), &[Fixture { path: "p.jsonl".into(), body: s.finish() }]).unwrap();
    let t = tscope_service::open(&dir.path().join("p.jsonl")).unwrap();
    let results: Vec<String> = pieces(&t).into_iter().filter(|x| x.text.contains("的结果")).map(|x| x.text).collect();
    assert_eq!(results.len(), 2);
    assert!(results[0].ends_with("出错：File does not exist.") && !results[0].contains("fn b()"), "{results:?}");
    assert!(results[1].ends_with("：fn b() {}"), "{results:?}");
}

/// 05 M5-6: the ask panel through the shell, as the terminal app drives it. A stand-in
/// answers; the key is in memory.
#[test]
fn asking_in_the_reader() {
    use std::sync::Arc;
    use tscope_service::shell::{LlmEnv, Shell};
    let dir = tempfile::tempdir().unwrap();
    let (config, data) = (dir.path().join("config"), dir.path().join("index"));
    let t = session(&dir.path().join("proj"));
    let keys = Arc::new(MemoryKeys::default());
    let stub = Arc::new(Stub::default());
    let mut sh = Shell::new(&data, 0);
    sh.llm = Some(LlmEnv { config: config.clone(), keys: keys.clone(), http: stub.clone() });
    // Not set up: nothing shows and `a` is not the reader's.
    sh.open(std::path::Path::new(&t.path));
    assert_eq!(sh.vm()["page"]["llm"], false);
    assert!(!sh.key("a"));
    // Set up.
    let s = Settings { enabled: true, key_set: true, ..Settings::default() };
    s.save(&config).unwrap();
    keys.set(&s.key_name(), "k").unwrap();
    sh.open(std::path::Path::new(&t.path));
    sh.settle();
    assert_eq!(sh.vm()["page"]["llm"], true);
    assert!(sh.vm()["page"]["summaries"].is_null(), "nothing asked before");
    assert!(stub.sent.lock().unwrap().is_empty(), "opening sends nothing");
    // Typing goes to the box: "bug" labels nothing.
    assert!(sh.key("a"));
    sh.type_text("bug");
    assert!(!tscope_store::labels::Labels::exists(&data));
    sh.key("backspace");
    sh.type_text("g 在哪");
    assert_eq!(sh.vm()["page"]["ask"]["draft"], "bug 在哪");
    // Enter: first time in this project, the manifest first.
    sh.key("enter");
    let ask = sh.vm()["page"]["ask"].clone();
    assert_eq!(ask["stage"], "confirm");
    assert!(ask["send"]["summary"].as_str().unwrap().contains("claude-opus-5-5"));
    assert!(stub.sent.lock().unwrap().is_empty());
    // Tick "以后不用再问", send.
    sh.key("x");
    sh.key("enter");
    assert_eq!(sh.vm()["page"]["ask"]["stage"], "waiting");
    sh.settle();
    let ask = sh.vm()["page"]["ask"].clone();
    assert_eq!(ask["stage"], "answer");
    assert_eq!(ask["asked"], "bug 在哪");
    assert_eq!(ask["by"], "模型写的 · claude-opus-5-5");
    // Seq 3 is the agent's text in turn 1; seq 2 would be a result: shown as its call's step.
    assert_eq!(ask["claims"][0]["cites"][0]["seq"], 3);
    assert!(Settings::load(&config).unwrap().confirmed.contains(&"/w".to_string()));
    // 1: go to the first claim's grounds, in the conversation.
    sh.key("1");
    assert_eq!(sh.vm()["page"]["page"], "convo");
    // Esc closes; 回合摘要 now goes without asking (this project was ticked), and is kept.
    sh.key("escape");
    assert!(sh.vm()["page"]["ask"].is_null());
    sh.key("s");
    sh.settle();
    assert_eq!(sh.vm()["page"]["ask"]["stage"], "answer");
    assert_eq!(stub.sent.lock().unwrap().len(), 2);
    // Opened again: the summaries come from the cache, nothing is sent.
    sh.key("escape");
    sh.open(std::path::Path::new(&t.path));
    sh.settle();
    assert!(sh.vm()["page"]["summaries"]["claims"].is_array());
    assert_eq!(stub.sent.lock().unwrap().len(), 2);
    // No key anywhere in what the front end sees.
    assert!(!sh.vm().to_string().contains("\"k\""));
}

/// Holds each request until let go, in the order they came; the answer says which session
/// it was about.
#[derive(Default)]
struct Gate {
    open: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    /// Requests that reached the gate (holding it, so they go through in this order).
    arrived: std::sync::atomic::AtomicUsize,
    sent: Mutex<Vec<Value>>,
}

impl Http for Gate {
    fn post(&self, _url: &str, _h: &[(&str, String)], body: &Value) -> Result<(u16, Value)> {
        let gate = self.open.lock().unwrap();
        self.arrived.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        gate.as_ref().unwrap().recv().ok();
        drop(gate);
        self.sent.lock().unwrap().push(body.clone());
        let which = if body.to_string().contains("别的事") { "关于 B" } else { "关于 A" };
        let text = json!({"claims": [{"text": which, "seqs": []}]}).to_string();
        Ok((
            200,
            json!({"model": "claude-opus-5-5", "stop_reason": "end_turn", "content": [{"type": "text", "text": text}], "usage": {"input_tokens": 10, "output_tokens": 5}}),
        ))
    }
}

#[test]
fn an_answer_for_a_session_left_is_dropped() {
    use std::sync::Arc;
    use tscope_service::shell::{LlmEnv, Shell};
    let dir = tempfile::tempdir().unwrap();
    let (config, data) = (dir.path().join("config"), dir.path().join("index"));
    let a = session(&dir.path().join("a"));
    let b = {
        let mut s = Session::new("e", "/w", START);
        s.prompt("别的事");
        s.bash("ls", "List", "x\n", 0);
        fixtures_gen::write_all(&dir.path().join("b"), &[Fixture { path: "e.jsonl".into(), body: s.finish() }])
            .unwrap();
        dir.path().join("b").join("e.jsonl")
    };
    let s = Settings { enabled: true, key_set: true, confirmed: vec!["/w".into()], ..Settings::default() };
    s.save(&config).unwrap();
    let keys = Arc::new(MemoryKeys::default());
    keys.set(&s.key_name(), "k").unwrap();
    let (go, gate) = std::sync::mpsc::channel();
    let http = Arc::new(Gate::default());
    *http.open.lock().unwrap() = Some(gate);
    let mut sh = Shell::new(&data, 0);
    sh.llm = Some(LlmEnv { config, keys, http: http.clone() });
    // Summaries asked for in A (no box: this project was ticked), still on their way…
    sh.open(std::path::Path::new(&a.path));
    sh.settle();
    sh.key("s");
    assert_eq!(sh.vm()["page"]["ask"]["stage"], "waiting");
    while http.arrived.load(std::sync::atomic::Ordering::SeqCst) == 0 {
        std::thread::yield_now();
    }
    // …when B is opened and asked the same. A's answer comes back first: B shows none of it.
    sh.open(&b);
    sh.key("s");
    go.send(()).unwrap();
    while http.sent.lock().unwrap().is_empty() {
        std::thread::yield_now();
    }
    std::thread::sleep(std::time::Duration::from_millis(50));
    sh.poll();
    let page = &sh.vm()["page"];
    assert_eq!(page["ask"]["stage"], "waiting", "{page}");
    assert!(page["summaries"].is_null(), "{page}");
    // Then B's own.
    go.send(()).unwrap();
    sh.settle();
    let page = &sh.vm()["page"];
    assert_eq!(page["ask"]["stage"], "answer");
    assert_eq!(page["ask"]["claims"][0]["text"], "关于 B");
    assert_eq!(page["summaries"]["claims"][0]["text"], "关于 B");
}

/// 设置: what a keyboard changes, saved at once; another address needs the key again and
/// shows the send box again everywhere.
#[test]
fn settings_screen_and_changing_where_it_sends() {
    use std::sync::Arc;
    use tscope_analysis::llm::Kind;
    use tscope_service::shell::{LlmEnv, Screen, Shell};
    let dir = tempfile::tempdir().unwrap();
    let (config, data) = (dir.path().join("config"), dir.path().join("index"));
    let keys = Arc::new(MemoryKeys::default());
    let mut sh = Shell::new(&data, 0);
    sh.llm = Some(LlmEnv { config: config.clone(), keys: keys.clone(), http: Arc::new(Stub::default()) });
    assert!(sh.key(","));
    assert_eq!(sh.screen, Screen::Settings);
    let vm = sh.vm();
    assert_eq!(vm["page"]["rows"][0]["id"], "on");
    assert_eq!(vm["page"]["model"]["enabled"], false);
    assert_eq!(vm["page"]["model"]["key"], "还没有");
    // On; still not ready without a key.
    sh.key("enter");
    let m = sh.vm()["page"]["model"].clone();
    assert_eq!((m["enabled"].clone(), m["ready"].clone()), (json!(true), json!(false)));
    // A key given (the desktop app's field, or tscope llm key), a project ticked.
    let mut s = Settings::load(&config).unwrap();
    s.set_key(keys.as_ref(), "sk-test-1").unwrap();
    s.confirmed.push("/w".into());
    s.save(&config).unwrap();
    assert_eq!(sh.vm()["page"]["model"]["key"], "存在系统钥匙串里");
    assert_eq!(sh.vm()["page"]["model"]["ready"], true);
    // 测试连接: one short fixed request with the key.
    let stub = Stub::default();
    assert_eq!(tscope_service::llm::test_connection(&s, keys.as_ref(), &stub).unwrap(), "连接正常 · claude-opus-5-5");
    let sent = stub.sent.lock().unwrap()[0].to_string();
    assert!(sent.contains("只回答 ok") && !sent.contains("sk-test"));
    // The next model (on, 服务, 地址, API key, 默认模型): same address, the key and the ticks stay.
    for _ in 0..4 {
        sh.key("j");
    }
    sh.key("enter");
    let s = Settings::load(&config).unwrap();
    assert_eq!(s.provider.model, "claude-sonnet-5-5");
    assert_eq!(s.provider.price_in, Some(2.0));
    assert!(s.key_set && s.confirmed.len() == 1);
    // The other service: the key was for Anthropic, the ticks for sending there.
    for _ in 0..3 {
        sh.key("k");
    }
    sh.key("enter");
    let s = Settings::load(&config).unwrap();
    assert_eq!(s.provider.kind, Kind::OpenAi);
    assert!(!s.key_set && s.confirmed.is_empty());
    assert_eq!(sh.vm()["page"]["model"]["models"], json!([]));
    // And back: the model chosen and the key are found again (the ticks are not).
    sh.key("enter");
    let s = Settings::load(&config).unwrap();
    assert_eq!((s.provider.kind, s.provider.model.as_str()), (Kind::Anthropic, "claude-sonnet-5-5"));
    assert!(s.key_set && s.confirmed.is_empty());
    // An Anthropic proxy is another address too, with a key of its own, and no fallbacks.
    let mut s = Settings { key_set: true, confirmed: vec!["/w".into()], ..Settings::default() };
    assert_eq!(s.key_name(), "anthropic");
    s.use_url("https://proxy.example/");
    assert_eq!(s.key_name(), "anthropic:https://proxy.example");
    assert!(!s.key_set && s.confirmed.is_empty() && !s.provider.fallbacks);
    s.use_url("https://api.anthropic.com");
    assert!(s.provider.fallbacks);
    // 发送前先给我看 (3 jumps to 发送): off.
    sh.key("3");
    assert_eq!(sh.settings_page().row(sh.cursor), "confirm");
    sh.key("enter");
    assert!(!Settings::load(&config).unwrap().confirm_first);
    assert!(!sh.vm().to_string().contains("sk-test"));
    sh.key("escape");
    assert_eq!(sh.screen, Screen::Home);
}

/// v4 6a: the rest of 设置 on the keyboard: 1–5 jump to a section, a place said "不用再问"
/// shows its date and is asked again after 恢复, 字号 typed in, a folder added by its path
/// and removed with Delete pressed twice (its files stay), 快捷键 only says where.
#[test]
fn settings_page_sections_places_font_and_folders() {
    use std::sync::Arc;
    use tscope_service::shell::{LlmEnv, Screen, Shell};
    let dir = tempfile::tempdir().unwrap();
    let (config, data, home) = (dir.path().join("config"), dir.path().join("index"), dir.path().join("home"));
    std::fs::create_dir_all(&home).unwrap();
    let mut s = Settings { enabled: true, key_set: true, ..Default::default() };
    s.confirm("/work/shop-api");
    s.save(&config).unwrap();
    let mut sh = Shell::new(&data, 0);
    sh.home_dir = Some(home.clone());
    sh.llm =
        Some(LlmEnv { config: config.clone(), keys: Arc::new(MemoryKeys::default()), http: Arc::new(Stub::default()) });
    sh.key(",");
    assert_eq!(sh.screen, Screen::Settings);
    let row = |sh: &Shell| sh.settings_page().row(sh.cursor).to_string();
    // The three folders looked in by default come first; the cursor starts on 模型功能.
    let page = sh.settings_page();
    assert_eq!(page.sources.len(), 3);
    assert_eq!(page.sources[0].path, "~/.claude/projects");
    assert_eq!(row(&sh), "on");
    for (k, want) in [("1", "source:0"), ("3", "confirm"), ("4", "colors"), ("5", "keys"), ("2", "on")] {
        sh.key(k);
        assert_eq!(row(&sh), want, "{k}");
    }
    // 快捷键: Enter opens the whole table (v4 6b), Esc comes back to this row.
    sh.key("5");
    assert!(sh.vm()["page"]["keys_line"].as_str().unwrap().contains("个动作"));
    sh.key("enter");
    assert_eq!(sh.vm()["page"]["center"]["stage"], "browse");
    sh.key("escape");
    assert!(sh.key_center.is_none());
    assert_eq!(row(&sh), "keys");
    // The place, with when it was said; 恢复 asks there again.
    let vm = sh.vm();
    assert_eq!(vm["page"]["places"][0]["name"], "shop-api");
    assert!(vm["page"]["places"][0]["when"].as_str().unwrap().ends_with("说了不用再问"));
    sh.key("3");
    sh.key("j");
    assert_eq!(row(&sh), "place:0");
    sh.key("enter");
    let saved = Settings::load(&config).unwrap();
    assert!(saved.confirmed.is_empty() && saved.confirmed_at.is_empty());
    // 字号: typed, kept beside the theme; letters a page key would take stay typed.
    sh.key("4");
    sh.key("j");
    assert_eq!(row(&sh), "font");
    sh.key("enter");
    assert_eq!(sh.vm()["page"]["edit"]["field"], "font");
    sh.key("backspace");
    sh.key("backspace");
    sh.type_text("17");
    sh.key("enter");
    assert_eq!(tscope_service::theme::font_size(Some(&config)), Some(17));
    assert_eq!(sh.vm()["page"]["look"]["font_size"], 17);
    // A folder of sessions added by its path, then removed: Delete twice, the files stay.
    let runs = dir.path().join("runs");
    session(&runs);
    sh.key("a");
    sh.type_text(runs.to_str().unwrap());
    sh.key("enter");
    let page = sh.settings_page();
    assert_eq!(page.sources.len(), 4, "{:?}", sh.vm()["notice"]);
    assert!(page.sources[3].added && page.sources[3].name == "我加的目录");
    // 重建索引: every folder read again; 来源 keeps all four when it is done.
    sh.key("ctrl+r");
    let start = std::time::Instant::now();
    while sh.busy() {
        assert!(start.elapsed() < std::time::Duration::from_secs(20), "the index was not rebuilt");
        sh.poll();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    sh.poll();
    let page = sh.settings_page();
    assert_eq!(page.sources.len(), 4);
    assert_eq!(page.sources[3].count, "1 个会话");
    sh.key("1");
    sh.key("delete");
    assert!(
        sh.vm()["notice"].as_str().unwrap().contains("默认"),
        "a default folder is not removed: {}",
        sh.vm()["notice"]
    );
    for _ in 0..3 {
        sh.key("j");
    }
    assert_eq!(row(&sh), "source:3");
    sh.key("delete");
    assert!(sh.vm()["notice"].as_str().unwrap().starts_with("再按一次"));
    assert_eq!(sh.settings_page().sources.len(), 4);
    sh.key("delete");
    assert_eq!(sh.settings_page().sources.len(), 3);
    assert!(runs.join("d.jsonl").is_file());
    assert!(!std::fs::read_to_string(config.join("sources.toml")).unwrap_or_default().contains("runs"));
    sh.key("escape");
    assert_eq!(sh.screen, Screen::Home);
}
