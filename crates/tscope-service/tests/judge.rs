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
    // v4 6a: each answer that came back is written down under 判定列 (kept ones are not).
    let m = tscope_service::spend::month(&data, judge::now(), 0);
    assert_eq!(m.lines[2].name, "判定列");
    assert!((11..=16).contains(&m.lines[2].count), "{m:?}");
    assert_eq!(m.lines.iter().map(|l| l.count).sum::<usize>(), m.lines[2].count);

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

/// The 判定列 page in the terminal app's core (design/v4 B3): the size shows before Enter
/// without sending anything, Enter opens the send box, Esc there sends nothing, Enter sends;
/// the trial's figures and grid come back, and 对全部运行 then covers the judge's scope.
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
    let p = &vm["page"];
    assert_eq!(p["count"], "1 列");
    assert_eq!(p["judges"][0]["sub"], "本机会话 · 还没试跑，你标了“是”5 条、“否”5 条");
    assert_eq!(p["llm"], false);
    assert_eq!(p["card"]["title"], "模型功能没打开");
    assert_eq!(p["steps"][1]["text"], "在你标过的 10 条上试跑");
    assert_eq!(p["steps"][2]["text"], "对全部 16 条运行");
    assert!(p["trial"].is_null());
    assert_eq!(p["keys"]["start"], "Enter");
    sh.key("enter");
    assert!(sh.vm()["page"]["failed"].as_str().unwrap().contains("模型功能没有打开"));
    sh.llm = Some(LlmEnv { config, keys, http: stub.clone() });
    sh.key("escape");
    sh.key("p");
    // The size of the next step is worked out in the background; nothing is sent for it.
    sh.settle();
    let vm = sh.vm();
    let card = &vm["page"]["card"];
    assert_eq!(card["title"], "在你标过的 10 条上试跑");
    assert_eq!(card["go"], "先看要发什么");
    assert!(card["lines"][2].as_str().unwrap().contains("10 次请求"), "{card}");
    assert_eq!(stub.n(), 0);
    sh.key("enter");
    sh.settle();
    let vm = sh.vm();
    assert_eq!(vm["page"]["stage"], "confirm");
    assert_eq!(vm["page"]["send"]["what"], "在人工标过的 10 条上试跑");
    assert!(vm["page"]["send"]["size"].as_str().unwrap().contains("10 次请求"), "{vm}");
    assert_eq!(vm["page"]["send"]["to"], "api.anthropic.com · claude-opus-5-5");
    // The dialog's card: how many, how big, where to.
    let c = &vm["page"]["send_card"];
    assert_eq!(c["figures"][0]["big"], "10", "{c}");
    assert_eq!(c["figures"][0]["sub"], "你标过的，试跑");
    assert_eq!(c["figures"][2]["big"], "api.anthropic.com");
    assert!(c["first"][0].as_str().unwrap().starts_with("问题："), "{c}");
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
    let t = &p["trial"];
    assert_eq!(t["passed"], true);
    assert_eq!(
        (t["figures"][0]["big"].as_str(), t["figures"][0]["sub"].as_str()),
        (Some("100%"), Some("10 条里 10 条"))
    );
    assert_eq!(
        t["grid"],
        json!([[{"n": 5, "agree": true}, {"n": 0, "agree": false}], [{"n": 0, "agree": false}, {"n": 5, "agree": true}]])
    );
    assert_eq!(p["judges"][0]["sub"], "本机会话 · 试跑过，一致 100%，还没对全部运行");
    assert_eq!(p["steps"][1]["done"], true);
    assert_eq!(p["tabs"][0]["label"], "不一致 0");
    assert_eq!(p["tabs"][1]["label"], "试跑的 10 条");
    assert!(p["rows"].as_array().unwrap().is_empty());
    assert!(!p["rows_empty"].as_str().unwrap().is_empty());
    assert!(p["last"].as_str().unwrap().contains("这次发了 10 条"), "{p}");
    // 对全部运行: its size, then the send box; the 10 answered are not sent again.
    sh.settle();
    let vm = sh.vm();
    let card = &vm["page"]["card"];
    assert_eq!(card["title"], "对全部 16 条运行");
    assert!(card["lines"][1].as_str().unwrap().contains("10 条已经有回答"), "{card}");
    sh.key("enter");
    sh.settle();
    let vm = sh.vm();
    assert_eq!(vm["page"]["send"]["what"], "对全部 16 条运行");
    assert!(vm["page"]["send"]["note"].as_str().unwrap().contains("10 条已经有回答"));
    sh.key("escape");
    // The trial's rows, and the list's own keys.
    sh.key("tab");
    let vm = sh.vm();
    assert_eq!(vm["page"]["tab"], "trial");
    let rows = vm["page"]["rows"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 10);
    assert!(rows.iter().any(|r| r["you"] == "是" && r["model"] == "是" && r["agree"] == true));
    sh.key("down");
    assert_eq!(sh.vm()["page"]["focus"], "rows");
    sh.key("j");
    assert_eq!(sh.vm()["page"]["row"], 1);
    assert_eq!(sh.vm()["page"]["at"], 0, "j moves in the list, not between columns");
    // Enter opens the row's trajectory in the reader.
    sh.key("enter");
    assert_eq!(sh.screen, Screen::Reader);
    assert_eq!(stub.n(), 10);
}

/// 改问题: the open column's question changes, and its trial and answers go with the old one.
#[test]
fn changing_a_question_starts_its_trial_over() {
    use tscope_service::shell::{LlmEnv, Shell};
    let dir = tempfile::tempdir().unwrap();
    let (data, ids) = setup(dir.path());
    for i in 0..5 {
        label(&data, &ids, &format!("EDIT_TESTS {i}"), "pass");
        label(&data, &ids, &format!("plain {i}"), "fail");
    }
    // The stub says 是 to EDIT_TESTS: with the labels the other way round the trial fails.
    judge::new(&data, "改测试", "这条轨迹有没有改动测试文件？", "fail", "pass").unwrap();
    let config = dir.path().join("config");
    let keys = std::sync::Arc::new(MemoryKeys::default());
    settings(&keys).save(&config).unwrap();
    let stub = std::sync::Arc::new(Stub::default());
    let mut sh = Shell::new(&data, 0);
    sh.llm = Some(LlmEnv { config, keys, http: stub.clone() });
    sh.key("p");
    sh.settle();
    sh.key("enter");
    sh.settle();
    sh.key("enter");
    sh.settle();
    assert_eq!(stub.n(), 10);
    let vm = sh.vm();
    let p = &vm["page"];
    assert_eq!(p["judges"][0]["failed"], true);
    assert!(p["judges"][0]["sub"].as_str().unwrap().contains("先改问题"), "{p}");
    assert_eq!(p["card"]["title"], "先改问题或换模型，再试跑");
    assert!(p["card"]["go"].is_null());
    assert_eq!(p["tabs"][0]["label"], "不一致 10");
    // Enter does not send the same question again.
    sh.key("enter");
    sh.settle();
    assert_eq!(sh.vm()["page"]["stage"], "idle");
    assert!(sh.vm()["page"]["failed"].as_str().unwrap().contains("先改问题"));
    assert_eq!(stub.n(), 10);
    // e: the question to change, its old text in the box.
    sh.key("e");
    let vm = sh.vm();
    assert_eq!(vm["page"]["stage"], "new");
    assert_eq!(vm["page"]["new"]["editing"], true);
    assert_eq!(vm["page"]["new"]["draft"], "这条轨迹有没有改动测试文件？");
    assert!(vm["page"]["new"]["note"].as_str().unwrap().contains("10 条回答都作废"), "{vm}");
    // Esc leaves it as it was.
    sh.key("escape");
    assert_eq!(judge::trial_rows(&data, &judge::get(&data, "改测试").unwrap(), "claude-opus-5-5").unwrap().len(), 10);
    sh.key("e");
    for _ in 0.."这条轨迹有没有改动测试文件？".chars().count() {
        sh.key("backspace");
    }
    sh.type_text("这条轨迹没改测试吗？");
    sh.key("enter");
    let vm = sh.vm();
    let p = &vm["page"];
    assert_eq!(p["stage"], "idle", "{p}");
    assert_eq!(p["question"], "这条轨迹没改测试吗？");
    assert!(p["trial"].is_null());
    assert_eq!(p["judges"][0]["failed"], false);
    assert!(p["judges"][0]["sub"].as_str().unwrap().contains("还没试跑"));
    let j = judge::get(&data, "改测试").unwrap();
    assert!(j.calibration.is_none());
    assert!(judge::trial_rows(&data, &j, "claude-opus-5-5").unwrap().iter().all(|r| r.answer.is_empty()));
    assert_eq!(stub.n(), 10);
}

/// A trial that did not pass may run again once the model is another (12-24 2B): the same
/// model on the same question is held back, as it would answer the same.
#[test]
fn a_failed_trial_runs_again_with_another_model() {
    use tscope_service::shell::{LlmEnv, Shell};
    let dir = tempfile::tempdir().unwrap();
    let (data, ids) = setup(dir.path());
    for i in 0..5 {
        label(&data, &ids, &format!("EDIT_TESTS {i}"), "pass");
        label(&data, &ids, &format!("plain {i}"), "fail");
    }
    judge::new(&data, "改测试", "这条轨迹有没有改动测试文件？", "fail", "pass").unwrap();
    let config = dir.path().join("config");
    let keys = std::sync::Arc::new(MemoryKeys::default());
    settings(&keys).save(&config).unwrap();
    let stub = std::sync::Arc::new(Stub::default());
    let mut sh = Shell::new(&data, 0);
    sh.llm = Some(LlmEnv { config: config.clone(), keys: keys.clone(), http: stub.clone() });
    sh.key("p");
    sh.settle();
    sh.key("enter");
    sh.settle();
    sh.key("enter");
    sh.settle();
    assert_eq!(stub.n(), 10);
    assert_eq!(sh.vm()["page"]["judges"][0]["failed"], true);
    sh.key("enter");
    sh.settle();
    assert_eq!(sh.vm()["page"]["failed"], judge::STUCK);
    assert_eq!(stub.n(), 10);
    // Another model in 设置: the trial is offered again, and asks before it sends.
    let mut other = settings(&keys);
    other.provider.model = "claude-sonnet-5-6".into();
    other.save(&config).unwrap();
    sh.key("escape");
    sh.key("p");
    sh.settle();
    let vm = sh.vm();
    let p = &vm["page"];
    assert_eq!(p["judges"][0]["failed"], false, "{p}");
    assert!(p["judges"][0]["sub"].as_str().unwrap().contains("换了模型，可以再试跑"), "{p}");
    assert_eq!(p["card"]["title"], "在你标过的 10 条上试跑", "{p}");
    assert!(p["trial"]["by"].as_str().unwrap().contains("claude-opus-5-5"));
    sh.key("enter");
    sh.settle();
    assert_eq!(sh.vm()["page"]["stage"], "confirm", "{}", sh.vm()["page"]);
    sh.key("enter");
    sh.settle();
    assert_eq!(stub.n(), 20, "the ten sent again, to the other model");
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

/// 对全部运行 by default covers the column's own scope (12-24 4a): a column labelled on a
/// dataset's samples asks those samples, one labelled on sessions asks the local sessions.
#[test]
fn run_on_all_covers_the_columns_dataset() {
    let dir = tempfile::tempdir().unwrap();
    let (data, ids) = setup(dir.path());
    let row = |task: &str| {
        json!({"instance_id": task, "model_name": "m", "target": true, "exit_status": "submitted", "generated_patch": "", "eval_logs": "",
               "trajectory": [{"role": "system", "text": "s"}, {"role": "user", "text": format!("Fix {task}.")}, {"role": "ai", "text": "Done.\n```\nsubmit\n```"}]})
        .to_string()
    };
    let rows = [row("demo__a"), row("demo__a"), row("demo__b")];
    std::fs::write(dir.path().join("rows.jsonl"), rows.join("\n") + "\n").unwrap();
    tscope_service::datasets::import(&data, &dir.path().join("rows.jsonl"), None, Some("demo/x")).unwrap();
    let mut store = tscope_service::index::open_store(&data).unwrap();
    let ds = tscope_service::datasets::source(&data);
    tscope_service::index::index_scan(&mut store, &tscope_service::index::scan(&ds), &mut |_| {}).unwrap();
    drop(store);
    let all = tscope_service::index::open_store_reader(&data).unwrap().all_trajectories().unwrap();
    let samples: Vec<&tscope_store::TrajRow> = all.iter().filter(|t| t.dataset.is_some()).collect();
    assert_eq!(samples.len(), 3);
    let sessions = all.iter().filter(|t| t.dataset.is_none() && t.parent_traj_id.is_none()).count();
    assert!(sessions > 3);

    judge::new(&data, "样本", "?", "fail", "pass").unwrap();
    let l = Labels::open(&data).unwrap();
    for (t, code) in samples.iter().zip(["fail", "pass"]) {
        l.add(&Label {
            traj: t.traj_id,
            path: t.path.clone(),
            seq: None,
            code: code.into(),
            note: String::new(),
            at: 1,
        })
        .unwrap();
    }
    l.snapshot().unwrap();
    let (scope, targets) = judge::column_targets(&data, &judge::get(&data, "样本").unwrap()).unwrap();
    assert_eq!(scope.as_deref(), samples[0].dataset.as_deref());
    assert_eq!(targets.len(), 3);
    assert!(targets.iter().all(|t| samples.iter().any(|s| s.traj_id == t.traj)));

    judge::new(&data, "会话", "?", "first_fail", "infra").unwrap();
    label(&data, &ids, "plain 0", "first_fail");
    label(&data, &ids, "plain 1", "infra");
    let (scope, targets) = judge::column_targets(&data, &judge::get(&data, "会话").unwrap()).unwrap();
    assert_eq!(scope, None);
    assert_eq!(targets.len(), sessions);
    // --all: everything, both.
    assert_eq!(judge::all_targets(&data, judge::ALL, None).unwrap().len(), sessions + 3);
}

/// A judge column on the task table: only answers a passed trial vouches for, per task.
#[test]
fn the_task_table_carries_passed_judge_columns() {
    use tscope_store::judges::{Calibrated, Judge, Judges, Verdict as V};
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("index");
    let row = |task: &str, ok: bool| {
        json!({"instance_id": task, "model_name": "m", "target": ok, "exit_status": "submitted", "generated_patch": "", "eval_logs": "",
               "trajectory": [{"role": "system", "text": "s"}, {"role": "user", "text": format!("Fix {task}.")}, {"role": "ai", "text": "Done.\n```\nsubmit\n```"}]})
        .to_string()
    };
    let rows = [row("demo__a", true), row("demo__a", false), row("demo__b", false)];
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(dir.path().join("rows.jsonl"), rows.join("\n") + "\n").unwrap();
    tscope_service::datasets::import(&data, &dir.path().join("rows.jsonl"), None, Some("demo/x")).unwrap();
    let mut store = tscope_service::index::open_store(&data).unwrap();
    let ds = tscope_service::datasets::source(&data);
    tscope_service::index::index_scan(&mut store, &tscope_service::index::scan(&ds), &mut |_| {}).unwrap();
    drop(store);
    let all = tscope_service::index::open_store_reader(&data).unwrap().all_trajectories().unwrap();
    assert_eq!(all.len(), 3);
    let j = Judges::open(&data).unwrap();
    for name in ["改测试", "没过线"] {
        j.add(&Judge {
            name: name.into(),
            question: "?".into(),
            yes_code: "fail".into(),
            no_code: "pass".into(),
            at: 1,
            calibration: None,
        })
        .unwrap();
        j.set_calibration(
            name,
            &Calibrated {
                model: "m".into(),
                prompt_version: "judge-1".into(),
                passed: name == "改测试",
                detail: "{}".into(),
                at: 2,
            },
        )
        .unwrap();
        for (i, t) in all.iter().enumerate() {
            j.put(&V {
                judge: name.into(),
                traj: t.traj_id,
                path: t.path.clone(),
                verdict: if i == 0 { "yes".into() } else { "no".into() },
                seqs: vec![],
                why: String::new(),
                model: "m".into(),
                prompt_version: "judge-1".into(),
                cost: None,
                at: 3,
            })
            .unwrap();
        }
    }
    j.snapshot().unwrap();
    let t = tscope_service::tasks::tasks_at(&data, "demo/x", tscope_service::tasks::Verdict::All).unwrap();
    assert_eq!(t.judges, ["改测试"], "a column below the line is not on the table");
    let cells: Vec<_> = t.rows.iter().map(|r| (r.task_id.clone(), r.judged.clone())).collect();
    let first = all[0].task_id.clone().unwrap();
    for (task, v) in cells {
        assert_eq!(
            v,
            [if task == first {
                if task == "demo__a" { "是 1 / 2" } else { "是 1 / 1" }
            } else if task == "demo__a" {
                "是 0 / 2"
            } else {
                "是 0 / 1"
            }]
        );
    }
    assert!(tscope_service::tasks::dump(&t, tscope_service::tasks::Verdict::All).contains("改测试 是"));
}

/// 加一列 on the page: the question typed, then the labels for 是 and 否.
#[test]
fn writing_a_judge_on_the_page() {
    use tscope_service::shell::{LlmEnv, Screen, Shell};
    let dir = tempfile::tempdir().unwrap();
    let (data, _) = setup(dir.path());
    let mut sh = Shell::new(&data, 0);
    // No column yet and the model off: the box opens all the same (12-24 3B), the page says
    // the trial will want the model.
    sh.key("p");
    assert_eq!(sh.vm()["page"]["empty"]["off_hint"], tscope_service::judge::OFF_HINT);
    sh.key("n");
    assert!(!sh.vm()["page"]["new"].is_null());
    assert!(sh.vm()["page"]["failed"].is_null());
    sh.key("escape");
    assert!(sh.vm()["page"]["new"].is_null());
    let config = dir.path().join("config");
    let keys = std::sync::Arc::new(MemoryKeys::default());
    settings(&keys).save(&config).unwrap();
    sh.llm = Some(LlmEnv { config, keys, http: std::sync::Arc::new(Stub::default()) });
    sh.key("escape");
    sh.key("p");
    sh.key("n");
    assert_eq!(sh.screen, Screen::Judges);
    // Letters are typed, not page keys.
    sh.type_text("hj，改过测试吗？");
    sh.key("backspace");
    let vm = sh.vm();
    assert_eq!(vm["page"]["new"]["step"], "question");
    assert_eq!(vm["page"]["new"]["draft"], "hj，改过测试吗");
    sh.key("enter");
    assert_eq!(sh.vm()["page"]["new"]["step"], "yes");
    assert_eq!(sh.vm()["page"]["new"]["codes"][1], "失败 · fail");
    // The dialog's rows: name, key, how many were labelled with it.
    let n = sh.vm()["page"]["new"].clone();
    assert_eq!(n["title"], "加一列判定 · 2 / 3 哪个标注算“是”");
    assert_eq!(n["items"][1]["name"], "失败");
    assert_eq!(n["items"][1]["key"], "b", "the label's own key");
    assert!(n["items"][1]["count"].as_str().unwrap().starts_with("标过 "), "{n}");
    assert_eq!(n["items"][1]["taken"], false);
    sh.key("j");
    sh.key("enter");
    let vm = sh.vm();
    assert_eq!(vm["page"]["new"]["step"], "no");
    assert_eq!(vm["page"]["new"]["yes"], "失败");
    assert_eq!(vm["page"]["new"]["title"], "加一列判定 · 3 / 3 哪个标注算“否”");
    assert_eq!(vm["page"]["new"]["items"][1]["taken"], true, "失败 is 是 already");
    // The same label for both is refused; 通过 for 否.
    sh.key("j");
    sh.key("enter");
    assert!(sh.vm()["page"]["failed"].as_str().unwrap().contains("两个不同的标注"));
    sh.key("k");
    sh.key("k");
    sh.key("enter");
    let vm = sh.vm();
    assert_eq!(vm["page"]["stage"], "idle", "{vm}");
    assert_eq!(vm["page"]["name"], "hj");
    assert_eq!(vm["page"]["question"], "hj，改过测试吗");
    assert!(vm["page"]["judges"][0]["sub"].as_str().unwrap().contains("还没试跑"), "{vm}");
    let j = judge::get(&data, "hj").unwrap();
    assert_eq!((j.yes_code.as_str(), j.no_code.as_str()), ("fail", "pass"));
    // Esc while writing goes back a step, then away; nothing made.
    sh.key("n");
    sh.type_text("x");
    sh.key("enter");
    sh.key("escape");
    sh.key("escape");
    assert_eq!(sh.vm()["page"]["stage"], "idle");
    assert_eq!(judge::name_for("改过测试吗？", &["改过测试吗".into()]), "改过测试吗2");
    assert_eq!(tscope_store::judges::Judges::read(&data).unwrap().list().unwrap().len(), 1);
}
