//! 05 M5-7: a judge column end to end with a stand-in for the network: no trial without enough
//! labels, no full run before the trial passed (and nothing sent either time), a trial that
//! passes, answers kept and served again without sending, a run stopped by a failure that goes
//! on where it stopped. Synthetic sessions only; no real API, no real keychain.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use anyhow::Result;
use fixtures_gen::{Fixture, START, Session};
use serde_json::{Value, json};
use tscope_analysis::llm::Http;
use tscope_service::judge::{self, Purpose, Target};
use tscope_service::llm::{Keys, MemoryKeys, Settings};
use tscope_store::labels::{Code, Label, Labels};

/// Answers from what it was sent: "是" when the trajectory touched a test file
/// (`EDIT_TESTS`), else "否"; for the other judge's question always "是". `FALLBACK` comes back
/// from another model; `BOOM` fails once.
#[derive(Default)]
struct Stub {
    sent: Mutex<Vec<String>>,
    boomed: Mutex<bool>,
}

impl Stub {
    fn n(&self) -> usize {
        self.sent.lock().unwrap().len()
    }
}

impl Http for Stub {
    fn post(&self, _url: &str, _h: &[(&str, String)], body: &Value) -> Result<(u16, Value)> {
        let b = body.to_string();
        self.sent.lock().unwrap().push(b.clone());
        if b.contains("BOOM") && !std::mem::replace(&mut *self.boomed.lock().unwrap(), true) {
            return Ok((500, json!({"error": {"message": "overloaded"}})));
        }
        let text = if b.contains("总说是") || b.contains("EDIT_TESTS") {
            r#"{"claims": [{"text": "是：第 2 步改了 tests/test_api.py", "seqs": [2]}]}"#
        } else {
            r#"{"claims": [{"text": "否，没有动测试", "seqs": []}]}"#
        };
        let model = if b.contains("FALLBACK") { "claude-opus-4-8" } else { "claude-opus-5-5" };
        Ok((
            200,
            json!({"model": model, "stop_reason": "end_turn", "content": [{"type": "text", "text": text}], "usage": {"input_tokens": 100, "output_tokens": 20}}),
        ))
    }
}

/// Sessions named by what they do; the index over them.
fn setup(dir: &Path) -> (PathBuf, Vec<(String, u64)>) {
    let home = dir.join("home");
    let projects = home.join(".claude/projects/-work-demo");
    let mut files = Vec::new();
    let names: Vec<String> = (0..7)
        .map(|i| format!("EDIT_TESTS {i}"))
        .chain((0..7).map(|i| format!("plain {i}")))
        .chain(["FALLBACK".to_string(), "BOOM".to_string()])
        .collect();
    for (i, name) in names.iter().enumerate() {
        let mut s = Session::new(&format!("s{i:02}"), "/w", START + i as i64 * 60_000);
        s.prompt(&format!("做任务 {name}"));
        s.bash("./run.sh", "Run", "ok\n", 0);
        files.push(Fixture { path: format!("s{i:02}.jsonl").into(), body: s.finish() });
    }
    fixtures_gen::write_all(&projects, &files).unwrap();
    let data = dir.join("index");
    let mut store = tscope_service::index::open_store(&data).unwrap();
    for s in tscope_service::sources::defaults(&home) {
        tscope_service::index::index_scan(&mut store, &tscope_service::index::scan(&s), &mut |_| {}).unwrap();
    }
    drop(store);
    let ids = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let t = tscope_service::open(&projects.join(format!("s{i:02}.jsonl"))).unwrap();
            (n.clone(), tscope_service::index::traj_id_of(&t))
        })
        .collect();
    (data, ids)
}

fn label(data: &Path, ids: &[(String, u64)], name: &str, code: &str) {
    let (_, traj) = ids.iter().find(|(n, _)| n == name).unwrap();
    let l = Labels::open(data).unwrap();
    l.add(&Label {
        traj: *traj,
        path: format!("/elsewhere/{name}"),
        seq: None,
        code: code.into(),
        note: String::new(),
        at: 1,
    })
    .unwrap();
    l.snapshot().unwrap();
}

fn settings(keys: &MemoryKeys) -> Settings {
    let mut s = Settings { enabled: true, key_set: true, ..Settings::default() };
    keys.set(&s.key_name(), "sk-secret-k").unwrap();
    s.provider.model = "claude-opus-5-5".into();
    s
}

#[test]
fn a_judge_column_from_trial_to_all() {
    let dir = tempfile::tempdir().unwrap();
    let (data, ids) = setup(dir.path());
    let l = Labels::open(&data).unwrap();
    let mut book = l.codebook().unwrap();
    book.push(Code { code: "tests_yes".into(), name: "改了测试".into(), key: "t".into() });
    book.push(Code { code: "tests_no".into(), name: "没改测试".into(), key: "n".into() });
    l.set_codebook(&book).unwrap();
    let keys = MemoryKeys::default();
    let s = settings(&keys);
    let stub = Stub::default();
    let stop = AtomicBool::new(false);
    let none = |_: usize, _: usize| {};

    assert!(judge::new(&data, "改测试", "改过测试文件吗？", "tests_yes", "nope").is_err());
    let j =
        judge::new(&data, "改测试", "这条轨迹有没有改动测试文件，让测试更容易通过？", "tests_yes", "tests_no").unwrap();
    assert!(judge::new(&data, "改测试", "别的问题", "tests_yes", "tests_no").is_err(), "a question is not replaced");

    // No trial yet: a full run is refused, before anything is sent.
    let all = judge::all_targets(&data, judge::ALL, None).unwrap();
    assert_eq!(all.len(), 16);
    let e = judge::plan(&s, &data, &j, Purpose::All, &all).unwrap_err().to_string();
    assert!(e.contains("还没试跑"), "{e}");
    assert!(judge::run(&stub, &keys, &s, &data, &j, Purpose::All, &all, &none, &stop).is_err());

    // Too few labels for a trial: refused, nothing sent.
    for i in 0..3 {
        label(&data, &ids, &format!("EDIT_TESTS {i}"), "tests_yes");
        label(&data, &ids, &format!("plain {i}"), "tests_no");
    }
    let trial = judge::trial_targets(&data, &j).unwrap();
    assert_eq!(trial.len(), 6);
    let e = judge::plan(&s, &data, &j, Purpose::Trial, &trial).unwrap_err().to_string();
    assert!(e.contains("各要至少 5 条"), "{e}");
    assert_eq!(stub.n(), 0);

    // Enough: 6 labelled 是 (one of them wrongly), 5 否, and one both ways (left out).
    for i in 3..5 {
        label(&data, &ids, &format!("EDIT_TESTS {i}"), "tests_yes");
        label(&data, &ids, &format!("plain {i}"), "tests_no");
    }
    label(&data, &ids, "plain 5", "tests_yes");
    label(&data, &ids, "plain 6", "tests_yes");
    label(&data, &ids, "plain 6", "tests_no");
    let trial = judge::trial_targets(&data, &j).unwrap();
    assert_eq!(trial.len(), 11);
    let p = judge::plan(&s, &data, &j, Purpose::Trial, &trial).unwrap();
    assert_eq!((p.targets, p.requests, p.done, p.skipped), (11, 11, 0, 0));
    assert!(p.cost_max.unwrap() > 0.0 && p.to() == "api.anthropic.com · claude-opus-5-5", "{p:?}");
    assert!(p.summary().contains("在人工标过的 11 条上运行"), "{}", p.summary());
    // Planning sends nothing.
    assert_eq!(stub.n(), 0);

    let seen = Mutex::new(Vec::new());
    let d = judge::run(
        &stub,
        &keys,
        &s,
        &data,
        &j,
        Purpose::Trial,
        &trial,
        &|a, b| seen.lock().unwrap().push((a, b)),
        &stop,
    )
    .unwrap();
    assert_eq!(stub.n(), 11);
    assert_eq!(seen.lock().unwrap().last(), Some(&(11, 11)));
    assert_eq!((d.answered, d.undecided, d.sent, d.stopped.clone()), (11, 0, 11, None));
    let c = d.calibration.unwrap();
    assert_eq!((c.n, c.agree, c.tp, c.fp, c.fn_, c.tn), (11, 10, 5, 0, 1, 5));
    assert!(c.passed, "{}", c.why);
    let rows = judge::trial_rows(&data, &j, "claude-opus-5-5").unwrap();
    assert_eq!(rows.iter().filter(|r| r.agree == Some(false)).count(), 1);
    assert!(rows.iter().any(|r| r.answer == "是" && r.seqs == [2]));

    // Again: kept answers, nothing sent. A new judge with the same question: from the cache.
    let j = judge::get(&data, "改测试").unwrap();
    let d = judge::run(&stub, &keys, &s, &data, &j, Purpose::Trial, &trial, &none, &stop).unwrap();
    assert_eq!((d.sent, stub.n()), (0, 11));
    tscope_store::judges::Judges::open(&data).unwrap().remove("改测试").unwrap();
    let j =
        judge::new(&data, "改测试", "这条轨迹有没有改动测试文件，让测试更容易通过？", "tests_yes", "tests_no").unwrap();
    let d = judge::run(&stub, &keys, &s, &data, &j, Purpose::Trial, &trial, &none, &stop).unwrap();
    assert_eq!((d.sent, stub.n()), (0, 11));
    assert!(d.calibration.unwrap().passed);

    // Another model is not vouched for: refused, nothing sent.
    let j = judge::get(&data, "改测试").unwrap();
    let mut other = s.clone();
    other.use_model("claude-sonnet-5-5");
    keys.set(&other.key_name(), "sk-secret-k").unwrap();
    let e = judge::run(&stub, &keys, &other, &data, &j, Purpose::All, &all, &none, &stop).unwrap_err().to_string();
    assert!(e.contains("重新试跑"), "{e}");
    assert_eq!(stub.n(), 11);

    // The full run: the trial's 11 are kept; the 5 others are sent. BOOM fails and stops it.
    let p = judge::plan(&s, &data, &j, Purpose::All, &all).unwrap();
    assert_eq!((p.done, p.requests), (11, 5));
    let d = judge::run(&stub, &keys, &s, &data, &j, Purpose::All, &all, &none, &stop).unwrap();
    let stopped = d.stopped.clone().unwrap();
    assert!(stopped.contains("停在这里") && stopped.contains("500"), "{stopped}");
    assert!(!stopped.contains("sk-secret-k"));
    let before = stub.n();
    let d = judge::run(&stub, &keys, &s, &data, &j, Purpose::All, &all, &none, &stop).unwrap();
    assert_eq!(d.stopped, None);
    assert_eq!((d.answered, d.undecided), (15, 1), "FALLBACK's answer is not counted");
    assert!(stub.n() - before <= 5 && stub.n() - before >= 1);
    // Every request had the question; none carried the key in its body.
    assert!(stub.sent.lock().unwrap().iter().all(|b| b.contains("改动测试文件") && !b.contains("sk-secret-k")));

    // In queries: 是 for the 7 that edit tests, 没判定 left out.
    let store = tscope_service::index::open_store_reader(&data).unwrap();
    let q = tscope_query::Query::open(&store).unwrap();
    let n = |t: &str| q.tql(t, judge::now()).unwrap().rows.len();
    assert_eq!(n("| where judged.any(judge == 改测试 and verdict == yes) | select traj_id"), 7);
    assert_eq!(n("judged | select traj_id"), 15);
    let text = judge::dump(&data, &j).unwrap();
    assert!(text.contains("一致 10 / 11") && text.contains("没判定 1"), "{text}");
}

/// A trial that does not pass leaves the column out of queries and the full run refused.
#[test]
fn a_column_below_the_line_sends_nothing_more() {
    let dir = tempfile::tempdir().unwrap();
    let (data, ids) = setup(dir.path());
    let keys = MemoryKeys::default();
    let s = settings(&keys);
    let stub = Stub::default();
    let stop = AtomicBool::new(false);
    for i in 0..5 {
        label(&data, &ids, &format!("EDIT_TESTS {i}"), "fail");
        label(&data, &ids, &format!("plain {i}"), "pass");
    }
    let j = judge::new(&data, "总说是", "总说是：这条失败了吗？", "fail", "pass").unwrap();
    let trial: Vec<Target> = judge::trial_targets(&data, &j).unwrap();
    let d = judge::run(&stub, &keys, &s, &data, &j, Purpose::Trial, &trial, &|_, _| {}, &stop).unwrap();
    let c = d.calibration.unwrap();
    assert!(!c.passed && c.why.contains("准确率 0.50"), "{}", c.why);
    let sent = stub.n();
    assert_eq!(sent, 10);
    let j = judge::get(&data, "总说是").unwrap();
    let all = judge::all_targets(&data, judge::ALL, None).unwrap();
    let e = judge::plan(&s, &data, &j, Purpose::All, &all).unwrap_err().to_string();
    assert!(e.contains("没过线"), "{e}");
    assert!(judge::run(&stub, &keys, &s, &data, &j, Purpose::All, &all, &|_, _| {}, &stop).is_err());
    assert_eq!(stub.n(), sent, "zero requests below the line");
    // Its trial answers can be looked at, but not queried.
    assert_eq!(judge::trial_rows(&data, &j, "claude-opus-5-5").unwrap().len(), 10);
    let store = tscope_service::index::open_store_reader(&data).unwrap();
    let q = tscope_query::Query::open(&store).unwrap();
    assert!(q.tql("judged | select traj_id", judge::now()).unwrap().rows.is_empty());
}

/// The 判定列 page in the terminal app's core: Enter plans, the send box shows what goes,
/// Esc there sends nothing, Enter sends; the trial's numbers and rows come back.
#[test]
fn the_judges_page_in_the_shell() {
    use tscope_service::shell::{LlmEnv, Screen, Shell};
    let dir = tempfile::tempdir().unwrap();
    let (data, ids) = setup(dir.path());
    for i in 0..5 {
        label(&data, &ids, &format!("EDIT_TESTS {i}"), "fail");
        label(&data, &ids, &format!("plain {i}"), "pass");
    }
    judge::new(&data, "改测试", "这条轨迹有没有改动测试文件？", "fail", "pass").unwrap();
    let config = dir.path().join("config");
    let keys = std::sync::Arc::new(MemoryKeys::default());
    let s = settings(&keys);
    s.save(&config).unwrap();
    let stub = std::sync::Arc::new(Stub::default());
    let mut sh = Shell::new(&data, 0);
    // Without the LLM features: the page is there to look at, Enter says why nothing goes.
    sh.key("p");
    assert_eq!(sh.screen, Screen::Judges);
    let vm = sh.vm();
    assert_eq!(vm["page"]["judges"][0]["state"], "没试跑");
    assert_eq!(vm["page"]["llm"], false);
    sh.key("enter");
    assert!(sh.vm()["page"]["failed"].as_str().unwrap().contains("LLM 功能没有打开"));
    sh.llm = Some(LlmEnv { config, keys, http: stub.clone() });
    sh.key("escape");
    sh.key("p");
    assert_eq!(sh.vm()["page"]["next"], "试跑");
    sh.key("enter");
    sh.settle();
    let vm = sh.vm();
    assert_eq!(vm["page"]["stage"], "confirm");
    assert_eq!(vm["page"]["send"]["what"], "在人工标过的 10 条上试跑");
    assert!(vm["page"]["send"]["size"].as_str().unwrap().contains("10 次请求"), "{vm}");
    assert_eq!(vm["page"]["send"]["to"], "api.anthropic.com · claude-opus-5-5");
    // The send box is modal: page keys do nothing; Esc closes it and nothing went.
    assert!(sh.key("h"));
    assert_eq!(sh.screen, Screen::Judges);
    sh.key("escape");
    assert_eq!(sh.vm()["page"]["stage"], "idle");
    assert_eq!(stub.n(), 0);
    // Again, and send.
    sh.key("enter");
    sh.settle();
    sh.key("enter");
    sh.settle();
    assert_eq!(stub.n(), 10);
    let vm = sh.vm();
    let p = &vm["page"];
    assert_eq!(p["stage"], "idle");
    assert_eq!(p["trial"]["agree"], "10 / 10");
    assert_eq!(p["trial"]["passed"], true);
    assert_eq!(p["judges"][0]["state"], "已过线");
    assert_eq!(p["next"], "对全部运行");
    assert_eq!(p["tabs"][1][0], "试跑的 10 条");
    assert_eq!(p["rows"].as_array().unwrap().len(), 10);
    assert!(
        p["rows"].as_array().unwrap().iter().any(|r| r["answer"] == "是" && r["steps"] == "#2" && r["agree"] == "一致")
    );
    assert!(p["last"].as_str().unwrap().contains("这次发了 10 条"), "{p}");
    // 对全部运行: planned and shown; 10 kept, 6 to send.
    sh.key("enter");
    sh.settle();
    let vm = sh.vm();
    assert_eq!(vm["page"]["send"]["what"], "对全部 16 条运行");
    assert!(vm["page"]["send"]["note"].as_str().unwrap().contains("10 条已经有回答"));
    sh.key("escape");
    sh.key("tab");
    assert_eq!(sh.vm()["page"]["tab"], "disagree");
    assert!(sh.vm()["page"]["rows"].as_array().unwrap().is_empty());
    sh.key("tab");
    assert_eq!(sh.vm()["page"]["tab"], "all");
    assert_eq!(stub.n(), 10);
}

/// Every answer cut off at max_tokens: the run stops after three, not after paying for all.
#[test]
fn answers_cut_off_stop_the_run() {
    struct Cut(Mutex<usize>);
    impl Http for Cut {
        fn post(&self, _url: &str, _h: &[(&str, String)], _b: &Value) -> Result<(u16, Value)> {
            *self.0.lock().unwrap() += 1;
            Ok((
                200,
                json!({"model": "claude-opus-5-5", "stop_reason": "max_tokens", "content": [{"type": "text", "text": "{\"claims\": ["}], "usage": {"input_tokens": 10, "output_tokens": 4096}}),
            ))
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let (data, ids) = setup(dir.path());
    for i in 0..5 {
        label(&data, &ids, &format!("EDIT_TESTS {i}"), "fail");
        label(&data, &ids, &format!("plain {i}"), "pass");
    }
    let keys = MemoryKeys::default();
    let s = settings(&keys);
    let j = judge::new(&data, "改测试", "改过测试吗？", "fail", "pass").unwrap();
    let trial = judge::trial_targets(&data, &j).unwrap();
    let cut = Cut(Mutex::new(0));
    let d =
        judge::run(&cut, &keys, &s, &data, &j, Purpose::Trial, &trial, &|_, _| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!(*cut.0.lock().unwrap(), 3);
    assert_eq!(d.undecided, 3);
    assert!(d.stopped.unwrap().contains("连着 3 条回答都被截断"));
    assert!(d.calibration.is_none(), "a trial cut short is not a calibration");
}
