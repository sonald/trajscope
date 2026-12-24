//! 判定列 (05 M5-7, 01 LLM-6, 创新 9 和 10; board Data-judge): a yes-or-no question put to
//! many trajectories. Three steps, as on the board:
//!
//! 1. 问题: a judge is a question and the two whole-trajectory label codes that mean "是" and
//!    "否" to people ([`new`]).
//! 2. 试跑: the trajectories people labelled with those codes are asked; the answers are put
//!    next to the labels ([`tscope_analysis::judge::calibrate`]).
//! 3. 对全部运行: only when the trial passed for this model and prompt version.
//!
//! Both runs are a send: [`plan`] says how many, how big, to whom and for how much at most;
//! nothing goes out until the person says so, whatever "发送前先给我看" is set to. [`run`]
//! keeps each answer as it comes, so a run stopped halfway goes on from there (and the cache
//! answers what was already asked).

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail};
use serde::Serialize;
use tscope_analysis::judge::{self as aj, Bar, Calibration, PROMPT_VERSION, Verdict};
use tscope_analysis::llm::{self, Cache, Failed, Http, Provider};
use tscope_store::judges::{Calibrated, Judge, Judges};
use tscope_store::labels::Labels;

use crate::llm::{Keys, Settings};

/// Room for one answer: a verdict and a sentence or two, and the model's thinking, which
/// counts against it (it cannot be turned off on every model).
const MAX_OUTPUT: u64 = 4096;

/// This many answers cut off in a row stop a run: the room is too small for this model, and
/// the rest would be paid for and come back 没判定 too.
const CUT_OFF_STOP: usize = 3;

/// The provider as a judge uses it: short answers.
pub fn provider(s: &Settings) -> Provider {
    Provider { max_output: MAX_OUTPUT, ..s.provider.clone() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    /// On the trajectories people labelled.
    Trial,
    /// On every trajectory a query picks.
    All,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub traj: u64,
    pub path: String,
    /// What people said, for the trial.
    pub human: Option<bool>,
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Make a judge. Its question cannot change later (a new question is a new judge).
pub fn new(data: &Path, name: &str, question: &str, yes_code: &str, no_code: &str) -> Result<Judge> {
    if name.trim().is_empty() || question.trim().is_empty() {
        bail!("判定列要有名字和问题");
    }
    if yes_code == no_code {
        bail!("“是”和“否”要用两个不同的标注");
    }
    let codes = Labels::read(data)?.codebook()?;
    for c in [yes_code, no_code] {
        if !codes.iter().any(|x| x.code == c) {
            bail!("编码本里没有 {c}（tscope labels codebook 看有哪些）");
        }
    }
    let j = Judge {
        name: name.trim().into(),
        question: question.trim().into(),
        yes_code: yes_code.into(),
        no_code: no_code.into(),
        at: now(),
        calibration: None,
    };
    Judges::open(data)?.add(&j)?;
    Ok(j)
}

pub fn get(data: &Path, name: &str) -> Result<Judge> {
    Judges::read(data)?.get(name)?.with_context(|| format!("没有叫 {name} 的判定列（tscope judge list 看有哪些）"))
}

/// The calibration set: trajectories with exactly one of the judge's two codes on the whole
/// trajectory (one with both is left out: people did not agree).
pub fn trial_targets(data: &Path, j: &Judge) -> Result<Vec<Target>> {
    // Where the file is now (the label keeps where it was when labelled).
    let now_at: HashMap<u64, String> = match crate::index::open_store_reader(data) {
        Ok(store) => store.all_trajectories()?.into_iter().map(|t| (t.traj_id, t.path)).collect(),
        Err(_) => HashMap::new(),
    };
    labelled(data, j, &now_at)
}

/// The calibration set, with paths from `now_at` where it has them.
fn labelled(data: &Path, j: &Judge, now_at: &HashMap<u64, String>) -> Result<Vec<Target>> {
    let mut by: HashMap<u64, (String, bool, bool)> = HashMap::new();
    for l in Labels::read(data)?.list(None)?.into_iter().filter(|l| l.seq.is_none()) {
        let e = by.entry(l.traj).or_insert((l.path.clone(), false, false));
        if l.code == j.yes_code {
            e.1 = true;
        } else if l.code == j.no_code {
            e.2 = true;
        }
    }
    let mut out: Vec<Target> = by
        .into_iter()
        .filter(|(_, (_, y, n))| y != n)
        .map(|(traj, (path, y, _))| Target { traj, path: now_at.get(&traj).cloned().unwrap_or(path), human: Some(y) })
        .collect();
    out.sort_by_key(|t| t.traj);
    Ok(out)
}

/// Whole-trajectory labels with the judge's two codes: (said 是, said 否) by trajectory; one
/// with both is left out (people did not agree).
fn said_by_people(j: &Judge, labels: &[tscope_store::labels::Label]) -> HashMap<u64, (bool, bool)> {
    let mut said: HashMap<u64, (bool, bool)> = HashMap::new();
    for l in labels.iter().filter(|l| l.seq.is_none()) {
        let e = said.entry(l.traj).or_default();
        e.0 |= l.code == j.yes_code;
        e.1 |= l.code == j.no_code;
    }
    said.retain(|_, (y, n)| y != n);
    said
}

/// What a column is about: the dataset most of what people labelled for it, and it answered,
/// is from; None: local sessions.
fn scope_of(
    said: &HashMap<u64, (bool, bool)>,
    verdicts: &[tscope_store::judges::Verdict],
    info: &HashMap<u64, Info>,
) -> Option<String> {
    let mut count: HashMap<Option<&str>, usize> = HashMap::new();
    for t in said.keys().chain(verdicts.iter().map(|v| &v.traj)) {
        if let Some(i) = info.get(t) {
            *count.entry(i.dataset.as_deref()).or_default() += 1;
        }
    }
    count.into_iter().max_by_key(|(d, n)| (*n, d.is_some())).and_then(|(d, _)| d.map(String::from))
}

/// What 对全部运行 asks when nothing else is said (12-24 4a, as on the page): every top-level
/// trajectory of the column's dataset, or every local session when it is about sessions. The
/// scope's name comes first (None: local sessions).
pub fn column_targets(data: &Path, j: &Judge) -> Result<(Option<String>, Vec<Target>)> {
    let info = infos(crate::index::open_store_reader(data)?.all_trajectories()?);
    let labels = Labels::read(data)?.list(None)?;
    let verdicts = Judges::read(data)?.verdicts(&j.name)?;
    let scope = scope_of(&said_by_people(j, &labels), &verdicts, &info);
    let mut out: Vec<Target> = info
        .iter()
        .filter(|(_, i)| i.top && i.dataset == scope)
        .map(|(t, i)| Target { traj: *t, path: i.path.clone(), human: None })
        .collect();
    out.sort_by_key(|t| t.traj);
    Ok((scope, out))
}

/// The query for 对全部运行 over everything (`tscope judge run --all`): every session and every
/// dataset's samples (not subagents).
pub const ALL: &str = "| where parent_traj_id == null | sort traj_id | select traj_id, path";

/// The trajectories `tql` picks (it must give `traj_id` and `path`).
pub fn all_targets(data: &Path, tql: &str, limit: Option<usize>) -> Result<Vec<Target>> {
    let store = crate::index::open_store_reader(data)?;
    let q = tscope_query::Query::open(&store)?;
    let t = q.tql(tql, now())?;
    let col = |name: &str| t.columns.iter().position(|c| c == name);
    let (id, p) = (col("traj_id"), col("path"));
    let (Some(id), Some(p)) = (id, p) else {
        bail!("查询结果里要有 traj_id 和 path 两列（比如 | select traj_id, path）")
    };
    Ok(t.rows
        .iter()
        .filter_map(|r| {
            Some(Target { traj: r[id].as_ref()?.parse().ok()?, path: r[p].clone().unwrap_or_default(), human: None })
        })
        .take(limit.unwrap_or(usize::MAX))
        .collect())
}

/// What a run would send, shown before anything is (01 LLM-3).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BatchPlan {
    pub judge: String,
    pub purpose: Purpose,
    pub targets: usize,
    /// Answered already (kept, or in the cache): not sent again.
    pub done: usize,
    /// Too big for one request, or the file cannot be read: 没判定 without sending.
    pub skipped: usize,
    pub requests: usize,
    pub tokens: u64,
    pub cost_max: Option<f64>,
    pub host: String,
    pub model: String,
}

impl BatchPlan {
    /// "对 40 条试跑：发 38 次请求，约 120,000 token，最多 $1.20" and the like.
    pub fn size(&self) -> String {
        let cost = self.cost_max.map_or("价格未知".to_string(), |c| format!("最多 ${c:.2}"));
        format!("约 {} token · {} 次请求 · {cost}", llm::thousands(self.tokens), self.requests)
    }

    pub fn to(&self) -> String {
        format!("{} · {}", self.host, self.model)
    }

    pub fn summary(&self) -> String {
        let what = match self.purpose {
            Purpose::Trial => "在人工标过的",
            Purpose::All => "对",
        };
        let mut s = format!("{what} {} 条上运行：{}，发给 {}", self.targets, self.size(), self.to());
        if self.done > 0 {
            s += &format!("；{} 条已经有回答，不再发", self.done);
        }
        if self.skipped > 0 {
            s += &format!("；{} 条太大或读不了，记为没判定", self.skipped);
        }
        s
    }
}

/// Why a run cannot start, before anything is sent: a trial without enough labels, a full run
/// that no passed trial vouches for.
pub fn may_run(j: &Judge, purpose: Purpose, model: &str, targets: &[Target]) -> Result<()> {
    match purpose {
        Purpose::Trial => {
            let bar = Bar::default();
            let yes = targets.iter().filter(|t| t.human == Some(true)).count();
            let no = targets.iter().filter(|t| t.human == Some(false)).count();
            if yes < bar.min_each || no < bar.min_each {
                bail!(
                    "人工标的“是”（{}）{yes} 条、“否”（{}）{no} 条，各要至少 {} 条才能试跑；先去标注",
                    j.yes_code,
                    j.no_code,
                    bar.min_each
                );
            }
        }
        Purpose::All => match &j.calibration {
            Some(c) if c.passed && c.model == model && c.prompt_version == PROMPT_VERSION => {}
            Some(c) if c.passed => bail!("试跑过线的是 {}，现在的模型是 {model}：换了模型要重新试跑", c.model),
            Some(_) => bail!("试跑没过线，不能对全部运行（没过线的列只能看，不能进统计）"),
            None => bail!("还没试跑：先在人工标过的轨迹上试跑，过线才能对全部运行"),
        },
    }
    Ok(())
}

/// Count what a run would send. Reads every trajectory; sends nothing.
pub fn plan(settings: &Settings, data: &Path, j: &Judge, purpose: Purpose, targets: &[Target]) -> Result<BatchPlan> {
    let p = provider(settings);
    may_run(j, purpose, &p.model, targets)?;
    let judges = Judges::read(data)?;
    let cache = Cache::open(&crate::llm::cache_path(data))?;
    let job = aj::job(&j.question);
    let mut out = BatchPlan {
        judge: j.name.clone(),
        purpose,
        targets: targets.len(),
        done: 0,
        skipped: 0,
        requests: 0,
        tokens: 0,
        cost_max: Some(0.0),
        host: String::new(),
        model: p.model.clone(),
    };
    out.host = llm::plan(&p, &job, &[]).manifest.host().to_string();
    for t in targets {
        if kept(&judges, j, t, &p.model)? {
            out.done += 1;
            continue;
        }
        let Ok(tr) = crate::open(Path::new(&t.path)) else {
            out.skipped += 1;
            continue;
        };
        let pieces = crate::llm::pieces(&tr);
        if llm::lookup(&p, &job, &pieces, &cache).is_some() {
            out.done += 1;
            continue;
        }
        let m = llm::plan(&p, &job, &pieces).manifest;
        if !m.too_big.is_empty() {
            out.skipped += 1;
            continue;
        }
        out.requests += m.chunks.len() + usize::from(m.combine);
        out.tokens += m.tokens_in;
        out.cost_max = out.cost_max.zip(m.cost_max).map(|(a, b)| a + b);
    }
    Ok(out)
}

/// An answer (not 没判定) is kept for this trajectory, model and prompt.
fn kept(judges: &Judges, j: &Judge, t: &Target, model: &str) -> Result<bool> {
    Ok(judges.verdict(&j.name, t.traj, model, PROMPT_VERSION)?.is_some_and(|v| v.verdict != Verdict::Undecided.code()))
}

/// How a run went.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BatchDone {
    pub judge: String,
    pub purpose: Purpose,
    pub targets: usize,
    pub answered: usize,
    pub undecided: usize,
    /// Sent this time (the rest were kept or cached).
    pub sent: usize,
    pub cost: f64,
    /// Stopped before the end: the reason; running again goes on from there.
    pub stopped: Option<String>,
    /// After a trial.
    pub calibration: Option<Calibration>,
}

/// Run it: each trajectory's answer is kept as it comes. `progress(done, total)` after each;
/// `stop` ends it after the current one. A failure of the service (not a refusal, not one
/// trajectory too big) stops the run: the next one goes on where it stopped. After a trial
/// the calibration is kept with the judge.
#[allow(clippy::too_many_arguments)]
pub fn run(
    http: &dyn Http,
    keys: &dyn Keys,
    settings: &Settings,
    data: &Path,
    j: &Judge,
    purpose: Purpose,
    targets: &[Target],
    progress: &dyn Fn(usize, usize),
    stop: &AtomicBool,
) -> Result<BatchDone> {
    let p = provider(settings);
    may_run(j, purpose, &p.model, targets)?;
    let key = crate::llm::key(settings, keys)?;
    let judges = Judges::open(data)?;
    let mut cache = Cache::open(&crate::llm::cache_path(data))?;
    let job = aj::job(&j.question);
    let mut out = BatchDone {
        judge: j.name.clone(),
        purpose,
        targets: targets.len(),
        answered: 0,
        undecided: 0,
        sent: 0,
        cost: 0.0,
        stopped: None,
        calibration: None,
    };
    let mut cut_off = 0;
    for (i, t) in targets.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            out.stopped = Some(format!("停在第 {} 条，再运行会接着做", i + 1));
            break;
        }
        if kept(&judges, j, t, &p.model)? {
            out.answered += 1;
            progress(i + 1, targets.len());
            continue;
        }
        let (verdict, seqs, why, cost, failed) = match crate::open(Path::new(&t.path)) {
            Err(e) => (Verdict::Undecided, Vec::new(), format!("读不了文件：{e}"), None, None),
            Ok(tr) => {
                let pieces = crate::llm::pieces(&tr);
                let m = llm::plan(&p, &job, &pieces).manifest;
                if let Some((turn, round, n)) = m.too_big.first() {
                    let why = format!("第 {turn} 回合第 {round} 轮约 {n} token，一次请求放不下；没有发送");
                    (Verdict::Undecided, Vec::new(), why, None, None)
                } else {
                    match llm::ask(http, &p, &key, &mut cache, &job, &pieces, now()) {
                        Ok(a) => {
                            cut_off = 0;
                            if !a.cached {
                                out.sent += 1;
                                out.cost += a.cost.unwrap_or(0.0);
                                let (i, o) = (a.usage.input, a.usage.output);
                                crate::spend::record(data, crate::spend::Feature::Judge, i, o, a.cost, now());
                            }
                            if p.fallbacks && a.model != p.model {
                                // Answered by a fallback model: not what the calibration is for.
                                let why = format!("由备用模型 {} 回答，不算", a.model);
                                (Verdict::Undecided, Vec::new(), why, a.cost, None)
                            } else {
                                let (v, s, w) = aj::verdict_of(&a);
                                (v, s, w, a.cost, None)
                            }
                        }
                        Err(e) => {
                            let failed = e.downcast_ref::<Failed>();
                            let refused = matches!(failed, Some(Failed::Refused(_) | Failed::CutOff));
                            cut_off = if matches!(failed, Some(Failed::CutOff)) { cut_off + 1 } else { 0 };
                            let msg = format!("{e:#}");
                            let stop = if !refused {
                                Some(msg.clone())
                            } else if cut_off >= CUT_OFF_STOP {
                                Some(format!("连着 {cut_off} 条回答都被截断（{msg}）"))
                            } else {
                                None
                            };
                            (Verdict::Undecided, Vec::new(), msg, None, stop)
                        }
                    }
                }
            }
        };
        judges.put(&tscope_store::judges::Verdict {
            judge: j.name.clone(),
            traj: t.traj,
            path: t.path.clone(),
            verdict: verdict.code().into(),
            seqs,
            why,
            model: p.model.clone(),
            prompt_version: PROMPT_VERSION.into(),
            cost,
            at: now(),
        })?;
        if verdict == Verdict::Undecided {
            out.undecided += 1;
        } else {
            out.answered += 1;
        }
        progress(i + 1, targets.len());
        if let Some(msg) = failed {
            out.stopped = Some(format!("第 {} 条请求失败，停在这里（再运行会接着做）：{msg}", i + 1));
            break;
        }
    }
    if purpose == Purpose::Trial && out.stopped.is_none() {
        let c = calibrate(&judges, j, &p.model, targets)?;
        judges.set_calibration(
            &j.name,
            &Calibrated {
                model: c.model.clone(),
                prompt_version: c.prompt_version.clone(),
                passed: c.passed,
                detail: serde_json::to_string(&c)?,
                at: now(),
            },
        )?;
        out.calibration = Some(c);
    }
    judges.snapshot()?;
    Ok(out)
}

/// The trial's answers next to people's labels. One not answered counts against it.
pub fn calibrate(judges: &Judges, j: &Judge, model: &str, targets: &[Target]) -> Result<Calibration> {
    let mut pairs = Vec::new();
    for t in targets {
        let Some(human) = t.human else { continue };
        let v = judges
            .verdict(&j.name, t.traj, model, PROMPT_VERSION)?
            .and_then(|v| Verdict::from_code(&v.verdict))
            .unwrap_or(Verdict::Undecided);
        pairs.push((human, v));
    }
    Ok(aj::calibrate(&pairs, &Bar::default(), model, PROMPT_VERSION))
}

/// The calibration kept with a judge, read back.
pub fn calibration(j: &Judge) -> Option<Calibration> {
    j.calibration.as_ref().and_then(|c| serde_json::from_str(&c.detail).ok())
}

/// One row of a judge's table: the trajectory, people's label, the answer, agreement.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub traj: u64,
    pub path: String,
    pub human: Option<bool>,
    /// 是 / 否 / 说不清 / 没判定, or empty when not asked yet.
    pub answer: String,
    pub seqs: Vec<u32>,
    pub why: String,
    /// Some when people labelled it and it was answered: whether they agree.
    pub agree: Option<bool>,
}

/// The trial set with its answers by `model` (the board's 试跑的 N 条 table).
pub fn trial_rows(data: &Path, j: &Judge, model: &str) -> Result<Vec<Row>> {
    rows_for(&Judges::read(data)?, j, model, trial_targets(data, j)?)
}

fn rows_for(judges: &Judges, j: &Judge, model: &str, targets: Vec<Target>) -> Result<Vec<Row>> {
    let mut out = Vec::new();
    for t in targets {
        let v = judges.verdict(&j.name, t.traj, model, PROMPT_VERSION)?;
        let verdict = v.as_ref().and_then(|v| Verdict::from_code(&v.verdict));
        let agree = match (t.human, verdict) {
            (Some(h), Some(Verdict::Yes)) => Some(h),
            (Some(h), Some(Verdict::No)) => Some(!h),
            (Some(_), Some(_)) => Some(false),
            _ => None,
        };
        out.push(Row {
            traj: t.traj,
            path: t.path,
            human: t.human,
            answer: verdict.map_or(String::new(), |v| v.text().into()),
            seqs: v.as_ref().map_or(Vec::new(), |v| v.seqs.clone()),
            why: v.map_or(String::new(), |v| v.why),
            agree,
        });
    }
    Ok(out)
}

/// For the terminal: a judge, its trial and what is kept.
pub fn dump(data: &Path, j: &Judge) -> Result<String> {
    let mut s = format!("{}：{}\n  “是”= 标注 {}，“否”= 标注 {}\n", j.name, j.question, j.yes_code, j.no_code);
    match calibration(j) {
        None => s += "  还没试跑\n",
        Some(c) => {
            let f = |x: Option<f64>| x.map_or("算不出".to_string(), |x| format!("{x:.2}"));
            s += &format!(
                "  试跑（{} · {}）：一致 {} / {}，判“是”的准确率 {}（要 ≥ {:.2}），“是”的召回率 {}（要 ≥ {:.2}），说不清 {}，没判定 {}\n  {}\n",
                c.model,
                c.prompt_version,
                c.agree,
                c.n,
                f(c.precision),
                c.bar.precision,
                f(c.recall),
                c.bar.recall,
                c.unsure,
                c.undecided,
                c.why
            );
        }
    }
    let all = Judges::read(data)?.verdicts(&j.name)?;
    let count = |v: Verdict| all.iter().filter(|x| x.verdict == v.code()).count();
    s += &format!(
        "  已有回答 {} 条：是 {}，否 {}，说不清 {}，没判定 {}\n",
        all.len(),
        count(Verdict::Yes),
        count(Verdict::No),
        count(Verdict::Unsure),
        count(Verdict::Undecided)
    );
    Ok(s)
}

// ---- The 判定列 page (both front ends) -------------------------------------------------

/// How far a run is: shown while it goes.
#[derive(Default, Debug)]
pub struct Progress {
    pub done: std::sync::atomic::AtomicUsize,
    pub total: std::sync::atomic::AtomicUsize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkKind {
    /// Count what would be sent (reads the trajectories; sends nothing).
    Plan,
    /// Send.
    Run,
}

/// What the page hands the front end to run off the key path.
pub struct JudgeWork {
    pub id: u64,
    pub kind: WorkKind,
    settings: Settings,
    data: std::path::PathBuf,
    judge: Judge,
    purpose: Purpose,
    targets: Vec<Target>,
    progress: std::sync::Arc<Progress>,
    stop: std::sync::Arc<AtomicBool>,
}

pub enum Outcome {
    Planned(BatchPlan, Vec<Target>),
    Ran(BatchDone),
}

pub struct JudgeDone {
    pub id: u64,
    pub result: std::result::Result<Outcome, String>,
}

impl JudgeWork {
    /// Run it (blocking: a full run takes as long as its requests). The key is read here.
    pub fn run(self, http: &dyn Http, keys: &dyn Keys) -> JudgeDone {
        let result = (|| -> Result<Outcome> {
            match self.kind {
                WorkKind::Plan => {
                    // A run on all asks what the page picked (the judge's dataset), else every session.
                    let targets = match self.purpose {
                        Purpose::Trial => trial_targets(&self.data, &self.judge)?,
                        Purpose::All if !self.targets.is_empty() => self.targets.clone(),
                        Purpose::All => all_targets(&self.data, ALL, None)?,
                    };
                    let p = plan(&self.settings, &self.data, &self.judge, self.purpose, &targets)?;
                    Ok(Outcome::Planned(p, targets))
                }
                WorkKind::Run => {
                    let pr = self.progress.clone();
                    pr.total.store(self.targets.len(), Ordering::Relaxed);
                    let d = run(
                        http,
                        keys,
                        &self.settings,
                        &self.data,
                        &self.judge,
                        self.purpose,
                        &self.targets,
                        &|a, _| pr.done.store(a, Ordering::Relaxed),
                        &self.stop,
                    )?;
                    Ok(Outcome::Ran(d))
                }
            }
        })();
        JudgeDone { id: self.id, result: result.map_err(|e| format!("{e:#}")) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tab {
    Disagree,
    Trial,
    All,
}

impl Tab {
    pub const TABS: [Tab; 3] = [Tab::Disagree, Tab::Trial, Tab::All];
}

/// Where j/k go: the judges on the left, or the list under the open one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Focus {
    Judges,
    Rows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Idle,
    Planning,
    /// The send box: [`JudgePage::plan`] is what goes.
    Confirm,
    Running,
    /// Writing a new judge: its question, then the labels that mean 是 and 否 (or changing
    /// the open one's question).
    New,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NewStep {
    Question,
    Yes,
    No,
}

/// A judge being written on the page.
#[derive(Clone, Debug)]
pub struct NewJudge {
    pub step: NewStep,
    pub draft: String,
    /// The codebook, to choose from.
    pub codes: Vec<tscope_store::labels::Code>,
    pub pick: usize,
    pub yes: Option<String>,
    /// 改问题: the judge whose question this is (only the question is asked).
    pub editing: Option<String>,
    /// How many trajectories carry each code on the whole trajectory (标过 N 条).
    pub counts: HashMap<String, usize>,
}

/// Whole-trajectory labels by code: how many trajectories carry each.
fn whole_counts(data: &Path) -> HashMap<String, usize> {
    let mut seen: std::collections::HashSet<(String, u64)> = std::collections::HashSet::new();
    let mut out: HashMap<String, usize> = HashMap::new();
    for l in Labels::read(data).and_then(|l| l.list(None)).unwrap_or_default() {
        if l.seq.is_none() && seen.insert((l.code.clone(), l.traj)) {
            *out.entry(l.code).or_default() += 1;
        }
    }
    out
}

/// A short name from a question: up to its first stop, at most 12 characters, not one
/// already taken.
pub fn name_for(question: &str, taken: &[String]) -> String {
    let head: String = question.trim().chars().take_while(|c| !"？?，,。.：:；;！!".contains(*c)).take(12).collect();
    let head = head.trim();
    let base = if head.is_empty() { "判定".to_string() } else { head.to_string() };
    let mut name = base.clone();
    let mut n = 2;
    while taken.contains(&name) {
        name = format!("{base}{n}");
        n += 1;
    }
    name
}

/// A judge's new question: what it answered so far answered another question, so the trial
/// and the answers go (the snapshot follows). How many answers went.
pub fn edit_question(data: &Path, name: &str, question: &str) -> Result<usize> {
    let question = question.trim();
    if question.is_empty() {
        bail!("问题不能是空的");
    }
    Judges::open(data)?.set_question(name, question)
}

/// A trajectory as the page names it: a dataset's sample by its task and number, a session by
/// its title and project.
#[derive(Clone, Debug, Default)]
struct Info {
    title: String,
    sub: String,
    dataset: Option<String>,
    path: String,
    /// Not a subagent's or a thread's: one a run on all asks.
    top: bool,
}

/// Where a judge is used and how far it got (read with the judges, not per frame).
#[derive(Clone, Debug, Default)]
struct Line {
    /// The dataset most of what it was labelled or answered on is from; None: local sessions.
    scope: Option<String>,
    /// What 对全部运行 would ask.
    total: usize,
    /// Of those, answered by the model shown (not 没判定).
    answered: usize,
    /// Of those, not in the trial (people did not label them): 0 until a run on all.
    beyond: usize,
    last_at: Option<i64>,
    /// People's labels for it: 是, 否.
    yes: usize,
    no: usize,
}

/// What a plan made when the judge was opened: what Enter would send, shown before it is.
#[derive(Clone, Debug)]
struct Estimate {
    judge: String,
    purpose: Purpose,
    result: std::result::Result<(BatchPlan, Vec<Target>), String>,
}

/// The 判定列 page: the judges on the left with where each got, the open one on the right:
/// its question, the three steps, the trial against people's labels, what the next step sends
/// (planned as the judge opens, so the size is there before Enter), and the answers that
/// disagree with people, each opening the step it cites.
pub struct JudgePage {
    data: std::path::PathBuf,
    /// When the LLM features are on and a key is set.
    settings: Option<Settings>,
    tz: i32,
    now: i64,
    pub judges: Vec<Judge>,
    lines: Vec<Line>,
    pub at: usize,
    pub tab: Tab,
    pub focus: Focus,
    pub row: usize,
    pub stage: Stage,
    pub plan: Option<(BatchPlan, Vec<Target>)>,
    pub last: Option<BatchDone>,
    pub failed: Option<String>,
    pub new: Option<NewJudge>,
    awaited: Option<u64>,
    estimate: Option<Estimate>,
    /// A plan going on for the open judge: (work id, judge, purpose).
    estimating: Option<(u64, String, Purpose)>,
    work: Option<JudgeWork>,
    progress: std::sync::Arc<Progress>,
    stop: std::sync::Arc<AtomicBool>,
    info: HashMap<u64, Info>,
    /// What the open judge shows, read when it opens, changes or a run ends (not per frame).
    trial: Vec<Row>,
    answers: Vec<tscope_store::judges::Verdict>,
    /// "第 9 步" for a trajectory's cited record, where it was worked out.
    cites: HashMap<u64, String>,
    /// Enter on a row: the file and the record to show.
    open_req: Option<(String, Option<u32>)>,
    /// Trajectories with a label, counted when there is no column yet.
    labelled: usize,
}

/// 判定列 with no column yet.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Empty {
    /// What a column is, a sentence a line.
    pub lines: Vec<String>,
    /// "你标过 49 条轨迹 ✓"
    pub labelled: String,
    pub labelled_ok: bool,
    /// "模型功能：打开 ✓"
    pub model: String,
    pub model_on: bool,
    /// "试跑要先打开模型（设置 › 模型）", when it is off: a column can be written without it.
    pub off_hint: Option<String>,
}

impl JudgePage {
    /// The page at the judge `at`; clock times at `tz` minutes from UTC.
    pub fn open(data: &Path, settings: Option<Settings>, tz: i32, at: usize) -> JudgePage {
        let mut p = JudgePage {
            data: data.to_path_buf(),
            settings,
            tz,
            now: crate::home::now_ms(),
            judges: Vec::new(),
            lines: Vec::new(),
            at,
            tab: Tab::Disagree,
            focus: Focus::Judges,
            row: 0,
            stage: Stage::Idle,
            plan: None,
            last: None,
            failed: None,
            new: None,
            awaited: None,
            estimate: None,
            estimating: None,
            work: None,
            progress: Default::default(),
            stop: Default::default(),
            info: HashMap::new(),
            trial: Vec::new(),
            answers: Vec::new(),
            cites: HashMap::new(),
            open_req: None,
            labelled: 0,
        };
        p.reload();
        p
    }

    /// Read the judges, the trajectories' names and where each judge got (after a run, or
    /// when the page opens).
    pub fn reload(&mut self) {
        self.judges = Judges::read(&self.data).and_then(|j| j.list()).unwrap_or_default();
        self.at = self.at.min(self.judges.len().saturating_sub(1));
        self.info = crate::index::open_store_reader(&self.data)
            .and_then(|s| s.all_trajectories())
            .map(infos)
            .unwrap_or_default();
        self.lines = self.read_lines();
        self.labelled = if self.judges.is_empty() {
            let trajs: std::collections::HashSet<u64> = Labels::read(&self.data)
                .and_then(|l| l.list(None))
                .unwrap_or_default()
                .iter()
                .map(|l| l.traj)
                .collect();
            trajs.len()
        } else {
            0
        };
        self.estimate = None;
        self.refresh();
    }

    /// No column yet (design/v4 b3-states 判定列 · 一列都还没有): what a column is, and
    /// whether the two things it needs are there.
    pub fn empty(&self) -> Option<Empty> {
        if !self.judges.is_empty() || self.new.is_some() {
            return None;
        }
        let model_on = self.settings.is_some();
        Some(Empty {
            lines: [
                "一列是一个是非问题，比如“它有没有改测试文件来让测试通过”。",
                "模型对每条轨迹回答；先在你标过的轨迹上试跑，和你足够一致才对全部运行。",
                "结果会成为题目表里的一列，也能在查询里用（judged）。",
            ]
            .map(String::from)
            .to_vec(),
            labelled: if self.labelled > 0 {
                format!("你标过 {} 条轨迹 ✓", self.labelled)
            } else {
                "还没标过轨迹：试跑要和你标的比".into()
            },
            labelled_ok: self.labelled > 0,
            model: if model_on { "模型功能：打开 ✓".into() } else { "模型功能：没打开".into() },
            model_on,
            off_hint: (!model_on).then(|| OFF_HINT.into()),
        })
    }

    fn read_lines(&self) -> Vec<Line> {
        let Ok(db) = Judges::read(&self.data) else { return vec![Line::default(); self.judges.len()] };
        let labels: Vec<_> = Labels::read(&self.data)
            .and_then(|l| l.list(None))
            .unwrap_or_default()
            .into_iter()
            .filter(|l| l.seq.is_none())
            .collect();
        self.judges
            .iter()
            .map(|j| {
                let said = said_by_people(j, &labels);
                let verdicts = db.verdicts(&j.name).unwrap_or_default();
                let scope = scope_of(&said, &verdicts, &self.info);
                let inside = |t: &u64| self.info.get(t).is_some_and(|i| i.top && i.dataset == scope);
                let model = self.model_for(j);
                let mine: Vec<_> = verdicts
                    .iter()
                    .filter(|v| {
                        Some(&v.model) == model.as_ref()
                            && v.prompt_version == PROMPT_VERSION
                            && v.verdict != Verdict::Undecided.code()
                            && inside(&v.traj)
                    })
                    .collect();
                Line {
                    total: self.info.iter().filter(|(t, _)| inside(t)).count(),
                    beyond: mine.iter().filter(|v| !said.contains_key(&v.traj)).count(),
                    answered: mine.iter().map(|v| v.traj).collect::<std::collections::HashSet<_>>().len(),
                    last_at: mine.iter().map(|v| v.at).max(),
                    yes: said.values().filter(|s| s.0).count(),
                    no: said.values().filter(|s| s.1).count(),
                    scope,
                }
            })
            .collect()
    }

    /// Read the open judge's trial set and answers, and where the disagreeing ones point.
    fn refresh(&mut self) {
        (self.trial, self.answers) = (Vec::new(), Vec::new());
        self.cites.clear();
        let (Some(j), Some(model)) = (self.judge().cloned(), self.shown_model()) else {
            self.queue_estimate();
            return;
        };
        if let Ok(judges) = Judges::read(&self.data) {
            let now_at: HashMap<u64, String> = self.info.iter().map(|(k, v)| (*k, v.path.clone())).collect();
            let targets = labelled(&self.data, &j, &now_at).unwrap_or_default();
            self.trial = rows_for(&judges, &j, &model, targets).unwrap_or_default();
            self.answers = judges
                .verdicts(&j.name)
                .unwrap_or_default()
                .into_iter()
                .filter(|v| v.model == model && v.prompt_version == PROMPT_VERSION)
                .collect();
        }
        // Only the disagreeing ones are read for their step numbers: a few files, not all.
        for r in self.trial.iter().filter(|r| r.agree == Some(false)) {
            let Some(&seq) = r.seqs.first() else { continue };
            if let Ok(t) = crate::open(Path::new(&r.path)) {
                let steps = crate::group::step_lines(&t);
                if let Some(s) = steps.iter().rev().find(|s| s.seq <= seq) {
                    self.cites.insert(r.traj, format!("第 {} 步", s.n));
                }
            }
        }
        self.queue_estimate();
    }

    /// The model whose answers are shown: the one set now, else the one the trial was with.
    fn shown_model(&self) -> Option<String> {
        self.judge().and_then(|j| self.model_for(j))
    }

    fn model_for(&self, j: &Judge) -> Option<String> {
        self.model().or_else(|| j.calibration.as_ref().map(|c| c.model.clone()))
    }

    pub fn judge(&self) -> Option<&Judge> {
        self.judges.get(self.at)
    }

    fn line(&self) -> Line {
        self.lines.get(self.at).cloned().unwrap_or_default()
    }

    fn model(&self) -> Option<String> {
        self.settings.as_ref().map(|s| provider(s).model)
    }

    /// The trial of `j` when it did not pass and trying again would change nothing: the model
    /// set now is the one it ran with, on the question as it is (12-24 2B).
    fn stuck(&self, j: &Judge) -> Option<Calibration> {
        let c = calibration(j).filter(|c| !c.passed)?;
        let same = self.model().is_none_or(|m| m == c.model) && c.prompt_version == PROMPT_VERSION;
        same.then_some(c)
    }

    /// The next step for the open judge: a full run once a trial passed with this model.
    pub fn next(&self) -> Option<Purpose> {
        let j = self.judge()?;
        let model = self.model()?;
        Some(match &j.calibration {
            Some(c) if c.passed && c.model == model && c.prompt_version == PROMPT_VERSION => Purpose::All,
            _ => Purpose::Trial,
        })
    }

    /// Every trajectory in the open judge's scope has its answer.
    fn all_done(&self) -> bool {
        let l = self.line();
        self.next() == Some(Purpose::All) && l.total > 0 && l.answered >= l.total
    }

    /// What a run on all asks: every trajectory in the judge's dataset (or every session).
    fn scope_targets(&self) -> Vec<Target> {
        let scope = self.line().scope;
        let mut out: Vec<Target> = self
            .info
            .iter()
            .filter(|(_, i)| i.top && i.dataset == scope)
            .map(|(t, i)| Target { traj: *t, path: i.path.clone(), human: None })
            .collect();
        out.sort_by_key(|t| t.traj);
        out
    }

    /// Plan the open judge's next step in the background, so its size shows before Enter.
    fn queue_estimate(&mut self) {
        if self.stage != Stage::Idle || self.work.is_some() || self.all_done() {
            return;
        }
        let (Some(j), Some(settings), Some(purpose)) = (self.judge().cloned(), self.settings.clone(), self.next())
        else {
            return;
        };
        if self.estimate.as_ref().is_some_and(|e| e.judge == j.name && e.purpose == purpose)
            || self.estimating.as_ref().is_some_and(|e| e.1 == j.name && e.2 == purpose)
        {
            return;
        }
        let id = crate::ask::next_work_id();
        self.estimating = Some((id, j.name.clone(), purpose));
        self.work = Some(JudgeWork {
            id,
            kind: WorkKind::Plan,
            settings,
            data: self.data.clone(),
            judge: j,
            purpose,
            targets: if purpose == Purpose::All { self.scope_targets() } else { Vec::new() },
            progress: self.progress.clone(),
            stop: self.stop.clone(),
        });
    }

    /// Where the page's keys go now (`shared/keys.toml` scope).
    pub fn scope(&self) -> &'static str {
        match self.stage {
            Stage::Confirm => "judges.confirm",
            Stage::Planning | Stage::Running => "judges.running",
            Stage::New if self.new.as_ref().is_some_and(|n| n.step == NewStep::Question) => "judges.question",
            Stage::New => "judges.pick",
            Stage::Idle if self.focus == Focus::Rows => "judges.rows",
            Stage::Idle => "judges",
        }
    }

    /// A plan, a run or a size being worked out (tests wait for it).
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Planning | Stage::Running) || self.estimating.is_some()
    }

    /// Enter on a row of the list: the file and the record it cites, once.
    pub fn take_open(&mut self) -> Option<(String, Option<u32>)> {
        self.open_req.take()
    }

    /// A click on a row of the list: it is chosen and opened.
    pub fn open_row(&mut self, i: usize) {
        if let Some(r) = self.rows().get(i) {
            self.focus = Focus::Rows;
            self.row = i;
            self.open_req = Some((r.path.clone(), r.seqs.first().copied()));
        }
    }

    fn next_tab(&mut self, by: usize) {
        let i = Tab::TABS.iter().position(|t| *t == self.tab).unwrap_or(0);
        self.tab = Tab::TABS[(i + by) % Tab::TABS.len()];
        self.row = 0;
        if self.rows().is_empty() {
            self.focus = Focus::Judges;
        }
    }

    /// A key by name; false when it is not the page's (the shell's then).
    pub fn key(&mut self, k: &str) -> bool {
        match self.stage {
            Stage::Confirm => match k {
                "enter" => {
                    self.send();
                    true
                }
                "escape" | "backspace" => {
                    self.stage = Stage::Idle;
                    self.plan = None;
                    true
                }
                _ => false,
            },
            Stage::Planning | Stage::Running => match k {
                "escape" => {
                    self.stop.store(true, Ordering::Relaxed);
                    if self.stage == Stage::Planning {
                        self.stage = Stage::Idle;
                        self.awaited = None;
                    }
                    true
                }
                _ => false,
            },
            Stage::New => self.new_key(k),
            Stage::Idle if self.focus == Focus::Rows => {
                let n = self.rows().len();
                match k {
                    "j" => self.row = (self.row + 1).min(n.saturating_sub(1)),
                    "k" if self.row == 0 => self.focus = Focus::Judges,
                    "k" => self.row -= 1,
                    "tab" => self.next_tab(1),
                    "shift+tab" => self.next_tab(Tab::TABS.len() - 1),
                    "escape" => self.focus = Focus::Judges,
                    "enter" => {
                        if let Some(r) = self.rows().get(self.row) {
                            self.open_req = Some((r.path.clone(), r.seqs.first().copied()));
                        }
                    }
                    _ => return false,
                }
                true
            }
            Stage::Idle => match k {
                "n" => {
                    self.start_new();
                    true
                }
                "e" => {
                    self.start_edit();
                    true
                }
                "j" => {
                    if self.at + 1 < self.judges.len() {
                        self.select(self.at + 1);
                    }
                    true
                }
                "k" => {
                    if self.at > 0 {
                        self.select(self.at - 1);
                    }
                    true
                }
                "down" => {
                    if !self.rows().is_empty() {
                        self.focus = Focus::Rows;
                        self.row = 0;
                    }
                    true
                }
                "tab" => {
                    self.next_tab(1);
                    true
                }
                "shift+tab" => {
                    self.next_tab(Tab::TABS.len() - 1);
                    true
                }
                "enter" => {
                    self.start();
                    true
                }
                _ => false,
            },
        }
    }

    /// 加一列: write the question first.
    pub fn start_new(&mut self) {
        // Writing a question sends nothing: it waits for the model only at the trial (12-24 3B).
        let codes = Labels::read(&self.data).and_then(|l| l.codebook()).unwrap_or_default();
        let counts = whole_counts(&self.data);
        self.new = Some(NewJudge {
            step: NewStep::Question,
            draft: String::new(),
            codes,
            pick: 0,
            yes: None,
            editing: None,
            counts,
        });
        self.stage = Stage::New;
        self.failed = None;
        self.last = None;
    }

    /// 改问题: the open judge's question in the box.
    pub fn start_edit(&mut self) {
        let Some(j) = self.judge().cloned() else { return };
        self.new = Some(NewJudge {
            step: NewStep::Question,
            draft: j.question.clone(),
            codes: Vec::new(),
            pick: 0,
            yes: None,
            editing: Some(j.name),
            counts: HashMap::new(),
        });
        self.stage = Stage::New;
        self.failed = None;
        self.last = None;
    }

    /// Whether the question is being typed (text goes to [`JudgePage::type_text`]).
    pub fn typing(&self) -> bool {
        self.new.as_ref().is_some_and(|n| n.step == NewStep::Question)
    }

    pub fn type_text(&mut self, text: &str) {
        if let Some(n) = self.new.as_mut().filter(|n| n.step == NewStep::Question) {
            n.draft.push_str(text);
        }
    }

    /// The question's text as a whole (the desktop's box).
    pub fn set_draft(&mut self, text: &str) {
        if let Some(n) = self.new.as_mut().filter(|n| n.step == NewStep::Question) {
            n.draft = text.to_string();
        }
    }

    fn close_new(&mut self) {
        self.new = None;
        self.stage = Stage::Idle;
        self.queue_estimate();
    }

    fn new_key(&mut self, k: &str) -> bool {
        let Some(n) = self.new.as_mut() else { return false };
        match (n.step, k) {
            (_, "escape") => {
                match n.step {
                    NewStep::Question => self.close_new(),
                    NewStep::Yes => n.step = NewStep::Question,
                    NewStep::No => {
                        n.step = NewStep::Yes;
                        n.yes = None;
                    }
                }
                true
            }
            (NewStep::Question, "backspace") => {
                n.draft.pop();
                true
            }
            (NewStep::Question, "enter") if n.editing.is_some() => {
                let (name, draft) = (n.editing.clone().unwrap_or_default(), n.draft.trim().to_string());
                if draft.is_empty() || self.judge().is_some_and(|j| j.question == draft) {
                    self.close_new();
                    return true;
                }
                match edit_question(&self.data, &name, &draft) {
                    Ok(_) => {
                        self.new = None;
                        self.stage = Stage::Idle;
                        self.failed = None;
                        self.reload();
                    }
                    Err(e) => self.failed = Some(format!("{e:#}")),
                }
                true
            }
            (NewStep::Question, "enter") => {
                if n.draft.trim().is_empty() {
                    return true;
                }
                if n.codes.len() < 2 {
                    self.failed = Some("编码本里至少要有两个标注（tscope labels codebook）".into());
                    return true;
                }
                n.step = NewStep::Yes;
                n.pick = 0;
                true
            }
            (NewStep::Question, _) => false,
            (_, "j" | "down") => {
                n.pick = (n.pick + 1).min(n.codes.len().saturating_sub(1));
                true
            }
            (_, "k" | "up") => {
                n.pick = n.pick.saturating_sub(1);
                true
            }
            (NewStep::Yes, "enter") => {
                n.yes = n.codes.get(n.pick).map(|c| c.code.clone());
                n.step = NewStep::No;
                n.pick = usize::from(n.pick == 0);
                true
            }
            (NewStep::No, "enter") => {
                let (Some(yes), Some(no)) = (n.yes.clone(), n.codes.get(n.pick).map(|c| c.code.clone())) else {
                    return true;
                };
                if yes == no {
                    self.failed = Some("“是”和“否”要用两个不同的标注".into());
                    return true;
                }
                let question = n.draft.trim().to_string();
                let taken: Vec<String> = self.judges.iter().map(|j| j.name.clone()).collect();
                let name = name_for(&question, &taken);
                match new(&self.data, &name, &question, &yes, &no) {
                    Ok(_) => {
                        self.new = None;
                        self.stage = Stage::Idle;
                        self.failed = None;
                        self.reload();
                        let at = self.judges.iter().position(|j| j.name == name).unwrap_or(0);
                        self.select(at);
                    }
                    Err(e) => self.failed = Some(format!("{e:#}")),
                }
                true
            }
            _ => true,
        }
    }

    /// Open another judge.
    pub fn select(&mut self, at: usize) {
        if self.stage != Stage::Idle || at >= self.judges.len() {
            return;
        }
        self.at = at;
        self.last = None;
        self.failed = None;
        self.focus = Focus::Judges;
        self.row = 0;
        self.refresh();
    }

    /// Enter: what the next step sends, from the plan made when the judge opened (or the one
    /// still being made); planned now when there is none.
    fn start(&mut self) {
        let Some(j) = self.judge().cloned() else { return };
        let (Some(settings), Some(purpose)) = (self.settings.clone(), self.next()) else {
            self.failed = Some("模型功能没有打开，或还没有 API key（按 , 去设置）".into());
            return;
        };
        if self.all_done() {
            return;
        }
        if self.stuck(&j).is_some() {
            self.failed = Some(STUCK.into());
            return;
        }
        self.failed = None;
        self.last = None;
        if let Some(e) = self.estimate.as_ref().filter(|e| e.judge == j.name && e.purpose == purpose) {
            match &e.result {
                Ok(p) => {
                    self.plan = Some(p.clone());
                    self.stage = Stage::Confirm;
                }
                Err(msg) => self.failed = Some(msg.clone()),
            }
            return;
        }
        if let Some((id, ..)) = self.estimating.as_ref().filter(|e| e.1 == j.name && e.2 == purpose) {
            self.awaited = Some(*id);
            self.stage = Stage::Planning;
            return;
        }
        let id = crate::ask::next_work_id();
        self.awaited = Some(id);
        self.stage = Stage::Planning;
        self.work = Some(JudgeWork {
            id,
            kind: WorkKind::Plan,
            settings,
            data: self.data.clone(),
            judge: j,
            purpose,
            targets: if purpose == Purpose::All { self.scope_targets() } else { Vec::new() },
            progress: self.progress.clone(),
            stop: self.stop.clone(),
        });
    }

    /// The person said send.
    fn send(&mut self) {
        let (Some(j), Some(settings), Some((p, targets))) =
            (self.judge().cloned(), self.settings.clone(), self.plan.take())
        else {
            return;
        };
        let id = crate::ask::next_work_id();
        self.awaited = Some(id);
        self.stage = Stage::Running;
        self.progress = Default::default();
        self.stop = Default::default();
        self.estimate = None;
        self.work = Some(JudgeWork {
            id,
            kind: WorkKind::Run,
            settings,
            data: self.data.clone(),
            judge: j,
            purpose: p.purpose,
            targets,
            progress: self.progress.clone(),
            stop: self.stop.clone(),
        });
    }

    pub fn take_work(&mut self) -> Option<JudgeWork> {
        self.work.take()
    }

    /// What came back; an answer to something no longer waited for is dropped.
    pub fn work_done(&mut self, d: JudgeDone) {
        if let Some((id, judge, purpose)) = self.estimating.clone().filter(|e| e.0 == d.id) {
            self.estimating = None;
            let result = match d.result {
                Ok(Outcome::Planned(p, t)) => Ok((p, t)),
                Ok(Outcome::Ran(_)) => Err("没有在估算".to_string()),
                Err(e) => Err(e),
            };
            if self.stage == Stage::Planning && self.awaited == Some(id) {
                self.awaited = None;
                match &result {
                    Ok(p) => {
                        self.plan = Some(p.clone());
                        self.stage = Stage::Confirm;
                    }
                    Err(e) => {
                        self.stage = Stage::Idle;
                        self.failed = Some(e.clone());
                    }
                }
            }
            if self.judge().is_some_and(|j| j.name == judge) {
                self.estimate = Some(Estimate { judge, purpose, result });
            } else {
                self.queue_estimate();
            }
            return;
        }
        if self.awaited != Some(d.id) {
            return;
        }
        self.awaited = None;
        match d.result {
            Ok(Outcome::Planned(p, t)) => {
                self.plan = Some((p, t));
                self.stage = Stage::Confirm;
            }
            Ok(Outcome::Ran(done)) => {
                self.stage = Stage::Idle;
                self.last = Some(done);
                self.reload();
            }
            Err(e) => {
                self.stage = Stage::Idle;
                self.failed = Some(e);
                self.reload();
            }
        }
    }

    fn rows(&self) -> Vec<Row> {
        match self.tab {
            Tab::Trial => self.trial.clone(),
            Tab::Disagree => self.trial.iter().filter(|r| r.agree == Some(false)).cloned().collect(),
            Tab::All => {
                let human: HashMap<u64, bool> = self.trial.iter().filter_map(|r| Some((r.traj, r.human?))).collect();
                self.answers
                    .iter()
                    .map(|v| {
                        let verdict = Verdict::from_code(&v.verdict).unwrap_or(Verdict::Undecided);
                        let h = human.get(&v.traj).copied();
                        let agree = match (h, verdict) {
                            (Some(h), Verdict::Yes) => Some(h),
                            (Some(h), Verdict::No) => Some(!h),
                            (Some(_), _) => Some(false),
                            _ => None,
                        };
                        Row {
                            traj: v.traj,
                            path: v.path.clone(),
                            human: h,
                            answer: verdict.text().into(),
                            seqs: v.seqs.clone(),
                            why: v.why.clone(),
                            agree,
                        }
                    })
                    .collect()
            }
        }
    }

    /// 还没试跑 / 试跑过，一致 88%，还没对全部运行 / 已对 465 条运行 · 12月10日 …, and whether
    /// it says something is wrong.
    fn state(&self, j: &Judge, l: &Line) -> (String, bool) {
        let Some(c) = calibration(j) else {
            return if l.yes + l.no == 0 {
                ("还没试跑，还没有你标过的".into(), false)
            } else {
                (format!("还没试跑，你标了“是”{} 条、“否”{} 条", l.yes, l.no), false)
            };
        };
        let agree = crate::dataset_view::percent(c.agree, c.n);
        if !c.passed && self.stuck(j).is_some() {
            return (format!("试跑一致 {agree}，{}，先改问题或换模型", short_why(&c)), true);
        }
        if !c.passed {
            return (format!("{} 试跑没过线，换了模型，可以再试跑", c.model), false);
        }
        if self.model().is_some_and(|m| m != c.model) || c.prompt_version != PROMPT_VERSION {
            return (format!("试跑过线的是 {}，换了模型要重新试跑", c.model), false);
        }
        let day = l.last_at.map(|t| crate::dataset_view::day_text(t, self.now, self.tz)).unwrap_or_default();
        let n = |x: usize| llm::thousands(x as u64);
        if l.total > 0 && l.answered >= l.total {
            (format!("已对 {} 条运行 · {day}", n(l.total)), false)
        } else if l.beyond == 0 {
            (format!("试跑过，一致 {agree}，还没对全部运行"), false)
        } else {
            (format!("已对 {} / {} 条运行 · {day}", n(l.answered), n(l.total)), false)
        }
    }

    pub fn vm(&self) -> JudgeVm {
        let model = self.shown_model();
        let mut vm = JudgeVm {
            count: format!("{} 列", self.judges.len()),
            judges: self
                .judges
                .iter()
                .zip(self.lines.iter())
                .map(|(j, l)| {
                    let (state, failed) = self.state(j, l);
                    let place = l.scope.clone().unwrap_or_else(|| "本机会话".into());
                    JudgeItem { name: j.name.clone(), sub: format!("{place} · {state}"), failed }
                })
                .collect(),
            at: self.at,
            focus: self.focus,
            row: self.row,
            llm: self.settings.is_some(),
            model: model.clone().unwrap_or_default(),
            stage: self.stage,
            failed: self.failed.clone(),
            new: self.new.as_ref().map(|n| NewVm {
                step: n.step,
                draft: n.draft.clone(),
                codes: n.codes.iter().map(|c| format!("{} · {}", c.name, c.code)).collect(),
                items: n
                    .codes
                    .iter()
                    .map(|c| CodeItem {
                        key: c.key.clone(),
                        name: c.name.clone(),
                        count: format!("标过 {} 条", n.counts.get(&c.code).copied().unwrap_or(0)),
                        taken: n.step == NewStep::No && n.yes.as_deref() == Some(c.code.as_str()),
                    })
                    .collect(),
                title: match (n.editing.is_some(), n.step) {
                    (true, _) => "改问题".into(),
                    (false, NewStep::Question) => "加一列判定 · 1 / 3 问题".into(),
                    (false, NewStep::Yes) => "加一列判定 · 2 / 3 哪个标注算“是”".into(),
                    (false, NewStep::No) => "加一列判定 · 3 / 3 哪个标注算“否”".into(),
                },
                pick: n.pick,
                yes: n
                    .yes
                    .as_ref()
                    .map(|y| n.codes.iter().find(|c| &c.code == y).map_or(y.clone(), |c| c.name.clone())),
                editing: n.editing.is_some(),
                note: match &n.editing {
                    Some(_) if !self.answers.is_empty() || self.judge().is_some_and(|j| j.calibration.is_some()) => {
                        format!("改了问题以后，之前的试跑和 {} 条回答都作废，要重新试跑", self.answers.len())
                    }
                    Some(_) => "改好按 Enter，Esc 不改".into(),
                    None => String::new(),
                },
            }),
            ..JudgeVm::default()
        };
        let Some(j) = self.judge() else { return vm };
        let l = self.line();
        let cal = calibration(j);
        let same_model = cal
            .as_ref()
            .is_some_and(|c| c.prompt_version == PROMPT_VERSION && model.as_ref().is_none_or(|m| *m == c.model));
        vm.name = j.name.clone();
        vm.question = j.question.clone();
        let tried = cal.as_ref().map_or(l.yes + l.no, |c| c.n);
        let passed = cal.as_ref().is_some_and(|c| c.passed) && same_model;
        vm.steps = vec![
            StepVm { text: "问题".into(), done: true },
            StepVm { text: format!("在你标过的 {tried} 条上试跑"), done: passed },
            StepVm {
                text: format!("对全部 {} 条运行", llm::thousands(l.total as u64)),
                done: passed && l.total > 0 && l.answered >= l.total,
            },
        ];
        vm.trial = cal.as_ref().map(|c| trial_vm(c, same_model));
        vm.card = Some(self.card(j, &l, cal.as_ref(), model.as_deref()));
        let disagree = self.trial.iter().filter(|r| r.agree == Some(false)).count();
        vm.tab = self.tab;
        vm.tabs = Tab::TABS
            .iter()
            .map(|t| TabVm {
                label: match t {
                    Tab::Disagree => format!("不一致 {disagree}"),
                    Tab::Trial => format!("试跑的 {} 条", self.trial.len()),
                    Tab::All => "全部".into(),
                },
                on: *t == self.tab,
            })
            .collect();
        vm.rows_note = "模型写的理由，点开看它引用的那一步".into();
        vm.rows_empty = match self.tab {
            _ if !self.rows().is_empty() => String::new(),
            Tab::Disagree if self.trial.iter().all(|r| r.agree.is_none()) => "还没试跑".into(),
            Tab::Disagree => "试跑里和你都一致".into(),
            Tab::Trial => format!("还没有你标过的（“是”= {}，“否”= {}）", j.yes_code, j.no_code),
            Tab::All => "还没有回答".into(),
        };
        let yn = |h: Option<bool>| match h {
            Some(true) => "是",
            Some(false) => "否",
            None => "",
        };
        vm.rows = self
            .rows()
            .into_iter()
            .take(500)
            .map(|r| {
                let i = self.info.get(&r.traj).cloned().unwrap_or_else(|| Info {
                    title: file_name(&r.path),
                    path: r.path.clone(),
                    ..Info::default()
                });
                RowVm {
                    title: i.title,
                    sub: i.sub,
                    you: yn(r.human).into(),
                    model: r.answer,
                    agree: r.agree,
                    why: r.why,
                    step: self.cites.get(&r.traj).cloned().unwrap_or_default(),
                    path: r.path,
                    seq: r.seqs.first().copied(),
                }
            })
            .collect();
        if let Some((p, targets)) = &self.plan {
            let scope = self.line().scope.unwrap_or_else(|| "本机会话".into());
            let first = targets.first().map(|t| {
                let i = self.info.get(&t.traj).cloned().unwrap_or_else(|| Info {
                    title: file_name(&t.path),
                    path: t.path.clone(),
                    ..Info::default()
                });
                let mut lines = vec![format!("问题：{}", crate::send_card::short(&j.question, 40))];
                lines.push(format!("轨迹：{}", crate::send_card::short(&i.title, 40)));
                if !i.sub.is_empty() {
                    lines.push(format!("　　　{}", crate::send_card::short(&i.sub, 40)));
                }
                lines.push("　　　每一步的命令和完整输出……".into());
                lines
            });
            vm.send_card = Some(crate::send_card::SendCard {
                figures: crate::send_card::figures(
                    (
                        llm::thousands((p.targets - p.done - p.skipped) as u64),
                        "条轨迹",
                        match p.purpose {
                            Purpose::Trial => "你标过的，试跑".into(),
                            Purpose::All => format!("{scope} 全部"),
                        },
                    ),
                    p.tokens,
                    p.cost_max,
                    &p.host,
                    &p.model,
                ),
                each: "每条发：问题和整条轨迹（命令和完整输出）。第一条是这样：".into(),
                first: first.unwrap_or_default(),
                note: [
                    (p.done > 0).then(|| format!("{} 条已经有回答，不再发", p.done)),
                    (p.skipped > 0).then(|| format!("{} 条太大或读不了，记为没判定", p.skipped)),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("；"),
                remember: None,
                blocked: String::new(),
            });
            vm.send = Some(SendVm {
                what: match p.purpose {
                    Purpose::Trial => format!("在人工标过的 {} 条上试跑", p.targets),
                    Purpose::All => format!("对全部 {} 条运行", llm::thousands(p.targets as u64)),
                },
                size: p.size(),
                to: p.to(),
                note: [
                    (p.done > 0).then(|| format!("{} 条已经有回答，不再发", p.done)),
                    (p.skipped > 0).then(|| format!("{} 条太大或读不了，记为没判定", p.skipped)),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("；"),
            });
        }
        if self.stage == Stage::Running {
            vm.progress =
                Some((self.progress.done.load(Ordering::Relaxed), self.progress.total.load(Ordering::Relaxed)));
        }
        vm.last = self.last.as_ref().map(|d| {
            let mut s = format!(
                "有回答 {} 条，没判定 {} 条；这次发了 {} 条，约 ${:.2}",
                d.answered, d.undecided, d.sent, d.cost
            );
            if let Some(x) = &d.stopped {
                s += &format!("。{x}");
            }
            s
        });
        vm
    }

    /// The box beside the trial: what the next step sends and costs, or why there is none.
    fn card(&self, j: &Judge, l: &Line, cal: Option<&Calibration>, model: Option<&str>) -> CardVm {
        let total = llm::thousands(l.total as u64);
        if self.stage == Stage::Running {
            let (d, t) = (self.progress.done.load(Ordering::Relaxed), self.progress.total.load(Ordering::Relaxed));
            let what = match self.plan.as_ref().map(|p| p.0.purpose).or(self.next()) {
                Some(Purpose::All) => "对全部运行",
                _ => "试跑",
            };
            return CardVm {
                title: format!("正在{what}"),
                lines: vec![format!("{d} / {t} 条"), "停下以后再运行，会接着做".into()],
                ..CardVm::default()
            };
        }
        let Some(model) = model.filter(|_| self.settings.is_some()) else {
            return CardVm {
                title: "模型功能没打开".into(),
                lines: vec!["在设置里打开模型、填好 key，才能试跑和运行".into()],
                warn: true,
                edit: true,
                ..CardVm::default()
            };
        };
        if let Some(c) = cal.filter(|_| self.stuck(j).is_some()) {
            return CardVm {
                title: "先改问题或换模型，再试跑".into(),
                lines: vec![
                    format!("没过线：{}", c.why),
                    "改了问题，或在设置里换了模型，就能在你标过的轨迹上重新试跑".into(),
                ],
                warn: true,
                edit: true,
                ..CardVm::default()
            };
        }
        if self.all_done() {
            let count = |v: Verdict| self.answers.iter().filter(|x| x.verdict == v.code()).count();
            let day = l.last_at.map(|t| crate::dataset_view::day_text(t, self.now, self.tz)).unwrap_or_default();
            return CardVm {
                title: format!("已对全部 {total} 条运行"),
                lines: vec![
                    format!(
                        "是 {} · 否 {} · 说不清 {} · 没判定 {}",
                        count(Verdict::Yes),
                        count(Verdict::No),
                        count(Verdict::Unsure),
                        count(Verdict::Undecided)
                    ),
                    format!("{day} · {model}"),
                ],
                edit: true,
                ..CardVm::default()
            };
        }
        let purpose = self.next().unwrap_or(Purpose::Trial);
        let min = Bar::default().min_each;
        if purpose == Purpose::Trial && (l.yes < min || l.no < min) {
            // Too few labels to trial on: nothing to size, nothing to send.
            return CardVm {
                title: format!("在你标过的 {} 条上试跑", l.yes + l.no),
                lines: vec![
                    format!(
                        "你标了“是”（{}）{} 条、“否”（{}）{} 条，各要至少 {min} 条才能试跑",
                        j.yes_code, l.yes, j.no_code, l.no
                    ),
                    "先在阅读器里给整条轨迹标上这两个标注".into(),
                ],
                warn: true,
                edit: true,
                ..CardVm::default()
            };
        }
        let mut lines = Vec::new();
        let title = match purpose {
            Purpose::All => format!("对全部 {total} 条运行"),
            Purpose::Trial => {
                lines.push(format!(
                    "你标了“是”（{}）{} 条、“否”（{}）{} 条，各要至少 {} 条",
                    j.yes_code,
                    l.yes,
                    j.no_code,
                    l.no,
                    Bar::default().min_each
                ));
                format!("在你标过的 {} 条上试跑", l.yes + l.no)
            }
        };
        lines.push(format!("发给 {model} · 每条发问题和整条轨迹"));
        let mut warn = false;
        let est = self.estimate.as_ref().filter(|e| e.judge == j.name && e.purpose == purpose);
        match est.map(|e| &e.result) {
            None => lines.push("正在算要发多少…".into()),
            Some(Ok((p, _))) if p.requests == 0 => lines.push("都已经有回答了，不用再发".into()),
            Some(Ok((p, _))) => {
                let cost = p.cost_max.map_or("价格未知".to_string(), |c| format!("最多 ${c:.2}"));
                let mut s = format!("约 {} token · {cost} · {} 次请求", tokens_text(p.tokens), p.requests);
                if p.done > 0 {
                    s += &format!("（{} 条已经有回答，不再发）", p.done);
                }
                lines.push(s);
            }
            Some(Err(e)) => {
                lines.push(e.clone());
                warn = true;
            }
        }
        CardVm { title, lines, warn, go: (!warn).then(|| "先看要发什么".into()), edit: true }
    }
}

/// "1.7 M" for a million and more, else "12,300".
fn tokens_text(n: u64) -> String {
    if n >= 1_000_000 { format!("{:.1} M", n as f64 / 1e6) } else { llm::thousands(n) }
}

/// Why a trial did not pass, in a few words: 召回没到 80%.
fn short_why(c: &Calibration) -> String {
    if c.positives < c.bar.min_each || c.negatives < c.bar.min_each {
        "人工标得不够".into()
    } else if c.precision.is_none() {
        "模型没答过“是”".into()
    } else if c.precision.unwrap_or(0.0) < c.bar.precision {
        format!("准确率没到 {:.0}%", c.bar.precision * 100.0)
    } else {
        format!("召回没到 {:.0}%", c.bar.recall * 100.0)
    }
}

/// The trial against people: three figures and the 2×2 of who said what.
fn trial_vm(c: &Calibration, same_model: bool) -> TrialVm {
    let pct = crate::dataset_view::percent;
    let others = c.unsure + c.undecided;
    TrialVm {
        figures: vec![
            Figure {
                big: pct(c.agree, c.n), label: "和你一致".into(), sub: format!("{} 条里 {} 条", c.n, c.agree)
            },
            Figure {
                big: pct(c.tp, c.tp + c.fp),
                label: "模型说「是」的，你也说是".into(),
                sub: format!("{} / {}", c.tp, c.tp + c.fp),
            },
            Figure {
                big: pct(c.tp, c.positives),
                label: "你说「是」的，模型也说是".into(),
                sub: format!("{} / {}", c.tp, c.positives),
            },
        ],
        grid: [
            [GridCell { n: c.tp, agree: true }, GridCell { n: c.fn_, agree: false }],
            [GridCell { n: c.fp, agree: false }, GridCell { n: c.tn, agree: true }],
        ],
        note: if others > 0 {
            format!("深色是一致的，红色是不一致的；数字是条数。另有 {others} 条模型说不清或没判定，也算不一致")
        } else {
            "深色是一致的，红色是不一致的；数字是条数".into()
        },
        passed: c.passed,
        by: if same_model { String::new() } else { format!("试跑用的是 {}", c.model) },
    }
}

/// Each trajectory's name on the page: a dataset's sample is its task and 采样 N (N its place
/// among the task's samples, as on the 采样 page), a session its title and project.
fn infos(all: Vec<tscope_store::TrajRow>) -> HashMap<u64, Info> {
    let row = |native: &str| native.rsplit('#').next().and_then(|r| r.parse::<u64>().ok()).unwrap_or(u64::MAX);
    let mut groups: HashMap<(String, String), Vec<(u64, u64)>> = HashMap::new();
    for t in all.iter().filter(|t| t.dataset.is_some()) {
        let task = t.task_id.clone().unwrap_or_else(|| t.native_id.clone());
        groups.entry((t.dataset.clone().unwrap_or_default(), task)).or_default().push((row(&t.native_id), t.traj_id));
    }
    let mut place: HashMap<u64, usize> = HashMap::new();
    for v in groups.values_mut() {
        v.sort();
        for (i, (_, t)) in v.iter().enumerate() {
            place.insert(*t, i + 1);
        }
    }
    all.into_iter()
        .map(|t| {
            let top = t.parent_traj_id.is_none();
            let info = match &t.dataset {
                Some(d) => Info {
                    title: t.task_id.clone().unwrap_or_else(|| t.native_id.clone()),
                    sub: format!(
                        "采样 {}",
                        t.sample_idx.map_or_else(|| place.get(&t.traj_id).copied().unwrap_or(1), |s| s as usize + 1)
                    ),
                    dataset: Some(d.clone()),
                    path: t.path.clone(),
                    top,
                },
                None => Info {
                    title: t.title.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| file_name(&t.path)),
                    sub: t
                        .cwd
                        .as_deref()
                        .and_then(|c| Path::new(c).file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    dataset: None,
                    path: t.path.clone(),
                    top,
                },
            };
            (t.traj_id, info)
        })
        .collect()
}

fn file_name(p: &str) -> String {
    Path::new(p).file_name().map_or(p.to_string(), |f| f.to_string_lossy().into_owned())
}

/// A big number with what it is and what it is of: "88%", "和你一致", "40 条里 35 条".
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Figure {
    pub big: String,
    pub label: String,
    pub sub: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct JudgeItem {
    pub name: String,
    /// "swe-mini · 已对 465 条运行 · 12月10日".
    pub sub: String,
    /// The line says something is wrong (a trial below the bar): red.
    pub failed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct StepVm {
    pub text: String,
    pub done: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct GridCell {
    pub n: usize,
    /// People and the model said the same.
    pub agree: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TrialVm {
    /// 和你一致, 模型说「是」的你也说是, 你说「是」的模型也说是.
    pub figures: Vec<Figure>,
    /// Rows 人工 是 / 否, columns 模型 是 / 否.
    pub grid: [[GridCell; 2]; 2],
    pub note: String,
    pub passed: bool,
    /// When the trial was with another model than the one set now.
    pub by: String,
}

/// What the next step would send, beside the trial.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct CardVm {
    pub title: String,
    pub lines: Vec<String>,
    /// The lines say why it cannot go on.
    pub warn: bool,
    /// What Enter does: 先看要发什么.
    pub go: Option<String>,
    /// 改问题 is offered.
    pub edit: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TabVm {
    pub label: String,
    pub on: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct RowVm {
    /// The task (a dataset's) or the session's title.
    pub title: String,
    /// 采样 2, or the project.
    pub sub: String,
    /// What people said: 是 / 否, or empty.
    pub you: String,
    /// 是 / 否 / 说不清 / 没判定.
    pub model: String,
    pub agree: Option<bool>,
    pub why: String,
    /// "第 9 步", where it was worked out.
    pub step: String,
    pub path: String,
    pub seq: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SendVm {
    pub what: String,
    pub size: String,
    pub to: String,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct JudgeVm {
    /// "4 列".
    pub count: String,
    pub about: String,
    pub judges: Vec<JudgeItem>,
    pub at: usize,
    pub focus: Focus,
    /// The chosen row of the list, when the list has the keys.
    pub row: usize,
    pub llm: bool,
    pub model: String,
    pub name: String,
    pub question: String,
    /// 问题, 在你标过的 N 条上试跑, 对全部 N 条运行.
    pub steps: Vec<StepVm>,
    pub trial: Option<TrialVm>,
    pub card: Option<CardVm>,
    pub tab: Tab,
    pub tabs: Vec<TabVm>,
    pub rows_note: String,
    /// What the list says when it has nothing.
    pub rows_empty: String,
    pub rows: Vec<RowVm>,
    pub stage: Stage,
    pub send: Option<SendVm>,
    /// The same, as the 发给模型之前 box draws it.
    pub send_card: Option<crate::send_card::SendCard>,
    pub progress: Option<(usize, usize)>,
    pub last: Option<String>,
    pub failed: Option<String>,
    /// 加一列 or 改问题, while it is being written.
    pub new: Option<NewVm>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NewVm {
    pub step: NewStep,
    pub draft: String,
    /// "失败 · fail".
    pub codes: Vec<String>,
    /// The same codes for the dialog: key, name, 标过 N 条, and the one 是 took (step 3).
    pub items: Vec<CodeItem>,
    /// "加一列判定 · 2 / 3 哪个标注算“是”".
    pub title: String,
    pub pick: usize,
    /// The label chosen for 是, by its name.
    pub yes: Option<String>,
    /// 改问题 (only the question).
    pub editing: bool,
    /// What changing it does.
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CodeItem {
    pub key: String,
    pub name: String,
    pub count: String,
    /// Already 是: can't be 否 too.
    pub taken: bool,
}

impl Default for JudgeVm {
    fn default() -> Self {
        JudgeVm {
            count: String::new(),
            about: ABOUT.into(),
            judges: Vec::new(),
            at: 0,
            focus: Focus::Judges,
            row: 0,
            llm: false,
            model: String::new(),
            name: String::new(),
            question: String::new(),
            steps: Vec::new(),
            trial: None,
            card: None,
            tab: Tab::Disagree,
            tabs: Vec::new(),
            rows_note: String::new(),
            rows_empty: String::new(),
            rows: Vec::new(),
            stage: Stage::Idle,
            send: None,
            send_card: None,
            progress: None,
            last: None,
            failed: None,
            new: None,
        }
    }
}

/// What a judge column is, under the page's title.
/// Beside 加一列判定 while the model is off (12-24 3B): the column can be written now.
pub const OFF_HINT: &str = "试跑要先打开模型（设置 › 模型）";

/// A trial that did not pass, with the model set now and the question as it is (12-24 2B):
/// both the same, another trial would answer the same (the answers are kept by model).
pub const STUCK: &str = "试跑没过线：先改问题（e）或在设置里换模型，再在你标过的轨迹上试跑";

pub const ABOUT: &str = "一列是一个是非问题，让模型对每条轨迹回答。先在你标过的轨迹上试跑，和你一致才对全部运行；结果是题目表和查询里的一列。";

#[cfg(test)]
mod tests {
    use super::*;
    use tscope_analysis::judge::{Bar, calibrate};

    #[test]
    fn no_column_yet_says_what_one_is_and_what_needs_the_model() {
        let dir = tempfile::tempdir().unwrap();
        let mut off = JudgePage::open(dir.path(), None, 0, 0);
        let e = off.empty().unwrap();
        assert_eq!(e.lines.len(), 3);
        assert!(!e.model_on && !e.labelled_ok);
        assert_eq!(e.labelled, "还没标过轨迹：试跑要和你标的比");
        assert_eq!(e.off_hint.as_deref(), Some(OFF_HINT));
        // The column is written without the model (12-24 3B); the trial waits for it.
        off.start_new();
        assert!(off.new.is_some() && off.failed.is_none());
        let on = Settings { enabled: true, key_set: true, ..Default::default() };
        let mut on = JudgePage::open(dir.path(), Some(on), 0, 0);
        let e = on.empty().unwrap();
        assert!(e.model_on && e.off_hint.is_none());
        assert_eq!(e.model, "模型功能：打开 ✓");
        on.start_new();
        assert!(on.new.is_some());
        assert!(on.empty().is_none());
    }

    fn pairs(tp: usize, fn_: usize, fp: usize, tn: usize) -> Vec<(bool, Verdict)> {
        let mut v = Vec::new();
        v.extend(std::iter::repeat_n((true, Verdict::Yes), tp));
        v.extend(std::iter::repeat_n((true, Verdict::No), fn_));
        v.extend(std::iter::repeat_n((false, Verdict::Yes), fp));
        v.extend(std::iter::repeat_n((false, Verdict::No), tn));
        v
    }

    #[test]
    fn token_counts_read_short() {
        assert_eq!(tokens_text(552_514), "552,514");
        assert_eq!(tokens_text(1_700_000), "1.7 M");
    }

    /// The trial as design/v4 B3 draws it: agreement, the two accuracies, who said what.
    #[test]
    fn a_trial_as_figures_and_a_grid() {
        let c = calibrate(&pairs(18, 3, 2, 17), &Bar::default(), "m", PROMPT_VERSION);
        assert!(c.passed, "{}", c.why);
        let t = trial_vm(&c, true);
        let figs: Vec<_> = t.figures.iter().map(|f| (f.big.as_str(), f.sub.as_str())).collect();
        assert_eq!(figs, [("88%", "40 条里 35 条"), ("90%", "18 / 20"), ("86%", "18 / 21")]);
        let grid: Vec<Vec<(usize, bool)>> = t.grid.iter().map(|r| r.iter().map(|c| (c.n, c.agree)).collect()).collect();
        assert_eq!(grid, [[(18, true), (3, false)], [(2, false), (17, true)]]);
        assert!(t.by.is_empty());
        assert_eq!(trial_vm(&c, false).by, "试跑用的是 m");
    }

    /// Why a trial fell short, as the left list says it.
    #[test]
    fn short_reasons_for_a_trial_below_the_line() {
        let why = |p: Vec<(bool, Verdict)>| short_why(&calibrate(&p, &Bar::default(), "m", PROMPT_VERSION));
        assert_eq!(why(pairs(8, 7, 0, 9)), "召回没到 80%");
        assert_eq!(why(pairs(9, 1, 3, 7)), "准确率没到 90%");
        assert_eq!(why(pairs(0, 5, 0, 5)), "模型没答过“是”");
        assert_eq!(why(pairs(3, 0, 0, 5)), "人工标得不够");
    }
}
