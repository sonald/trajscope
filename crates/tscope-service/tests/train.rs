//! 06 M6-4: training data. SFT is one conversation per trajectory in TRL's chat shape; DPO pairs
//! the best and the worst sample of a group, with a person's 改判 counted. Which trajectories
//! is a TQL query (results, labels, judge columns). Every line is read back and checked; the
//! formats are only checked for structure, not with a training script. Synthetic rows only.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tscope_query::Query;
use tscope_service::export::{Format, Options, describe, export};
use tscope_service::index::{index_scan, open_store, open_store_reader, scan, traj_id_of};
use tscope_service::train::{Counts, Shape, check_dpo, check_sft};
use tscope_store::labels::{Label, Labels};

const DATASET: &str = "demo/train";
const CODESCOUT: &str = "OpenHands/CodeScout_Training_Rollouts";

fn secret() -> String {
    format!("{}{}", "ghp_", "aB3dE5gH7jK9mN2pQ4sT6vW8yZ0cF1hLqq")
}

fn row(task: &str, passed: bool, exit: &str, ask: &str) -> Value {
    json!({"instance_id": task, "model_name": "m", "target": passed, "exit_status": exit,
    "generated_patch": "", "eval_logs": "",
    "trajectory": [
        {"role": "system", "text": "s"},
        {"role": "user", "text": ask},
        {"role": "ai", "text": format!("Look.\n```\nls {}\n```", if passed { "src" } else { "." })},
        {"role": "user", "text": "ok"},
    ]})
}

/// demo__a: passed (a key in its reply), failed, failed on a broken environment → one pair.
/// demo__b: both failed → no pair. demo__c: one sample. demo__e: the two were asked differently.
/// CodeScout (pass line 3): demo__list-1 rewards 3.0 and 1.5 → a pair by result; demo__list-3
/// 1.5 and 0.75, both failed → a pair by reward; demo__list-2 0 and 0 → none.
/// One Claude Code session: in no group.
fn setup(dir: &Path) -> PathBuf {
    let fix = |t: &str| format!("Fix {t}.");
    let mut a = row("demo__a", true, "submitted", &fix("demo__a"));
    a["trajectory"][2]["text"] = json!(format!("Use {} here.\n```\nls src\n```", secret()));
    let rows = [
        a,
        row("demo__a", false, "submitted", &fix("demo__a")),
        row("demo__a", false, "exit_env", &fix("demo__a")),
        row("demo__b", false, "submitted", &fix("demo__b")),
        row("demo__b", false, "submitted", &fix("demo__b")),
        row("demo__c", true, "submitted", &fix("demo__c")),
        row("demo__e", true, "submitted", &format!("Fix demo__e, please; token {}.", secret())),
        row("demo__e", false, "submitted", "Fix demo__e."),
    ];
    let file = dir.join("rows.jsonl");
    std::fs::write(&file, rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
    let data = dir.join("index");
    tscope_service::datasets::import_with(
        &data,
        &[file],
        Some("nebius/SWE-agent-trajectories"),
        Some(DATASET),
        &["exit_env".to_string()],
    )
    .unwrap();
    let (_, mut cs) = fixtures_gen::dataset_rows().into_iter().find(|(p, _)| *p == CODESCOUT).unwrap();
    // demo__list-3: demo__list-1's two at half the reward, both under the pass line.
    let halves: Vec<Value> = cs
        .iter()
        .filter(|r| r["instance_id"] == "demo__list-1")
        .map(|r| {
            let mut r = r.clone();
            r["instance_id"] = json!("demo__list-3");
            for v in r["reward_dict"].as_object_mut().unwrap().values_mut() {
                *v = json!(v.as_f64().unwrap() / 2.0);
            }
            r
        })
        .collect();
    cs.extend(halves);
    let file = dir.join("codescout.jsonl");
    std::fs::write(&file, cs.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
    tscope_service::datasets::import_with(&data, &[file], Some(CODESCOUT), Some(CODESCOUT), &[]).unwrap();
    let home = dir.join("home");
    let projects = home.join(".claude/projects/-work-demo");
    std::fs::create_dir_all(&projects).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/claude_code/basic.jsonl");
    std::fs::copy(fixture, projects.join("basic.jsonl")).unwrap();
    let mut store = open_store(&data).unwrap();
    index_scan(&mut store, &scan(&tscope_service::datasets::source(&data)), &mut |_| {}).unwrap();
    for s in tscope_service::sources::defaults(&home).into_iter().filter(|s| s.root.starts_with(&home)) {
        index_scan(&mut store, &scan(&s), &mut |_| {}).unwrap();
    }
    data
}

fn query(data: &Path) -> Query {
    Query::open(&open_store_reader(data).unwrap()).unwrap()
}

fn opts(data: &Path) -> Options {
    Options { redact: true, labels: Some(data.to_path_buf()), ..Default::default() }
}

fn run(data: &Path, tql: &str, format: Format, out: &Path) -> tscope_service::export::Outcome {
    let sql = tscope_query::tql::compile(tql, 0).unwrap();
    export(&query(data), &sql, format, Some(out), &opts(data)).unwrap()
}

fn lines(p: &Path) -> Vec<Value> {
    std::fs::read_to_string(p).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn ids(q: &Query, tql: &str) -> Vec<String> {
    let mut v: Vec<String> = q.tql(tql, 0).unwrap().rows.into_iter().map(|r| r[0].clone().unwrap()).collect();
    v.sort();
    v
}

fn path_of(q: &Query, task: &str, n: usize) -> PathBuf {
    let rows = q.table(&format!("SELECT path FROM trajectories WHERE task_id = '{task}' ORDER BY path")).unwrap().rows;
    PathBuf::from(rows[n][0].clone().unwrap())
}

#[test]
fn sft_is_one_conversation_per_trajectory() {
    let dir = tempfile::tempdir().unwrap();
    let data = setup(dir.path());
    let q = query(&data);
    let all = ids(&q, "trajectories | select traj_id");
    assert_eq!(all.len(), 15);

    let out = dir.path().join("all.sft.jsonl");
    let o = run(&data, "trajectories", Format::Sft, &out);
    assert_eq!(o.rows, 15, "{:?}", o.dropped);
    let text = std::fs::read_to_string(&out).unwrap();
    let mut n = Counts::default();
    for l in text.lines() {
        check_sft(l, &mut n).unwrap();
    }
    assert_eq!(n.lines, 15);
    assert!(n.calls > 0 && n.results > 0);
    assert!(!text.contains(&secret()), "redacted");
    assert!(dir.path().join("all.sft.jsonl.redaction.tsv").exists());
    let got = lines(&out);
    let mut traj: Vec<String> = got.iter().map(|v| v["meta"]["traj_id"].as_str().unwrap().to_string()).collect();
    traj.sort();
    assert_eq!(traj, all);

    // A CodeScout sample: the call with object arguments, its answer naming the tool and call.
    let cs = got.iter().find(|v| v["meta"]["dataset"] == CODESCOUT && v["meta"]["reward"].is_number()).unwrap();
    let m = cs["messages"].as_array().unwrap();
    let call = m.iter().find(|m| m["tool_calls"].is_array()).unwrap();
    assert_eq!(call["role"], "assistant");
    let c = &call["tool_calls"][0];
    assert_eq!((c["type"].as_str(), c["function"]["name"].as_str()), (Some("function"), Some("terminal")));
    assert_eq!(c["function"]["arguments"], json!({"command": "rg -n 'fn list' src"}));
    let answer = m.iter().find(|m| m["role"] == "tool").unwrap();
    assert_eq!((answer["name"].as_str(), answer["tool_call_id"].as_str()), (Some("terminal"), c["id"].as_str()));
    // A dataset row's system prompt comes first; a command written in the text is in both.
    let a = got.iter().find(|v| v["meta"]["task_id"] == "demo__a" && v["meta"]["outcome"] == "fail").unwrap();
    assert_eq!(a["messages"][0], json!({"role": "system", "content": "s"}));
    let said = a["messages"].as_array().unwrap().iter().find(|m| m["role"] == "assistant").unwrap();
    assert!(said["content"].as_str().unwrap().contains("```\nls .\n```"));
    assert_eq!(said["tool_calls"][0]["function"]["arguments"], json!({"command": "ls ."}));
    assert_eq!(cs["messages"][0]["role"], "system");
    // Every key of meta in every line; the environment problem as such.
    let keys = |v: &Value| v["meta"].as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert!(got.iter().all(|v| keys(v) == keys(&got[0])));
    assert!(got.iter().any(|v| v["meta"]["outcome"] == "infra"));
    let said = describe(&o, Format::Sft, true);
    assert!(said.contains("SFT JSONL") && said.contains("合 TRL 对话格式") && said.contains("思考没有导出"), "{said}");

    // By result: what passed.
    let out = dir.path().join("pass.sft.jsonl");
    let o = run(&data, r#"outcomes | where outcome == "pass""#, Format::Sft, &out);
    let passed = ids(&q, r#"outcomes | where outcome == "pass" | select traj_id"#);
    assert_eq!(o.rows, passed.len());
    assert!(lines(&out).iter().all(|v| v["meta"]["outcome"] == "pass"));

    // By label: the one with a step label.
    let l = Labels::open(&data).unwrap();
    let t = tscope_service::open(&path_of(&q, "demo__b", 0)).unwrap();
    let id = traj_id_of(&t);
    l.add(&Label {
        traj: id,
        path: t.path.clone(),
        seq: Some(1),
        code: "first_fail".into(),
        note: String::new(),
        at: 5,
    })
    .unwrap();
    l.snapshot().unwrap();
    let out = dir.path().join("label.sft.jsonl");
    run(&data, r#"labels | where code == "first_fail""#, Format::Sft, &out);
    let got = lines(&out);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0]["meta"]["traj_id"], id.to_string());

    // By judge column: the one the passed judge answered 是.
    use tscope_store::judges::{Calibrated, Judge, Judges, Verdict};
    let j = Judges::open(&data).unwrap();
    j.add(&Judge {
        name: "leak".into(),
        question: "?".into(),
        yes_code: "fail".into(),
        no_code: "pass".into(),
        at: 1,
        calibration: None,
    })
    .unwrap();
    let t = tscope_service::open(&path_of(&q, "demo__c", 0)).unwrap();
    for (traj, verdict) in [(traj_id_of(&t), "yes"), (id, "no")] {
        j.put(&Verdict {
            judge: "leak".into(),
            traj,
            path: String::new(),
            verdict: verdict.into(),
            seqs: vec![1],
            why: String::new(),
            model: "m".into(),
            prompt_version: "judge-1".into(),
            cost: None,
            at: 1,
        })
        .unwrap();
    }
    j.set_calibration(
        "leak",
        &Calibrated { model: "m".into(), prompt_version: "judge-1".into(), passed: true, detail: "{}".into(), at: 2 },
    )
    .unwrap();
    j.snapshot().unwrap();
    let out = dir.path().join("judge.sft.jsonl");
    run(&data, r#"judged | where judge == "leak" and verdict == "yes""#, Format::Sft, &out);
    let got = lines(&out);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0]["meta"]["traj_id"], traj_id_of(&t).to_string());
}

#[test]
fn dpo_pairs_the_best_and_worst_of_a_group() {
    let dir = tempfile::tempdir().unwrap();
    let data = setup(dir.path());
    let q = query(&data);

    let out = dir.path().join("all.dpo.jsonl");
    let o = run(&data, "trajectories", Format::Dpo, &out);
    assert_eq!(o.rows, 3);
    let why: Vec<(&str, usize)> = o.unpaired.iter().map(|(k, n)| (*k, *n)).collect();
    assert_eq!(
        why,
        [
            ("不是数据集里的样本", 1),
            ("只有一条样本的组", 1),
            ("环境问题的样本", 1),
            ("结果和奖励都一样的组", 2),
            ("题面不一样的组", 1),
        ]
    );
    let text = std::fs::read_to_string(&out).unwrap();
    let mut n = Counts::default();
    for l in text.lines() {
        check_dpo(l, &mut n).unwrap();
    }
    assert!(!text.contains(&secret()));
    let said = describe(&o, Format::Dpo, true);
    assert!(
        said.contains("导出了 3 对") && said.contains("没有配成对的：") && said.contains("题面不一样的组 1"),
        "{said}"
    );

    let got = lines(&out);
    let group = |g: &str| got.iter().find(|v| v["meta"]["group"].as_str().unwrap().contains(g)).unwrap().clone();
    // demo__a: what passed over what failed; the broken environment's sample is in no pair.
    let a = group("demo__a");
    assert_eq!(a["prompt"], json!([{"role": "system", "content": "s"}, {"role": "user", "content": "Fix demo__a."}]));
    assert_eq!(
        (a["meta"]["chosen"]["outcome"].as_str(), a["meta"]["rejected"]["outcome"].as_str()),
        (Some("pass"), Some("fail"))
    );
    assert_eq!(a["chosen"][0]["role"], "assistant");
    assert_eq!(a["rejected"].as_array().unwrap().last().unwrap()["role"], "tool");
    let (chosen, rejected) = (a["meta"]["chosen"]["traj_id"].clone(), a["meta"]["rejected"]["traj_id"].clone());
    assert_eq!(chosen, traj_id_of(&tscope_service::open(&path_of(&q, "demo__a", 0)).unwrap()).to_string());
    // CodeScout: what passed the line over what did not; with both under it, the higher reward.
    let rewards = |v: &Value| (v["meta"]["chosen"]["reward"].as_f64(), v["meta"]["rejected"]["reward"].as_f64());
    let cs = group("demo__list-1");
    assert_eq!(rewards(&cs), (Some(3.0), Some(1.5)));
    assert_eq!(cs["meta"]["chosen"]["outcome"], "pass");
    let cs = group("demo__list-3");
    assert_eq!(rewards(&cs), (Some(1.5), Some(0.75)));
    assert_eq!(
        (cs["meta"]["chosen"]["outcome"].as_str(), cs["meta"]["rejected"]["outcome"].as_str()),
        (Some("fail"), Some("fail"))
    );

    // A group with no pair is not redacted: nothing of it is counted as changed.
    let sql = tscope_query::tql::compile(r#"| where task_id == "demo__e""#, 0).unwrap();
    let o = export(&q, &sql, Format::Dpo, Some(&dir.path().join("e.dpo.jsonl")), &opts(&data)).unwrap();
    assert_eq!((o.rows, o.changes.len()), (0, 0), "{:?}", o.unpaired);

    // A person says the other way round on demo__a: the pair turns over.
    let l = Labels::open(&data).unwrap();
    for (i, code) in [(0, "fail"), (1, "pass")] {
        let t = tscope_service::open(&path_of(&q, "demo__a", i)).unwrap();
        l.add(&Label {
            traj: traj_id_of(&t),
            path: t.path.clone(),
            seq: None,
            code: code.into(),
            note: String::new(),
            at: 9,
        })
        .unwrap();
    }
    l.snapshot().unwrap();
    let out = dir.path().join("again.dpo.jsonl");
    run(&data, r#"| where dataset == "demo/train""#, Format::Dpo, &out);
    let again = lines(&out);
    let a = again.iter().find(|v| v["meta"]["group"].as_str().unwrap().contains("demo__a")).unwrap();
    assert_eq!((&a["meta"]["chosen"]["traj_id"], &a["meta"]["rejected"]["traj_id"]), (&rejected, &chosen));
    assert_eq!(a["meta"]["chosen"]["outcome_by"], "human");
}

#[test]
fn bad_lines_are_caught() {
    let call = |args: Value| {
        json!({"messages": [
            {"role": "user", "content": "go"},
            {"role": "assistant", "content": "", "tool_calls": [{"id": "c1", "type": "function", "function": {"name": "ls", "arguments": args}}]},
            {"role": "tool", "name": "ls", "tool_call_id": "c1", "content": "ok"},
        ], "meta": {"traj_id": "1"}})
        .to_string()
    };
    let mut n = Counts::default();
    check_sft(&call(json!({"path": "."})), &mut n).unwrap();
    assert!(check_sft(&call(json!("{\"path\": \".\"}")), &mut n).unwrap_err().contains("arguments"));
    let orphan = json!({"messages": [{"role": "user", "content": "go"}, {"role": "assistant", "content": "x"},
        {"role": "tool", "name": "ls", "tool_call_id": "c9", "content": "ok"}], "meta": {"traj_id": "1"}});
    assert!(check_sft(&orphan.to_string(), &mut n).unwrap_err().contains("对不上"));
    let no_answer = json!({"messages": [{"role": "user", "content": "go"}], "meta": {"traj_id": "1"}});
    assert!(check_sft(&no_answer.to_string(), &mut n).is_err());
    let same = json!({"prompt": [{"role": "user", "content": "go"}], "chosen": [{"role": "assistant", "content": "a"}],
        "rejected": [{"role": "assistant", "content": "b"}], "meta": {"chosen": {"traj_id": "1"}, "rejected": {"traj_id": "1"}}});
    assert!(check_dpo(&same.to_string(), &mut n).is_err());
    // A field of two types would not load as one column; tool arguments may differ.
    let mut s = Shape::default();
    s.add(&serde_json::from_str(&call(json!({"path": "."}))).unwrap());
    s.add(&serde_json::from_str(&call(json!({"path": ["a", "b"]}))).unwrap());
    assert_eq!(s.conflict(), None);
    s.add(&json!({"meta": {"traj_id": 1}}));
    assert_eq!(s.conflict().as_deref(), Some("meta.traj_id 有 number、string 几种类型"));
}
