//! 数据集 page (design/v4 b3-datasets): each imported dataset as a card (a bar of its tasks by
//! kind, the share of samples that passed, what its result is), and the chosen one in full: its
//! tasks by kind, how many steps passed and failed samples took, how they ended, how its rows
//! were read, its judge columns and the pass rate by repository. Worked out once here, words
//! included, so both front ends show the same; the task table (题目表) reads the same samples.
//!
//! A sample's result is the index's `outcomes` view ([`crate::outcome`]); a task's kind is the
//! rule of [`crate::tasks`].

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;
use serde::Serialize;
use tscope_query::Query;

use crate::tasks::Verdict;

/// The kinds a task can be, in the order the bars and tabs show them.
pub const KINDS: [Verdict; 5] =
    [Verdict::Mixed, Verdict::AllPassed, Verdict::AllFailed, Verdict::NotEvaluated, Verdict::Infra];

/// A short name for a kind, for front ends to pick colours by.
pub fn kind_code(v: Verdict) -> &'static str {
    match v {
        Verdict::All => "all",
        Verdict::Mixed => "mixed",
        Verdict::AllPassed => "passed",
        Verdict::AllFailed => "failed",
        Verdict::NotEvaluated => "unevaluated",
        Verdict::Infra => "infra",
    }
}

/// One sample of a dataset, as the index has it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Sample {
    pub dataset: String,
    pub task: String,
    pub traj_id: u64,
    pub path: String,
    /// The row it came from and its place among the row's samples (import order).
    pub row: u64,
    pub sample: u64,
    /// Tool calls.
    pub steps: u32,
    /// pass, fail, infra; None: not evaluated.
    pub outcome: Option<String>,
    /// The ending in plain words ([`crate::tasks::ending`]); 环境出错 when it was the
    /// environment's problem.
    pub ending: Option<String>,
    pub reward: Option<f64>,
    pub train_step: Option<i64>,
    /// One character per step ([`tscope_store::TrajRow::glyphs`]).
    pub glyphs: String,
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// The row and sample numbers in a dataset trajectory's id (`name#row` or `name#row#sample`).
fn place(native: &str) -> (u64, u64) {
    let mut parts = native.rsplit('#').map(|p| p.parse::<u64>().ok());
    match (parts.next().flatten(), parts.next().flatten()) {
        (Some(s), Some(r)) => (r, s),
        (Some(r), None) => (r, 0),
        _ => (u64::MAX, 0),
    }
}

/// Every sample of `dataset` (all datasets when None), by dataset, then task in the order the
/// rows came, then sample.
pub fn samples(q: &Query, dataset: Option<&str>) -> Result<Vec<Sample>> {
    let only = dataset.map_or(String::new(), |d| format!("AND t.dataset = {}", quote(d)));
    let t = q.table(&format!(
        "SELECT t.dataset, coalesce(t.task_id, t.native_id), t.traj_id, t.path, t.native_id, t.sample_idx,
                t.n_tool_calls, o.outcome, t.exit_status, t.reward, t.train_step, t.glyphs
         FROM trajectories t JOIN outcomes o ON o.traj_id = t.traj_id
         WHERE t.harness = 'dataset' {only}"
    ))?;
    let s = |v: &Option<String>| v.clone().unwrap_or_default();
    let mut out: Vec<Sample> = t
        .rows
        .iter()
        .map(|r| {
            let (row, sample) = place(&s(&r[4]));
            let outcome = r[7].clone();
            let ending = match outcome.as_deref() {
                Some("infra") => Some("环境出错".to_string()),
                _ => r[8].as_deref().map(crate::tasks::ending),
            };
            Sample {
                dataset: s(&r[0]),
                task: s(&r[1]),
                traj_id: r[2].as_deref().and_then(|v| v.parse().ok()).unwrap_or(0),
                path: s(&r[3]),
                row,
                sample: r[5].as_deref().and_then(|v| v.parse().ok()).unwrap_or(sample),
                steps: r[6].as_deref().and_then(|v| v.parse().ok()).unwrap_or(0),
                outcome,
                ending,
                reward: r[9].as_deref().and_then(|v| v.parse().ok()),
                train_step: r[10].as_deref().and_then(|v| v.parse().ok()),
                glyphs: s(&r[11]),
            }
        })
        .collect();
    // A task sits where its first row is.
    let mut first: BTreeMap<(String, String), u64> = BTreeMap::new();
    for x in &out {
        let e = first.entry((x.dataset.clone(), x.task.clone())).or_insert(x.row);
        *e = (*e).min(x.row);
    }
    out.sort_by_cached_key(|x| {
        (x.dataset.clone(), first[&(x.dataset.clone(), x.task.clone())], x.task.clone(), x.sample, x.row)
    });
    Ok(out)
}

/// One task's samples.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TaskSamples {
    pub task: String,
    #[serde(serialize_with = "verdict_code")]
    pub kind: Verdict,
    pub samples: Vec<Sample>,
}

fn verdict_code<S: serde::Serializer>(v: &Verdict, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(kind_code(*v))
}

impl TaskSamples {
    pub fn passed(&self) -> usize {
        self.samples.iter().filter(|s| s.outcome.as_deref() == Some("pass")).count()
    }

    /// Scored: passed or not.
    pub fn evaluated(&self) -> usize {
        self.samples.iter().filter(|s| matches!(s.outcome.as_deref(), Some("pass" | "fail"))).count()
    }
}

/// A task's kind from its samples: the rule of [`crate::tasks::tasks`].
pub fn kind_of(samples: &[Sample]) -> Verdict {
    let n = |o: &str| samples.iter().filter(|s| s.outcome.as_deref() == Some(o)).count();
    let (passed, failed, infra) = (n("pass"), n("fail"), n("infra"));
    match (passed + failed, passed) {
        (0, _) if infra > 0 => Verdict::Infra,
        (0, _) => Verdict::NotEvaluated,
        (e, p) if p == e => Verdict::AllPassed,
        (_, 0) => Verdict::AllFailed,
        _ => Verdict::Mixed,
    }
}

/// Samples (of one dataset, as [`samples`] orders them) grouped by task.
pub fn by_task(samples: Vec<Sample>) -> Vec<TaskSamples> {
    let mut out: Vec<TaskSamples> = Vec::new();
    for s in samples {
        match out.last_mut() {
            Some(t) if t.task == s.task => t.samples.push(s),
            _ => out.push(TaskSamples { task: s.task.clone(), kind: Verdict::All, samples: vec![s] }),
        }
    }
    for t in &mut out {
        t.kind = kind_of(&t.samples);
    }
    out
}

/// How many tasks of each kind ([`KINDS`] order).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KindCount {
    pub kind: &'static str,
    pub name: &'static str,
    pub n: usize,
}

pub(crate) fn kind_counts(tasks: &[TaskSamples]) -> Vec<KindCount> {
    KINDS
        .iter()
        .map(|k| KindCount { kind: kind_code(*k), name: k.text(), n: tasks.iter().filter(|t| t.kind == *k).count() })
        .collect()
}

/// A dataset in the list.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Card {
    pub name: String,
    pub preset: String,
    pub tasks: usize,
    pub samples: usize,
    pub kinds: Vec<KindCount>,
    pub passed: usize,
    pub evaluated: usize,
    /// "41%"; "—" when no sample was scored.
    pub rate: String,
    /// "117 道题 × 4 条采样 · 12月3日导入".
    pub sub: String,
    /// What its result is: "结果是对错，没有奖励 · 3 列判定".
    pub about: String,
    /// Judge columns with answers on it (tried or run).
    pub judges: usize,
    /// When it was imported (the time its `dataset.toml` was written).
    pub imported: Option<i64>,
}

/// The chosen dataset in full.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Page {
    pub card: Card,
    /// "nebius/SWE-agent-trajectories 的格式 · 本机文件 ~/data/swe-mini.jsonl · 12月3日导入 · 31 MB".
    pub meta: String,
    /// None when no sample has a step.
    pub steps: Option<StepBins>,
    /// How the samples ended, the most first; the environment's problems last.
    pub endings: Vec<Ending>,
    /// "按 nebius/SWE-agent-trajectories 读".
    pub format_by: String,
    pub format: Vec<FormatRow>,
    pub judges: Vec<JudgeLine>,
    /// By repository (the part of task names before `__`), the best first; empty when the
    /// names are not like that.
    pub repos: Vec<Repo>,
}

/// 走了几步: samples by how many steps, passed above the line, failed below.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StepBins {
    /// Steps per bin.
    pub width: u32,
    /// (passed, failed) per bin, from 0 steps.
    pub bins: Vec<(usize, usize)>,
    /// Bins that carry a number under them, with it.
    pub ticks: Vec<(usize, String)>,
    /// "每条采样算一份：线上面是通过的（平均 14 步），下面是没通过的（平均 20 步）".
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Ending {
    pub name: String,
    pub n: usize,
    /// The environment's problem (drawn hatched).
    pub infra: bool,
}

/// 认出来的格式: what a part of the trajectory is read from.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FormatRow {
    /// 题目, 一步, 结果, 结束方式, 奖励, 训练步.
    pub what: String,
    pub column: String,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct JudgeLine {
    pub name: String,
    /// "试跑一致 91%"; "试跑一致 71%，召回没到 80%".
    pub trial: String,
    /// The trial did not pass.
    pub failed: bool,
    /// "已对 465 条运行", "还没对全部运行", or empty.
    pub run: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Repo {
    pub name: String,
    pub passed: usize,
    pub failed: usize,
    pub rate: String,
}

/// "41%".
pub fn percent(part: usize, whole: usize) -> String {
    if whole == 0 { "—".into() } else { format!("{:.0}%", part as f64 * 100.0 / whole as f64) }
}

/// "12月3日" (with the year when not this year).
pub(crate) fn day_text(ts: i64, now: i64, tz: i32) -> String {
    let (y, m, d) = crate::home::civil(ts, tz);
    if y == crate::home::civil(now, tz).0 { format!("{m}月{d}日") } else { format!("{y}年{m}月{d}日") }
}

/// The mapping a dataset was imported with (a preset or one of yours), when it can be found.
pub fn mapping_of(preset: &str, config: Option<&Path>) -> Option<tscope_adapters::hf::Mapping> {
    crate::datasets::presets(config).into_iter().find(|m| m.name == preset)
}

/// The mapping the dataset `l` was read with: the one written beside it at its import, else
/// the preset or mapping of yours of that name.
pub(crate) fn mapping_used(
    data: &Path,
    l: &crate::datasets::Listed,
    config: Option<&Path>,
) -> Option<tscope_adapters::hf::Mapping> {
    crate::datasets::mapping_in(data, &l.name).or_else(|| mapping_of(&l.preset, config))
}

/// "文件 + 模块 + 实体" from `reward_dict.file_reward + reward_dict.module_reward + …`.
fn parts_text(expr: &str) -> String {
    expr.split('+').map(part_word).collect::<Vec<_>>().join(" + ")
}

/// A reward part's name in a word: `reward_dict.file_reward` → "文件".
pub(crate) fn part_word(p: &str) -> String {
    let last = p.trim().rsplit('.').next().unwrap_or_default();
    let word = last.trim_end_matches("_reward").trim_end_matches("_score");
    match word {
        "file" => "文件".to_string(),
        "module" => "模块".to_string(),
        "entity" => "实体".to_string(),
        "format" => "格式".to_string(),
        "correct" | "correctness" => "正确".to_string(),
        w => w.to_string(),
    }
}

pub(crate) fn number_text(x: f64) -> String {
    if x.fract() == 0.0 { format!("{x:.0}") } else { format!("{x}") }
}

/// What a dataset's result is, in a few words.
pub(crate) fn result_text(m: Option<&tscope_adapters::hf::Mapping>, samples: &[Sample]) -> String {
    let Some(m) = m else { return String::new() };
    let f = &m.fields;
    let reward = f.reward.as_deref().filter(|r| Some(*r) != f.resolved.as_deref());
    match (f.resolved.as_deref(), reward, f.pass_at) {
        (Some(_), None, _) => "结果是对错，没有奖励".into(),
        (Some(_), Some(_), _) => "结果是对错，另有奖励".into(),
        (_, Some(r), Some(p)) if r.contains('+') => format!("奖励 = {}，{} 分算通过", parts_text(r), number_text(p)),
        (_, Some(_), Some(p)) => format!("奖励到 {} 算通过", number_text(p)),
        (_, Some(_), None) => {
            let rewards: Vec<f64> = samples.iter().filter_map(|s| s.reward).collect();
            let lo = rewards.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = rewards.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            if rewards.is_empty() {
                "奖励，没有通过线：大于 0 算通过".into()
            } else {
                format!("奖励 {}–{}，没有通过线：大于 0 算通过", number_text(lo), number_text(hi))
            }
        }
        (None, None, _) => "没有结果".into(),
    }
}

/// The task count, samples per task, the import day.
fn sub_text(tasks: &[TaskSamples], samples: usize, imported: Option<i64>, now: i64, tz: i32) -> String {
    let mut per: BTreeMap<usize, usize> = BTreeMap::new();
    for t in tasks {
        *per.entry(t.samples.len()).or_default() += 1;
    }
    // Samples per task when (almost) every task has as many.
    let common = per.iter().max_by_key(|(k, n)| (**n, **k)).filter(|(_, n)| **n * 10 >= tasks.len() * 9);
    let mut s = match common {
        Some((k, _)) => format!("{} 道题 × {k} 条采样", tasks.len()),
        None => format!("{} 道题，{samples} 条采样", tasks.len()),
    };
    if let Some(at) = imported {
        s += &format!(" · {}导入", day_text(at, now, tz));
    }
    s
}

fn about_text(result: String, samples: &[Sample], judges: usize) -> String {
    let mut parts = vec![result];
    if samples.iter().any(|s| s.train_step.is_some()) {
        parts.push("有训练步".into());
    }
    if judges > 0 {
        parts.push(format!("{judges} 列判定"));
    }
    parts.retain(|p| !p.is_empty());
    parts.join(" · ")
}

/// Judge columns with answers on these samples: (judge, its answers on them).
pub(crate) fn judges_on(data: &Path, samples: &[Sample]) -> Vec<(tscope_store::judges::Judge, usize)> {
    let Ok(judges) = tscope_store::judges::Judges::read(data) else { return Vec::new() };
    let ids: std::collections::HashSet<u64> = samples.iter().map(|s| s.traj_id).collect();
    judges
        .list()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|j| {
            let cal = crate::judge::calibration(&j);
            let mine: Vec<_> =
                judges.verdicts(&j.name).unwrap_or_default().into_iter().filter(|v| ids.contains(&v.traj)).collect();
            if mine.is_empty() {
                return None;
            }
            // Answers its passed trial vouches for.
            let vouched = mine
                .iter()
                .filter(|v| {
                    cal.as_ref().is_some_and(|c| c.passed && c.model == v.model && c.prompt_version == v.prompt_version)
                        && v.verdict != "undecided"
                })
                .count();
            let answered = mine.iter().map(|v| v.traj).collect::<std::collections::HashSet<_>>().len();
            Some((j, if vouched > 0 { answered } else { 0 }))
        })
        .collect()
}

pub(crate) fn judge_line(j: &tscope_store::judges::Judge, answered: usize, samples: usize) -> JudgeLine {
    let cal = crate::judge::calibration(j);
    let (trial, failed) = match &cal {
        None => ("还没试跑".to_string(), false),
        Some(c) => {
            let agree = percent(c.agree, c.n);
            if c.passed {
                (format!("试跑一致 {agree}"), false)
            } else if c.positives < c.bar.min_each || c.negatives < c.bar.min_each {
                (format!("试跑一致 {agree}，人工标得不够"), true)
            } else if c.precision.unwrap_or(0.0) < c.bar.precision {
                (format!("试跑一致 {agree}，准确率没到 {:.0}%", c.bar.precision * 100.0), true)
            } else {
                (format!("试跑一致 {agree}，召回没到 {:.0}%", c.bar.recall * 100.0), true)
            }
        }
    };
    let run = match &cal {
        Some(c) if c.passed && answered >= samples && samples > 0 => format!("已对 {answered} 条运行"),
        Some(c) if c.passed => "还没对全部运行".into(),
        _ => String::new(),
    };
    JudgeLine { name: j.name.clone(), trial, failed, run }
}

fn card(
    listed: &crate::datasets::Listed,
    samples: &[Sample],
    judges: usize,
    m: Option<&tscope_adapters::hf::Mapping>,
    imported: Option<i64>,
    now: i64,
    tz: i32,
) -> (Card, Vec<TaskSamples>) {
    let tasks = by_task(samples.to_vec());
    let passed = tasks.iter().map(TaskSamples::passed).sum();
    let evaluated = tasks.iter().map(TaskSamples::evaluated).sum();
    let card = Card {
        name: listed.name.clone(),
        preset: listed.preset.clone(),
        tasks: tasks.len(),
        samples: samples.len(),
        kinds: kind_counts(&tasks),
        passed,
        evaluated,
        rate: percent(passed, evaluated),
        sub: sub_text(&tasks, samples.len(), imported, now, tz),
        about: about_text(result_text(m, samples), samples, judges),
        judges,
        imported,
    };
    (card, tasks)
}

/// "3 个，都在本机"; "还没有" when none.
pub fn count_text(n: usize) -> String {
    if n == 0 { "还没有".into() } else { format!("{n} 个，都在本机") }
}

/// The imported datasets in the order the page lists them: the first imported first.
pub fn ordered(data: &Path) -> Vec<crate::datasets::Listed> {
    let mut all = crate::datasets::listed(data);
    all.sort_by_cached_key(|l| (imported_at(data, &l.name).unwrap_or(i64::MAX), l.name.clone()));
    all
}

pub(crate) fn imported_at(data: &Path, name: &str) -> Option<i64> {
    let p = crate::datasets::root(data).join(crate::datasets::slug(name)).join("dataset.toml");
    let t = std::fs::metadata(p).ok()?.modified().ok()?;
    Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64)
}

/// Every imported dataset as a card, by name.
pub fn cards(data: &Path, config: Option<&Path>, now: i64, tz: i32) -> Result<Vec<Card>> {
    let listed = ordered(data);
    if listed.is_empty() {
        return Ok(Vec::new());
    }
    let store = crate::index::open_store_reader(data)?;
    let q = Query::open(&store)?;
    let all = samples(&q, None)?;
    let mut by: BTreeMap<&str, Vec<Sample>> = BTreeMap::new();
    for s in &all {
        by.entry(s.dataset.as_str()).or_default().push(s.clone());
    }
    Ok(listed
        .iter()
        .map(|l| {
            let mine = by.get(l.name.as_str()).cloned().unwrap_or_default();
            let judges = judges_on(data, &mine).len();
            card(l, &mine, judges, mapping_used(data, l, config).as_ref(), imported_at(data, &l.name), now, tz).0
        })
        .collect())
}

/// The bins of 走了几步, when some sample has steps.
fn step_bins(samples: &[Sample]) -> Option<StepBins> {
    let scored: Vec<&Sample> =
        samples.iter().filter(|s| matches!(s.outcome.as_deref(), Some("pass" | "fail"))).collect();
    let most = scored.iter().map(|s| s.steps).max().filter(|m| *m > 0)?;
    let width = [1u32, 2, 3, 4, 5, 10, 15, 20, 25, 50, 100, 200, 500, 1000]
        .into_iter()
        .find(|w| most / w < 14)
        .unwrap_or(most / 13 + 1);
    let mut bins = vec![(0, 0); (most / width + 1) as usize];
    for s in &scored {
        let b = &mut bins[(s.steps / width) as usize];
        if s.outcome.as_deref() == Some("pass") {
            b.0 += 1;
        } else {
            b.1 += 1;
        }
    }
    let ticks = (0..bins.len()).step_by(3).map(|i| (i, (i as u32 * width).to_string())).collect();
    let avg = |o: &str| {
        let v: Vec<u32> = scored.iter().filter(|s| s.outcome.as_deref() == Some(o)).map(|s| s.steps).collect();
        (!v.is_empty()).then(|| (v.iter().sum::<u32>() as f64 / v.len() as f64).round() as u32)
    };
    let side = |o: &str| avg(o).map_or(String::new(), |a| format!("（平均 {a} 步）"));
    let note = format!("每条采样算一份：线上面是通过的{}，下面是没通过的{}", side("pass"), side("fail"));
    Some(StepBins { width, bins, ticks, note })
}

fn endings_of(samples: &[Sample]) -> Vec<Ending> {
    let mut by: BTreeMap<(bool, String), usize> = BTreeMap::new();
    for s in samples {
        if let Some(e) = &s.ending {
            *by.entry((s.outcome.as_deref() == Some("infra"), e.clone())).or_default() += 1;
        }
    }
    let mut out: Vec<Ending> = by.into_iter().map(|((infra, name), n)| Ending { name, n, infra }).collect();
    out.sort_by(|a, b| a.infra.cmp(&b.infra).then(b.n.cmp(&a.n)).then(a.name.cmp(&b.name)));
    out
}

fn shape_note(m: &tscope_adapters::hf::Mapping) -> String {
    use tscope_adapters::hf::Shape;
    match m.steps.shape {
        Shape::TextActions => {
            format!("{} = ai 的一条，命令在 ``` 里", m.steps.role.as_deref().unwrap_or("role"))
        }
        Shape::OpenaiMessages => "一次工具调用".into(),
        Shape::Events => "一个事件".into(),
        Shape::MultiSample => "每个回答是一条采样".into(),
        Shape::PromptCompletion => "整段回答算一份".into(),
        Shape::Episodes => "一个回合".into(),
    }
}

pub(crate) fn format_rows(
    m: &tscope_adapters::hf::Mapping,
    samples: &[Sample],
    statuses: &[(String, usize)],
) -> Vec<FormatRow> {
    let f = &m.fields;
    let row = |what: &str, column: &str, note: String| FormatRow { what: what.into(), column: column.into(), note };
    let mut out = Vec::new();
    match (f.task_id.as_deref(), f.group.as_deref()) {
        (Some(c), _) | (None, Some(c)) => out.push(row("题目", c, String::new())),
        (None, None) if f.derive_group => {
            out.push(row("题目", m.steps.prompt.as_deref().unwrap_or("prompt"), "同一个提示词算一道题".into()))
        }
        _ => {}
    }
    out.push(row("一步", &format!("{}[]", m.steps.column), shape_note(m)));
    let reward = f.reward.as_deref().filter(|r| Some(*r) != f.resolved.as_deref());
    match (f.resolved.as_deref(), reward, f.pass_at) {
        (Some(c), _, _) => out.push(row("结果", c, "true 算通过".into())),
        (None, Some(c), Some(p)) => out.push(row("结果", c, format!("≥ {} 算通过", number_text(p)))),
        (None, Some(c), None) => out.push(row("结果", c, "大于 0 算通过".into())),
        (None, None, _) => {}
    }
    if let Some(c) = &f.exit_status {
        let note = match statuses {
            [] => String::new(),
            [(s, _)] => format!("{s} → {}", crate::tasks::ending(s)),
            [(s, _), ..] => format!("{s} → {} …", crate::tasks::ending(s)),
        };
        out.push(row("结束方式", c, note));
    }
    if let (Some(_), Some(c)) = (f.resolved.as_deref(), reward) {
        out.push(row("奖励", c, String::new()));
    }
    if let Some(c) = &f.train_step
        && samples.iter().any(|s| s.train_step.is_some())
    {
        out.push(row("训练步", c, String::new()));
    }
    out
}

fn repos_of(tasks: &[TaskSamples]) -> Vec<Repo> {
    if tasks.is_empty() || !tasks.iter().all(|t| t.task.contains("__")) {
        return Vec::new();
    }
    let mut by: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for t in tasks {
        let repo = t.task.split("__").next().unwrap_or_default().to_string();
        let e = by.entry(repo).or_default();
        e.0 += t.passed();
        e.1 += t.evaluated() - t.passed();
    }
    let mut out: Vec<Repo> = by
        .into_iter()
        .filter(|(_, (p, f))| p + f > 0)
        .map(|(name, (passed, failed))| Repo { name, passed, failed, rate: percent(passed, passed + failed) })
        .collect();
    let rate = |r: &Repo| r.passed as f64 / (r.passed + r.failed) as f64;
    out.sort_by(|a, b| rate(b).total_cmp(&rate(a)).then((b.passed + b.failed).cmp(&(a.passed + a.failed))));
    out
}

/// Where its rows came from: "本机文件 ~/data/swe-mini.jsonl", "HuggingFace 下载", and their size.
fn source_text(data: &Path, l: &crate::datasets::Listed, home: Option<&Path>) -> Vec<String> {
    let Some(first) = l.sources.first().map(std::path::PathBuf::from) else { return Vec::new() };
    let shown = match home.and_then(|h| first.strip_prefix(h).ok()) {
        Some(rel) => format!("~/{}", rel.display()),
        None => first.display().to_string(),
    };
    let mut out = vec![if first.starts_with(data.join("downloads")) {
        "HuggingFace 下载".to_string()
    } else if l.sources.len() > 1 {
        format!("本机文件 {shown} 等 {} 个", l.sources.len())
    } else {
        format!("本机文件 {shown}")
    }];
    let bytes: u64 = l.sources.iter().filter_map(|s| std::fs::metadata(s).ok()).map(|m| m.len()).sum();
    if bytes > 0 {
        out.push(crate::remote::size_text(bytes));
    }
    out
}

/// The dataset called `name` in full.
pub fn page(data: &Path, name: &str, config: Option<&Path>, home: Option<&Path>, now: i64, tz: i32) -> Result<Page> {
    let listed = crate::datasets::listed(data)
        .into_iter()
        .find(|l| l.name == name)
        .ok_or_else(|| anyhow::anyhow!("没有叫 {name} 的数据集"))?;
    let store = crate::index::open_store_reader(data)?;
    let q = Query::open(&store)?;
    let mine = samples(&q, Some(name))?;
    let statuses = q.table(&format!(
        "SELECT exit_status, count(*) FROM trajectories WHERE harness = 'dataset' AND dataset = {}
           AND exit_status IS NOT NULL GROUP BY 1 ORDER BY 2 DESC, 1",
        quote(name)
    ))?;
    let statuses: Vec<(String, usize)> = statuses
        .rows
        .iter()
        .map(|r| (r[0].clone().unwrap_or_default(), r[1].as_deref().and_then(|v| v.parse().ok()).unwrap_or(0)))
        .collect();
    let judges = judges_on(data, &mine);
    let m = mapping_used(data, &listed, config);
    let imported = imported_at(data, name);
    let (card, tasks) = card(&listed, &mine, judges.len(), m.as_ref(), imported, now, tz);
    let mut meta = vec![format!("{} 的格式", listed.preset)];
    let source = source_text(data, &listed, home);
    meta.extend(source.first().cloned());
    if let Some(at) = imported {
        meta.push(format!("{}导入", day_text(at, now, tz)));
    }
    meta.extend(source.get(1).cloned());
    Ok(Page {
        meta: meta.join(" · "),
        steps: step_bins(&mine),
        endings: endings_of(&mine),
        format_by: format!("按 {} 读", listed.preset),
        format: m.as_ref().map(|m| format_rows(m, &mine, &statuses)).unwrap_or_default(),
        judges: judges.iter().map(|(j, n)| judge_line(j, *n, card.samples)).collect(),
        repos: repos_of(&tasks),
        card,
    })
}

/// What the first Delete asks: "再按一次 Delete 移除 swe-mini（只删索引里的，~/data/swe-mini.jsonl 不动）".
pub fn remove_question(data: &Path, name: &str, home: Option<&Path>, key: &str) -> String {
    let files = crate::datasets::listed(data)
        .into_iter()
        .find(|l| l.name == name)
        .map(|l| source_text(data, &l, home))
        .and_then(|s| s.first().cloned())
        .map(|s| s.trim_start_matches("本机文件 ").to_string());
    match files {
        Some(f) => format!("再按一次 {key} 移除 {name}（只删索引里的，{f} 不动）"),
        None => format!("再按一次 {key} 移除 {name}（只删索引里的）"),
    }
}

/// 改映射 for an imported dataset: the files it came from and the mapping it was read with
/// (the endings counted as the environment's problem added back); or why not.
pub fn mapping_for(
    data: &Path,
    name: &str,
    config: Option<&Path>,
) -> Result<(Vec<std::path::PathBuf>, tscope_adapters::hf::Mapping), String> {
    let l =
        crate::datasets::listed(data).into_iter().find(|l| l.name == name).ok_or(format!("没有叫 {name} 的数据集"))?;
    let mut m = mapping_used(data, &l, config).ok_or(format!("找不到 {} 这个映射", l.preset))?;
    for e in &l.infra {
        if !m.fields.infra.contains(e) {
            m.fields.infra.push(e.clone());
        }
    }
    let files: Vec<std::path::PathBuf> = l.sources.iter().map(std::path::PathBuf::from).collect();
    if files.is_empty() || files.iter().any(|f| !f.exists()) {
        return Err(format!("{name} 原来的文件不在了，改不了映射"));
    }
    Ok((files, m))
}

/// The cards and a page as text (`tscope dataset show`), for scripts and snapshots.
pub fn dump(cards: &[Card], page: Option<&Page>) -> String {
    let mut out = String::new();
    for c in cards {
        let kinds: Vec<String> = c.kinds.iter().filter(|k| k.n > 0).map(|k| format!("{} {}", k.name, k.n)).collect();
        out += &format!("{}  {} 采样通过  {}\n  {}\n  {}\n", c.name, c.rate, kinds.join(" · "), c.sub, c.about);
    }
    let Some(p) = page else { return out };
    out += &format!("\n{}\n{}\n", p.card.name, p.meta);
    if let Some(b) = &p.steps {
        out += &format!("走了几步（每格 {} 步）：{}\n", b.width, b.note);
        let bins: Vec<String> = b.bins.iter().map(|(p, f)| format!("{p}/{f}")).collect();
        out += &format!("  通过/没通过：{}\n", bins.join(" "));
    }
    if !p.endings.is_empty() {
        let e: Vec<String> = p.endings.iter().map(|e| format!("{} {}", e.name, e.n)).collect();
        out += &format!("怎么结束的：{}\n", e.join(" · "));
    }
    out += &format!("认出来的格式：{}\n", p.format_by);
    for r in &p.format {
        out += &format!("  {}  {}  {}\n", r.what, r.column, r.note);
    }
    for j in &p.judges {
        out += &format!("判定列 {}：{}  {}\n", j.name, j.trial, j.run);
    }
    if !p.repos.is_empty() {
        let r: Vec<String> = p.repos.iter().map(|r| format!("{} {}", r.name, r.rate)).collect();
        out += &format!("按仓库：{}\n", r.join(" · "));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(task: &str, row: u64, outcome: Option<&str>, steps: u32) -> Sample {
        Sample {
            dataset: "d".into(),
            task: task.into(),
            traj_id: row,
            path: String::new(),
            row,
            sample: 0,
            steps,
            outcome: outcome.map(str::to_string),
            ending: None,
            reward: None,
            train_step: None,
            glyphs: String::new(),
        }
    }

    #[test]
    fn kinds_follow_the_task_table() {
        assert_eq!(kind_of(&[s("a", 0, Some("pass"), 3), s("a", 1, Some("fail"), 3)]), Verdict::Mixed);
        assert_eq!(kind_of(&[s("a", 0, Some("pass"), 3)]), Verdict::AllPassed);
        assert_eq!(kind_of(&[s("a", 0, Some("fail"), 3), s("a", 1, Some("infra"), 3)]), Verdict::AllFailed);
        assert_eq!(kind_of(&[s("a", 0, Some("infra"), 3), s("a", 1, None, 3)]), Verdict::Infra);
        assert_eq!(kind_of(&[s("a", 0, None, 3)]), Verdict::NotEvaluated);
    }

    #[test]
    fn places_and_parts() {
        assert_eq!(place("swe-mini#12"), (12, 0));
        assert_eq!(place("cc#40#3"), (40, 3));
        assert_eq!(
            parts_text("reward_dict.file_reward + reward_dict.module_reward + reward_dict.entity_reward"),
            "文件 + 模块 + 实体"
        );
        assert_eq!(percent(182, 445), "41%");
        assert_eq!(percent(0, 0), "—");
    }

    #[test]
    fn steps_are_binned_and_repos_ranked() {
        let all = vec![
            s("flask__a", 0, Some("pass"), 4),
            s("flask__a", 1, Some("fail"), 31),
            s("rich__b", 2, Some("fail"), 9),
            s("rich__b", 3, None, 50),
        ];
        let b = step_bins(&all).expect("steps");
        assert_eq!(b.width, 3);
        assert_eq!(b.bins.len(), 11);
        assert_eq!((b.bins[1], b.bins[3], b.bins[10]), ((1, 0), (0, 1), (0, 1)));
        assert_eq!(b.ticks[1], (3, "9".to_string()));
        assert!(b.note.contains("（平均 4 步）") && b.note.contains("（平均 20 步）"), "{}", b.note);
        let repos = repos_of(&by_task(all));
        assert_eq!(
            repos.iter().map(|r| (r.name.as_str(), r.rate.as_str())).collect::<Vec<_>>(),
            [("flask", "50%"), ("rich", "0%")]
        );
        assert!(repos_of(&by_task(vec![s("plain", 0, Some("pass"), 1)])).is_empty());
    }
}
