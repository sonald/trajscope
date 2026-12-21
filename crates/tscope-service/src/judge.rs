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

/// The query for 对全部运行 when none is given: every session (not subagents).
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
                    let targets = match self.purpose {
                        Purpose::Trial => trial_targets(&self.data, &self.judge)?,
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
    All,
    Trial,
    Disagree,
}

impl Tab {
    pub const TABS: [Tab; 3] = [Tab::All, Tab::Trial, Tab::Disagree];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Idle,
    Planning,
    /// The send box: [`JudgePage::plan`] is what goes.
    Confirm,
    Running,
    /// Writing a new judge: its question, then the labels that mean 是 and 否.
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

/// The 判定列 page: the judges, one of them open, its trial and its answers; Enter takes the
/// next step (试跑, or 对全部运行 once a trial passed with this model), which is planned, shown
/// and only then sent.
pub struct JudgePage {
    data: std::path::PathBuf,
    /// When the LLM features are on and a key is set.
    settings: Option<Settings>,
    pub judges: Vec<Judge>,
    pub at: usize,
    pub tab: Tab,
    pub stage: Stage,
    pub plan: Option<(BatchPlan, Vec<Target>)>,
    pub last: Option<BatchDone>,
    pub failed: Option<String>,
    pub new: Option<NewJudge>,
    awaited: Option<u64>,
    work: Option<JudgeWork>,
    progress: std::sync::Arc<Progress>,
    stop: std::sync::Arc<AtomicBool>,
    /// traj_id → (title, path) from the index.
    titles: HashMap<u64, (String, String)>,
    /// What the open judge shows, read when it opens, changes or a run ends (not per frame).
    trial: Vec<Row>,
    answers: Vec<tscope_store::judges::Verdict>,
}

impl JudgePage {
    pub fn open(data: &Path, settings: Option<Settings>) -> JudgePage {
        let mut p = JudgePage {
            data: data.to_path_buf(),
            settings,
            judges: Vec::new(),
            at: 0,
            tab: Tab::Trial,
            stage: Stage::Idle,
            plan: None,
            last: None,
            failed: None,
            new: None,
            awaited: None,
            work: None,
            progress: Default::default(),
            stop: Default::default(),
            titles: HashMap::new(),
            trial: Vec::new(),
            answers: Vec::new(),
        };
        p.reload();
        p
    }

    /// Read the judges and titles again (after a run, or when the page opens).
    pub fn reload(&mut self) {
        self.judges = Judges::read(&self.data).and_then(|j| j.list()).unwrap_or_default();
        self.at = self.at.min(self.judges.len().saturating_sub(1));
        self.titles = crate::index::open_store_reader(&self.data)
            .and_then(|s| s.all_trajectories())
            .map(|all| {
                all.into_iter().map(|t| (t.traj_id, (t.title.clone().unwrap_or_default(), t.path.clone()))).collect()
            })
            .unwrap_or_default();
        self.refresh();
    }

    /// Read the open judge's trial set and answers.
    fn refresh(&mut self) {
        (self.trial, self.answers) = (Vec::new(), Vec::new());
        let (Some(j), Some(model)) = (self.judge().cloned(), self.shown_model()) else { return };
        let Ok(judges) = Judges::read(&self.data) else { return };
        let now_at: HashMap<u64, String> = self.titles.iter().map(|(k, v)| (*k, v.1.clone())).collect();
        let targets = labelled(&self.data, &j, &now_at).unwrap_or_default();
        self.trial = rows_for(&judges, &j, &model, targets).unwrap_or_default();
        self.answers = judges
            .verdicts(&j.name)
            .unwrap_or_default()
            .into_iter()
            .filter(|v| v.model == model && v.prompt_version == PROMPT_VERSION)
            .collect();
    }

    /// The model whose answers are shown: the one set now, else the one the trial was with.
    fn shown_model(&self) -> Option<String> {
        self.model().or_else(|| self.judge().and_then(|j| j.calibration.as_ref().map(|c| c.model.clone())))
    }

    pub fn judge(&self) -> Option<&Judge> {
        self.judges.get(self.at)
    }

    fn model(&self) -> Option<String> {
        self.settings.as_ref().map(|s| provider(s).model)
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

    /// Where the page's keys go now (`shared/keys.toml` scope).
    pub fn scope(&self) -> &'static str {
        match self.stage {
            Stage::Confirm => "judges.confirm",
            Stage::Planning | Stage::Running => "judges.running",
            Stage::New if self.new.as_ref().is_some_and(|n| n.step == NewStep::Question) => "judges.question",
            Stage::New => "judges.pick",
            Stage::Idle => "judges",
        }
    }

    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Planning | Stage::Running)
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
            Stage::Idle => match k {
                "n" => {
                    self.start_new();
                    true
                }
                "j" | "down" if self.at + 1 < self.judges.len() => {
                    self.select(self.at + 1);
                    true
                }
                "k" | "up" if self.at > 0 => {
                    self.select(self.at - 1);
                    true
                }
                "j" | "down" | "k" | "up" => true,
                "tab" | "right" => {
                    let i = Tab::TABS.iter().position(|t| *t == self.tab).unwrap_or(0);
                    self.tab = Tab::TABS[(i + 1) % Tab::TABS.len()];
                    true
                }
                "shift+tab" | "left" => {
                    let i = Tab::TABS.iter().position(|t| *t == self.tab).unwrap_or(0);
                    self.tab = Tab::TABS[(i + Tab::TABS.len() - 1) % Tab::TABS.len()];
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
        let codes = Labels::read(&self.data).and_then(|l| l.codebook()).unwrap_or_default();
        self.new = Some(NewJudge { step: NewStep::Question, draft: String::new(), codes, pick: 0, yes: None });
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

    fn new_key(&mut self, k: &str) -> bool {
        let Some(n) = self.new.as_mut() else { return false };
        match (n.step, k) {
            (_, "escape") => {
                match n.step {
                    NewStep::Question => {
                        self.new = None;
                        self.stage = Stage::Idle;
                    }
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
        self.refresh();
    }

    /// Plan the next step (off the key path).
    fn start(&mut self) {
        let Some(j) = self.judge().cloned() else { return };
        let (Some(settings), Some(purpose)) = (self.settings.clone(), self.next()) else {
            self.failed = Some("LLM 功能没有打开，或还没有 API key（按 , 去设置）".into());
            return;
        };
        self.failed = None;
        self.last = None;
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
            targets: Vec::new(),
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

    pub fn vm(&self) -> JudgeVm {
        let model = self.shown_model();
        let mut vm = JudgeVm {
            judges: self
                .judges
                .iter()
                .map(|j| JudgeItem { name: j.name.clone(), state: state_text(j, model.as_deref()) })
                .collect(),
            at: self.at,
            llm: self.settings.is_some(),
            model: model.clone().unwrap_or_default(),
            stage: self.stage,
            failed: self.failed.clone(),
            new: self.new.as_ref().map(|n| NewVm {
                step: n.step,
                draft: n.draft.clone(),
                codes: n.codes.iter().map(|c| format!("{} · {}", c.name, c.code)).collect(),
                pick: n.pick,
                yes: n
                    .yes
                    .as_ref()
                    .map(|y| n.codes.iter().find(|c| &c.code == y).map_or(y.clone(), |c| c.name.clone())),
            }),
            ..JudgeVm::default()
        };
        let Some(j) = self.judge() else { return vm };
        vm.name = j.name.clone();
        vm.question = j.question.clone();
        vm.codes = format!("人工标的“是”= {}，“否”= {}", j.yes_code, j.no_code);
        vm.trial = calibration(j).map(|c| TrialVm {
            by: c.model.clone(),
            agree: format!("{} / {}", c.agree, c.n),
            precision: c.precision.map_or("算不出".into(), |x| format!("{x:.2}")),
            recall: c.recall.map_or("算不出".into(), |x| format!("{x:.2}")),
            precision_bar: format!("要 ≥ {:.2}", c.bar.precision),
            recall_bar: format!("要 ≥ {:.2}", c.bar.recall),
            passed: c.passed,
            why: c.why,
        });
        vm.next = self.next().map(|p| match p {
            Purpose::Trial => "试跑".to_string(),
            Purpose::All => "对全部运行".to_string(),
        });
        let (trial, answers) = (&self.trial, &self.answers);
        let count = |v: Verdict| answers.iter().filter(|x| x.verdict == v.code()).count();
        vm.counts = [Verdict::Yes, Verdict::No, Verdict::Unsure, Verdict::Undecided]
            .iter()
            .map(|v| (v.text().to_string(), count(*v)))
            .collect();
        let disagree = trial.iter().filter(|r| r.agree == Some(false)).count();
        vm.tab = self.tab;
        vm.tabs = vec![
            ("全部".into(), answers.len()),
            (format!("试跑的 {} 条", trial.len()), trial.len()),
            ("不一致".into(), disagree),
        ];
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
                let (title, path) =
                    self.titles.get(&r.traj).cloned().unwrap_or_else(|| (String::new(), r.path.clone()));
                RowVm {
                    title: if title.is_empty() { file_name(&path) } else { title },
                    path,
                    human: yn(r.human).into(),
                    answer: r.answer,
                    steps: r.seqs.iter().map(|s| format!("#{s}")).collect::<Vec<_>>().join(" "),
                    agree: match r.agree {
                        Some(true) => "一致".into(),
                        Some(false) => "不一致".into(),
                        None => String::new(),
                    },
                }
            })
            .collect();
        if let Some((p, _)) = &self.plan {
            vm.send = Some(SendVm {
                what: match p.purpose {
                    Purpose::Trial => format!("在人工标过的 {} 条上试跑", p.targets),
                    Purpose::All => format!("对全部 {} 条运行", p.targets),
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
}

fn file_name(p: &str) -> String {
    Path::new(p).file_name().map_or(p.to_string(), |f| f.to_string_lossy().into_owned())
}

/// 没试跑 / 已过线 / 没过线 / 换了模型.
fn state_text(j: &Judge, model: Option<&str>) -> String {
    match &j.calibration {
        None => "没试跑".into(),
        Some(c) if !c.passed => "没过线".into(),
        Some(c) if model.is_some_and(|m| m != c.model) || c.prompt_version != PROMPT_VERSION => {
            "换了模型，要重新试跑".into()
        }
        Some(_) => "已过线".into(),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct JudgeItem {
    pub name: String,
    pub state: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TrialVm {
    pub by: String,
    pub agree: String,
    pub precision: String,
    pub recall: String,
    pub precision_bar: String,
    pub recall_bar: String,
    pub passed: bool,
    pub why: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct RowVm {
    pub title: String,
    pub path: String,
    pub human: String,
    pub answer: String,
    pub steps: String,
    pub agree: String,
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
    pub judges: Vec<JudgeItem>,
    pub at: usize,
    pub llm: bool,
    pub model: String,
    pub name: String,
    pub question: String,
    pub codes: String,
    pub trial: Option<TrialVm>,
    /// 试跑 / 对全部运行: what Enter does.
    pub next: Option<String>,
    /// 是 / 否 / 说不清 / 没判定 and how many, by this model.
    pub counts: Vec<(String, usize)>,
    pub tab: Tab,
    pub tabs: Vec<(String, usize)>,
    pub rows: Vec<RowVm>,
    pub stage: Stage,
    pub send: Option<SendVm>,
    pub progress: Option<(usize, usize)>,
    pub last: Option<String>,
    pub failed: Option<String>,
    /// 加一列, while it is being written.
    pub new: Option<NewVm>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NewVm {
    pub step: NewStep,
    pub draft: String,
    /// "失败 · fail".
    pub codes: Vec<String>,
    pub pick: usize,
    /// The label chosen for 是, by its name.
    pub yes: Option<String>,
}

impl Default for JudgeVm {
    fn default() -> Self {
        JudgeVm {
            judges: Vec::new(),
            at: 0,
            llm: false,
            model: String::new(),
            name: String::new(),
            question: String::new(),
            codes: String::new(),
            trial: None,
            next: None,
            counts: Vec::new(),
            tab: Tab::Trial,
            tabs: Vec::new(),
            rows: Vec::new(),
            stage: Stage::Idle,
            send: None,
            progress: None,
            last: None,
            failed: None,
            new: None,
        }
    }
}
