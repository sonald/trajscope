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
    assert!(Settings::configured(&config));
    assert_eq!(Settings::load(&config).unwrap(), s);
    // On, but no key yet.
    if std::env::var_os("TSCOPE_LLM_KEY").is_none() {
        let e = format!("{:#}", ask(&stub, &s, &keys, &data, &t, "为什么失败", 1).unwrap_err());
        assert!(e.contains("API key"), "{e}");
    }
    assert!(stub.sent.lock().unwrap().is_empty());
    keys.set(&s.key_name(), "k").unwrap();
    // The manifest first: one request, what goes where.
    let pl = plan(&s, &t, "为什么失败");
    assert_eq!(pl.manifest.chunks.len(), 1);
    assert!(pl.manifest.summary().contains("claude-opus-5-5"));
    let a = ask(&stub, &s, &keys, &data, &t, "为什么失败", 1).unwrap();
    assert_eq!((a.claims[0].seqs.clone(), a.cached), (vec![3], false));
    // Asked again: the cache beside the index answers.
    assert!(ask(&stub, &s, &keys, &data, &t, "为什么失败", 2).unwrap().cached);
    assert_eq!(stub.sent.lock().unwrap().len(), 1);
    assert!(tscope_service::llm::cache_path(&data).is_file());
    // Confirming: every time by default; once per place when asked not to.
    assert!(s.must_confirm("/w"));
    s.ask_every_time = false;
    s.confirmed.push("/w".into());
    assert!(!s.must_confirm("/w") && s.must_confirm("/elsewhere"));
    let text = tscope_service::llm::dump(&a);
    assert!(text.starts_with("模型写的 · claude-opus-5-5") && text.contains("#3"));
}
