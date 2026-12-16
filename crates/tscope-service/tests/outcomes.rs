//! 06 M6-15: what counts as a sample's result. Endings the mapping lists are the environment's
//! problem (not in the pass rate, counted apart); a person's verdict on the whole trajectory
//! stands over the evaluation, with the original and the reason kept; the task table, the
//! card, the group and every export agree. Synthetic rows only.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tscope_query::Query;
use tscope_service::index::{index_scan, open_store, open_store_reader, scan, traj_id_of};
use tscope_service::outcome;
use tscope_service::tasks::{Verdict, tasks};
use tscope_store::labels::{Code, Labels, default_codebook};

const DATASET: &str = "demo/infra";

fn row(task: &str, passed: bool, exit: &str) -> Value {
    json!({"instance_id": task, "model_name": "m", "target": passed, "exit_status": exit,
    "generated_patch": "", "eval_logs": "",
    "trajectory": [
        {"role": "system", "text": "s"},
        {"role": "user", "text": format!("Fix {task}.")},
        {"role": "ai", "text": "Look.\n```\nls\n```"},
        {"role": "user", "text": "ok"},
    ]})
}

/// demo__a: passed, failed, failed on a broken environment, passed on a broken environment.
/// demo__b: both failed on a broken environment. demo__c: both failed.
fn setup(dir: &Path) -> PathBuf {
    let rows = [
        row("demo__a", true, "submitted"),
        row("demo__a", false, "submitted"),
        row("demo__a", false, "exit_env"),
        row("demo__a", true, "exit_env"),
        row("demo__b", false, "exit_env"),
        row("demo__b", false, "exit_env"),
        row("demo__c", false, "submitted"),
        row("demo__c", false, "submitted"),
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
    let mut store = open_store(&data).unwrap();
    index_scan(&mut store, &scan(&tscope_service::datasets::source(&data)), &mut |_| {}).unwrap();
    data
}

fn query(data: &Path) -> Query {
    Query::open(&open_store_reader(data).unwrap()).unwrap()
}

/// The dataset's files by task, in row order.
fn files(q: &Query, task: &str) -> Vec<PathBuf> {
    q.table(&format!("SELECT path FROM trajectories WHERE task_id = '{task}' ORDER BY path"))
        .unwrap()
        .rows
        .into_iter()
        .filter_map(|mut r| r.swap_remove(0))
        .map(PathBuf::from)
        .collect()
}

fn mark(l: &Labels, path: &Path, code: &str, at: i64) {
    let t = tscope_service::open(path).unwrap();
    assert!(l.toggle(traj_id_of(&t), &t.path, None, code, at).unwrap());
}

/// The view and the Rust rule give the same answer for every sample.
fn agree(data: &Path) {
    let q = query(data);
    let labels = outcome::labels_at(data);
    let t = q
        .table("SELECT path, raw_outcome, outcome, outcome_by, overridden, reason FROM outcomes ORDER BY path")
        .unwrap();
    assert!(!t.rows.is_empty());
    for r in t.rows {
        let traj = tscope_service::open(Path::new(r[0].as_deref().unwrap())).unwrap();
        let o = outcome::of(&traj, labels.as_ref());
        let rust = [
            o.raw.map(str::to_string),
            o.outcome.map(str::to_string),
            o.by.map(str::to_string),
            Some(o.overridden.to_string()),
            o.reason.clone(),
        ];
        assert_eq!(r[1..].to_vec(), rust.to_vec(), "{}", r[0].as_deref().unwrap());
    }
}

#[test]
fn environment_problems_and_a_persons_verdict() {
    let dir = tempfile::tempdir().unwrap();
    let data = setup(dir.path());
    let q = query(&data);

    // The mapping: environment problems are not in the denominator; a pass on a broken
    // environment stays a pass; a task with nothing but is under 环境问题, not 未评测.
    let t = tasks(&q, DATASET, Verdict::All).unwrap();
    let rows: Vec<(&str, usize, usize, usize, usize, Verdict)> =
        t.rows.iter().map(|r| (r.task_id.as_str(), r.passed, r.evaluated, r.infra, r.changed, r.verdict)).collect();
    assert_eq!(
        rows,
        [
            ("demo__a", 2, 3, 1, 0, Verdict::Mixed),
            ("demo__b", 0, 0, 2, 0, Verdict::Infra),
            ("demo__c", 0, 2, 0, 0, Verdict::AllFailed),
        ]
    );
    assert_eq!(t.counts, [3, 1, 0, 1, 0, 1]);
    assert_eq!(t.counts[1..].iter().sum::<usize>(), t.tasks, "the tabs split the tasks");
    assert!(t.rows[0].ending_text().starts_with("环境问题 1 · "), "{}", t.rows[0].ending_text());
    assert!(!t.rows[2].ending_text().contains("环境问题"));
    let tabs: Vec<&str> = t.tabs().iter().map(|(v, _)| v.text()).collect();
    assert_eq!(tabs, ["全部", "有对有错", "全对", "全错", "未评测", "环境问题"]);
    assert_eq!(tscope_service::tasks::next_tab(Some(&t), Verdict::NotEvaluated, true), Verdict::Infra);
    agree(&data);

    // A person: demo__c's first sample passed after all (with a reason that holds a secret),
    // its second was the environment; demo__a's failed one is marked failed (no 改判); on
    // demo__a's broken-environment failure, fail then pass: the latest stands.
    let l = Labels::open(&data).unwrap();
    let c = files(&q, "demo__c");
    mark(&l, &c[0], "pass", 10);
    let tc = tscope_service::open(&c[0]).unwrap();
    let secret = format!("{}{}", "ghp_", "aB3dE5gH7jK9mN2pQ4sT6vW8yZ0cF1hLqq");
    l.set_note(traj_id_of(&tc), &tc.path, None, &format!("评测脚本把输出比错了，{secret}"), 11).unwrap();
    mark(&l, &c[1], "infra", 12);
    let a = files(&q, "demo__a");
    mark(&l, &a[1], "fail", 13);
    mark(&l, &a[2], "fail", 14);
    mark(&l, &a[2], "pass", 15);
    // A step label is not a verdict on the sample.
    l.toggle(traj_id_of(&tscope_service::open(&a[0]).unwrap()), "x", Some(2), "fail", 16).unwrap();

    // The view a query already open reads the labels again.
    q.load_labels(&data).unwrap();
    let t = tasks(&q, DATASET, Verdict::All).unwrap();
    let rows: Vec<(&str, usize, usize, usize, usize, Verdict)> =
        t.rows.iter().map(|r| (r.task_id.as_str(), r.passed, r.evaluated, r.infra, r.changed, r.verdict)).collect();
    assert_eq!(
        rows,
        [
            ("demo__a", 3, 4, 0, 1, Verdict::Mixed),
            ("demo__b", 0, 0, 2, 0, Verdict::Infra),
            ("demo__c", 1, 1, 1, 2, Verdict::AllPassed),
        ]
    );
    assert_eq!(t.rows[2].ending_text(), "环境问题 1 · 改判 2 · 提交");
    agree(&data);

    // The card and the group say what counts, the original, and why.
    let o = outcome::of(&tc, Some(&l));
    let card = tscope_service::sample::card(&tc, &c, &o).unwrap();
    assert_eq!((card.passed, card.verdict.as_str()), (Some(true), "人工改判：通过（评测未通过）"));
    assert!(card.detail.contains("理由：评测脚本把输出比错了"), "{}", card.detail);
    let g = tscope_service::group::group_at(&data, DATASET, "demo__c").unwrap();
    let results: Vec<&str> = g.samples.iter().map(|s| s.result.as_str()).collect();
    assert_eq!(results, ["改判为通过", "改判为环境问题"]);
    assert!(g.summary().starts_with("2 条采样，通过 1 条，环境问题 1 条"), "{}", g.summary());
    let ga = tscope_service::group::group_at(&data, DATASET, "demo__a").unwrap();
    let results: Vec<&str> = ga.samples.iter().map(|s| s.result.as_str()).collect();
    assert_eq!(results, ["通过", "未通过", "改判为通过", "通过"]);

    // Exports: the table has what counts beside the evaluation's; TSM, STS and HTML carry it,
    // the reason redacted like the rest.
    use tscope_service::export::{Format, Options, Sheet, export, export_files};
    let out = dir.path().join("out");
    std::fs::create_dir(&out).unwrap();
    let opts = Options { redact: true, labels: Some(data.clone()), ..Default::default() };
    let tbl = tasks(&q, DATASET, Verdict::All).unwrap();
    let sheet = Sheet::for_tasks(&data, &out, &tbl, "全部", 0, 0).unwrap();
    assert_eq!(sheet.trajectories, 8);
    let sql = format!(
        "SELECT t.path, o.outcome, o.overridden, o.reason AS outcome_reason, t.resolved \
         FROM trajectories t JOIN outcomes o ON o.traj_id = t.traj_id WHERE t.path = '{}'",
        c[0].display()
    );
    let csv = out.join("c.csv");
    export(&q, &sql, Format::Csv, Some(&csv), &opts).unwrap();
    let text = std::fs::read_to_string(&csv).unwrap();
    assert!(text.contains("pass,true,") && text.contains(",false"), "{text}");
    assert!(!text.contains(&secret) && text.contains("REDACTED_GITHUB_TOKEN"), "{text}");

    let tsm = out.join("c.jsonl");
    export_files(&c, Format::Tsm, Some(&tsm), &opts).unwrap();
    let lines: Vec<Value> =
        std::fs::read_to_string(&tsm).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines[0]["outcome"]["outcome"], "pass");
    assert_eq!(lines[0]["outcome"]["raw"], "fail");
    assert_eq!(lines[0]["outcome"]["by"], "human");
    assert_eq!(lines[1]["outcome"]["outcome"], "infra");
    assert_eq!(lines[0]["eval"]["resolved"], false, "the evaluation's own value is kept");
    let reason = lines[0]["outcome"]["reason"].as_str().unwrap();
    assert!(reason.contains("评测脚本") && !reason.contains(&secret), "{reason}");

    let sts = out.join("c-sts");
    export_files(&c, Format::Sts, Some(&sts), &opts).unwrap();
    let first = std::fs::read_dir(&sts).unwrap().next().unwrap().unwrap().path();
    let all: Vec<String> =
        std::fs::read_dir(&sts).unwrap().map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap()).collect();
    assert!(all.iter().any(|f| f.contains("\"outcome\":{") && f.contains("\"overridden\":true")), "{first:?}");
    assert!(all.iter().all(|f| !f.contains(&secret)));

    let html = out.join("c.html");
    export_files(&c[..1], Format::Html, Some(&html), &opts).unwrap();
    let page = std::fs::read_to_string(&html).unwrap();
    assert!(page.contains("人工改判：通过（评测未通过），理由：评测脚本"), "page");
    assert!(!page.contains(&secret));
}

/// 06 M6-15: a labels file from before 环境问题 was a code gets it, unless its key is taken.
#[test]
fn an_older_codebook_gets_the_new_code() {
    let dir = tempfile::tempdir().unwrap();
    {
        let l = Labels::open(dir.path()).unwrap();
        l.set_codebook(&default_codebook()[..3]).unwrap();
    }
    let codes: Vec<String> =
        Labels::open(dir.path()).unwrap().codebook().unwrap().into_iter().map(|c| c.code).collect();
    assert_eq!(codes, ["pass", "fail", "first_fail", "infra"]);

    let other = tempfile::tempdir().unwrap();
    {
        let l = Labels::open(other.path()).unwrap();
        let mut cb = default_codebook()[..3].to_vec();
        cb.push(Code { code: "flaky".into(), name: "不稳定".into(), key: "i".into() });
        l.set_codebook(&cb).unwrap();
    }
    let codes: Vec<String> =
        Labels::open(other.path()).unwrap().codebook().unwrap().into_iter().map(|c| c.code).collect();
    assert_eq!(codes, ["pass", "fail", "first_fail", "flaky"], "its own `i` stays");
}
