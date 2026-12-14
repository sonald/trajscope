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

/// Room for one answer: a verdict and a sentence or two.
const MAX_OUTPUT: u64 = 1024;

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
    let mut by: HashMap<u64, (String, bool, bool)> = HashMap::new();
    for l in Labels::read(data)?.list(None)?.into_iter().filter(|l| l.seq.is_none()) {
        let e = by.entry(l.traj).or_insert((l.path.clone(), false, false));
        if l.code == j.yes_code {
            e.1 = true;
        } else if l.code == j.no_code {
            e.2 = true;
        }
    }
    // Where the file is now (the label keeps where it was when labelled).
    let now_at: HashMap<u64, String> = match crate::index::open_store_reader(data) {
        Ok(store) => store.all_trajectories()?.into_iter().map(|t| (t.traj_id, t.path)).collect(),
        Err(_) => HashMap::new(),
    };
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
                            let refused =
                                matches!(e.downcast_ref::<Failed>(), Some(Failed::Refused(_) | Failed::CutOff));
                            let msg = format!("{e:#}");
                            (Verdict::Undecided, Vec::new(), msg.clone(), None, (!refused).then_some(msg))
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
    let judges = Judges::read(data)?;
    let mut out = Vec::new();
    for t in trial_targets(data, j)? {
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
