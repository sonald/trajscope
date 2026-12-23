//! 问这条会话 and 回合摘要 in the reader (05 M5-6, 01 LLM-2, LLM-5; boards Ask-send,
//! Ask-answer). One state machine for both front ends, held by [`crate::nav::ReaderNav`]:
//!
//! closed → typing → (confirm: the manifest) → waiting → answer, or failed.
//!
//! Nothing is sent from a key: the reader hands out a [`Work`] the front end runs off the
//! key path (a thread, a background task) and gives the result back with
//! [`crate::nav::ReaderNav::work_done`]. When a reader opens, a [`Work`] that only looks in
//! the cache brings back the turn summaries asked for before.

use std::path::PathBuf;

use anyhow::Result;
use serde::Serialize;
use tscope_analysis::llm::{self, Answer, Cache, Http, Job, Manifest};
use tscope_model::Trajectory;

use crate::llm::{Keys, Settings};

/// What the reader needs to offer the LLM features: given only when they are on and a key
/// was set ([`Settings::ready`]).
#[derive(Clone, Debug)]
pub struct LlmCtx {
    pub settings: Settings,
    /// The config folder, to save "这个项目以后不用再问".
    pub config: PathBuf,
    /// The index folder, where the cache is.
    pub data: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AskKind {
    Question,
    Summaries,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Typing,
    Confirm,
    Waiting,
    Answer,
    Failed,
}

/// The right-hand panel.
#[derive(Clone, Debug)]
pub struct AskPanel {
    pub kind: AskKind,
    /// The box's text while typing.
    pub draft: String,
    /// What was asked (shown as 你问).
    pub asked: String,
    pub stage: Stage,
    pub manifest: Option<Manifest>,
    /// "这个项目以后不用再问" is ticked.
    pub never_again: bool,
    pub answer: Option<Answer>,
    pub failed: Option<String>,
}

impl AskPanel {
    pub fn typing() -> AskPanel {
        AskPanel {
            kind: AskKind::Question,
            draft: String::new(),
            asked: String::new(),
            stage: Stage::Typing,
            manifest: None,
            never_again: false,
            answer: None,
            failed: None,
        }
    }
}

/// The prompt of 回合摘要; its version is part of the cache key.
pub fn summaries_job() -> Job {
    Job {
        prompt_version: "turns-1".into(),
        system: "你帮人读懂一条编程智能体的工作记录。只写记录里有的。".into(),
        question: "按回合概括这条会话：每个回合一条结论，以“第 N 回合：”开头，写这个回合要做什么、做了什么、结果怎样，一两句话；依据写这个回合里关键的事件序号。".into(),
    }
}

pub const SUMMARIES_ASKED: &str = "回合摘要";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkKind {
    /// Send (or answer from the cache).
    Send,
    /// Only look in the cache.
    Lookup,
}

static NEXT_WORK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// An id no other request in this process has.
pub(crate) fn next_work_id() -> u64 {
    NEXT_WORK.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// A request to run off the key path.
pub struct Work {
    pub id: u64,
    pub kind: WorkKind,
    pub ask: AskKind,
    settings: Settings,
    data: PathBuf,
    traj: Trajectory,
    job: Job,
}

impl Work {
    pub(crate) fn new(id: u64, kind: WorkKind, ask: AskKind, ctx: &LlmCtx, traj: &Trajectory, job: Job) -> Work {
        Work { id, kind, ask, settings: ctx.settings.clone(), data: ctx.data.clone(), traj: traj.clone(), job }
    }

    /// Run it (blocking: minutes for a long answer). The key is read here, not on the key path.
    pub fn run(self, http: &dyn Http, keys: &dyn Keys) -> Done {
        let result = (|| -> Result<Option<Answer>> {
            let pieces = crate::llm::pieces(&self.traj);
            let path = crate::llm::cache_path(&self.data);
            match self.kind {
                WorkKind::Lookup => {
                    let cache = Cache::open(&path)?;
                    Ok(llm::lookup(&self.settings.provider, &self.job, &pieces, &cache))
                }
                WorkKind::Send => {
                    let key = crate::llm::key(&self.settings, keys)?;
                    let mut cache = Cache::open(&path)?;
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.as_millis() as i64);
                    let a = llm::ask(http, &self.settings.provider, &key, &mut cache, &self.job, &pieces, now)?;
                    if !a.cached {
                        let feature = match self.ask {
                            AskKind::Question => crate::spend::Feature::Ask,
                            AskKind::Summaries => crate::spend::Feature::Summaries,
                        };
                        crate::spend::record(&self.data, feature, a.usage.input, a.usage.output, a.cost, now);
                    }
                    Ok(Some(a))
                }
            }
        })();
        Done { id: self.id, kind: self.kind, ask: self.ask, result: result.map_err(|e| format!("{e:#}")) }
    }
}

/// What came back.
pub struct Done {
    pub id: u64,
    pub kind: WorkKind,
    pub ask: AskKind,
    pub result: Result<Option<Answer>, String>,
}

/// A claim as drawn: its text and where its grounds are (回合.步).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ClaimVm {
    pub text: String,
    pub cites: Vec<CiteVm>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CiteVm {
    pub seq: u32,
    /// `3.5` (turn 3, step 5), `第 3 回合` for a turn's message, `#12` otherwise.
    pub label: String,
}

/// The panel as drawn.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AskVm {
    pub kind: AskKind,
    pub stage: Stage,
    pub draft: String,
    pub asked: String,
    /// The confirm box: one line of what, where and how much, then one per request.
    pub send: Option<SendVm>,
    pub never_again: bool,
    /// "模型写的 · claude-opus-5-5"
    pub by: Option<String>,
    pub claims: Vec<ClaimVm>,
    pub cost: Option<String>,
    pub failed: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SendVm {
    pub summary: String,
    /// 大小: "约 26,700 token · 最多 $0.09".
    pub size: String,
    /// 发给: "api.anthropic.com · claude-opus-5-5".
    pub to: String,
    pub parts: Vec<String>,
    /// Can be sent (nothing too big for the model).
    pub ok: bool,
}

pub fn send_vm(m: &Manifest) -> SendVm {
    let mut parts: Vec<String> = m
        .chunks
        .iter()
        .map(|c| {
            let turns = if c.turns.0 == c.turns.1 {
                format!("第 {} 回合", c.turns.0)
            } else {
                format!("第 {}–{} 回合", c.turns.0, c.turns.1)
            };
            let rounds = c.rounds.map_or(String::new(), |r| format!("第 {}–{} 轮", r.0 + 1, r.1 + 1));
            format!("{turns}{rounds}：{} 个事件，命令和完整输出，约 {} token", c.events, c.tokens)
        })
        .collect();
    if m.combine {
        parts.push("再请求一次，把各段的结论合起来".into());
    }
    for (turn, round, n) in &m.too_big {
        parts.push(format!("第 {turn} 回合第 {} 轮约 {n} token，单独一次也放不进，不能发送", round + 1));
    }
    SendVm {
        summary: m.summary(),
        size: m.size(),
        to: format!("{} · {}", m.host(), m.model),
        parts,
        ok: m.too_big.is_empty(),
    }
}

/// "$0.0123", or "价格未知".
pub fn cost_text(a: &Answer) -> String {
    let c = a.cost.map_or("价格未知".to_string(), |c| format!("${c:.4}"));
    format!("{} 输入 + {} 输出 token · {c}{}", a.usage.input, a.usage.output, if a.cached { " · 缓存" } else { "" })
}
