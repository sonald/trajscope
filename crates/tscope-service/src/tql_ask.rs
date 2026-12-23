//! 06 M6-6 用一句话问: on the stats page and the review queue, a sentence becomes a TQL query
//! put into the page's query box. It is shown, can be edited, and runs only on Enter (the
//! box's own key); this module never runs it.
//!
//! closed → typing → (confirm: what is sent, to whom) → waiting → the box, or failed.
//!
//! What is sent: the sentence, the TQL rules and the column names. Nothing from any
//! trajectory. Like the reader's 问这条会话 it goes through [`crate::llm`]'s settings and its
//! send confirmation ("以后不用再问" is kept per place: [`PLACE`]).

use anyhow::Result;
use serde::Serialize;
use tscope_analysis::llm::{self, Http};

use crate::ask::{LlmCtx, SendVm};
use crate::llm::Keys;

/// Where "以后不用再问" is kept for these requests.
pub const PLACE: &str = "tql:用一句话问";
/// The prompt's version (part of what a request is).
pub const PROMPT_VERSION: &str = "tql-1";
/// At most this many tokens of answer: the query is one line, but a model that thinks first
/// counts its thinking here too.
const MAX_OUTPUT: u64 = 4_000;

/// Which box the query goes to: it decides what the query may be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// 统计页: only `| where …` over sessions.
    Stats,
    /// 审查队列: trajectories, with `traj_id`, `path`, `title`.
    Review,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Typing,
    Confirm,
    Waiting,
    /// The query came back: shown, to put in the page's box (Enter) or ask again (Tab).
    Answered,
    Failed,
}

/// The modal box.
#[derive(Clone, Debug)]
pub struct TqlAsk {
    pub target: Target,
    pub draft: String,
    pub asked: String,
    pub stage: Stage,
    pub never_again: bool,
    pub failed: Option<String>,
    /// What came back, while it is shown.
    pub generated: Option<Generated>,
    work: Option<TqlWork>,
    awaited: Option<u64>,
    ctx: LlmCtx,
}

/// What a key did.
#[derive(Debug, PartialEq)]
pub enum KeyOut {
    Used,
    /// Not a key of the box (typing: a character to add with [`TqlAsk::text`]).
    Unused,
    Close,
    /// Put this query in the page's box (not run) and close.
    Put(Generated),
}

/// A query came back: put it in the box. `problem` says why it would not run, when it would not.
#[derive(Clone, Debug, PartialEq)]
pub struct Generated {
    pub tql: String,
    pub problem: Option<String>,
    /// "输入 812 + 输出 40 token · $0.0040".
    pub cost: String,
}

impl TqlAsk {
    pub fn new(target: Target, ctx: LlmCtx) -> TqlAsk {
        TqlAsk {
            target,
            draft: String::new(),
            asked: String::new(),
            stage: Stage::Typing,
            never_again: false,
            failed: None,
            generated: None,
            work: None,
            awaited: None,
            ctx,
        }
    }

    pub fn text(&mut self, s: &str) {
        if self.stage == Stage::Typing {
            self.draft.push_str(s);
        }
    }

    pub fn key(&mut self, k: &str) -> KeyOut {
        match (self.stage, k) {
            (Stage::Typing, "escape") => return KeyOut::Close,
            (Stage::Typing, "backspace") => {
                self.draft.pop();
            }
            (Stage::Typing, "enter") => {
                let q = self.draft.trim().to_string();
                if q.is_empty() {
                    return KeyOut::Used;
                }
                self.asked = q;
                self.failed = None;
                if self.ctx.settings.must_confirm(PLACE) {
                    self.stage = Stage::Confirm;
                } else {
                    self.send();
                }
            }
            (Stage::Typing, _) => return KeyOut::Unused,
            (Stage::Confirm, "enter" | "y") => {
                if self.never_again && !self.ctx.settings.confirmed.iter().any(|c| c == PLACE) {
                    self.ctx.settings.confirm(PLACE);
                    // Kept for next time; the send goes ahead even if the file cannot be written.
                    let mut saved =
                        crate::llm::Settings::load(&self.ctx.config).unwrap_or_else(|_| self.ctx.settings.clone());
                    saved.confirm(PLACE);
                    let _ = saved.save(&self.ctx.config);
                }
                self.send();
            }
            (Stage::Confirm, "escape" | "n") => self.stage = Stage::Typing,
            (Stage::Confirm, "space" | " " | "x") => self.never_again = !self.never_again,
            // Waiting: Esc gives up on the answer (the request itself is not stopped).
            (Stage::Waiting, "escape") => return KeyOut::Close,
            (Stage::Answered, "enter") => {
                if let Some(g) = self.generated.take() {
                    return KeyOut::Put(g);
                }
                return KeyOut::Close;
            }
            (Stage::Answered, "tab") => {
                self.stage = Stage::Typing;
                self.draft = self.asked.clone();
                self.generated = None;
            }
            (Stage::Answered, "escape") => return KeyOut::Close,
            (Stage::Failed, "enter") => {
                self.stage = Stage::Typing;
                self.draft = self.asked.clone();
            }
            (Stage::Failed, "escape") => return KeyOut::Close,
            _ => {}
        }
        KeyOut::Used
    }

    fn send(&mut self) {
        let id = crate::ask::next_work_id();
        self.stage = Stage::Waiting;
        self.awaited = Some(id);
        self.work = Some(TqlWork {
            id,
            settings: self.ctx.settings.clone(),
            data: self.ctx.data.clone(),
            question: self.asked.clone(),
            target: self.target,
        });
    }

    /// The request to run off the key path, once.
    pub fn take_work(&mut self) -> Option<TqlWork> {
        self.work.take()
    }

    /// What came back: shown in the box (Enter puts it in the page's box); a failure stays too.
    pub fn work_done(&mut self, d: TqlDone) {
        if self.awaited != Some(d.id) || self.stage != Stage::Waiting {
            return;
        }
        self.awaited = None;
        match d.result {
            Ok(g) => {
                self.stage = Stage::Answered;
                self.generated = Some(g);
            }
            Err(e) => {
                self.stage = Stage::Failed;
                self.failed = Some(e);
            }
        }
    }

    pub fn vm(&self) -> TqlAskVm {
        let help = match self.stage {
            Stage::Typing => "Enter 生成查询 · Esc 取消",
            Stage::Confirm => "Enter 发送 · 空格 以后不用再问 · Esc 返回",
            Stage::Waiting => "正在生成查询… · Esc 不等了",
            Stage::Answered => "Enter 放进查询框 · Tab 再问一句 · Esc 关掉",
            Stage::Failed => "Enter 改一改再问 · Esc 关闭",
        };
        let page = match self.target {
            Target::Stats => "统计页",
            Target::Review => "审查页",
        };
        TqlAskVm {
            stage: self.stage,
            draft: self.draft.clone(),
            asked: self.asked.clone(),
            send: (self.stage == Stage::Confirm)
                .then(|| send_vm(&self.ctx.settings.provider, &self.asked, self.target)),
            card: (self.stage == Stage::Confirm)
                .then(|| send_card(&self.ctx.settings.provider, &self.asked, self.target, self.never_again)),
            never_again: self.never_again,
            failed: self.failed.clone(),
            tql: self.generated.as_ref().map(|g| g.tql.clone()).unwrap_or_default(),
            answer_note: match &self.generated {
                Some(g) => match &g.problem {
                    Some(p) => format!("模型写的查询还不能运行：{p}。放进{page}的查询框改好再运行（{}）", g.cost),
                    None => format!("模型写的查询，放进{page}的查询框，你看过再按 Enter 运行（{}）", g.cost),
                },
                None => String::new(),
            },
            help: help.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TqlAskVm {
    pub stage: Stage,
    pub draft: String,
    pub asked: String,
    pub send: Option<SendVm>,
    /// The confirm box as 发给模型之前 draws it.
    pub card: Option<crate::send_card::SendCard>,
    pub never_again: bool,
    pub failed: Option<String>,
    /// Answered: the query that came back, and what to do with it.
    pub tql: String,
    pub answer_note: String,
    pub help: String,
}

/// 发给模型之前 for one sentence: one request, its size, where, and what it carries.
pub fn send_card(p: &llm::Provider, question: &str, target: Target, remember: bool) -> crate::send_card::SendCard {
    let (system, user) = prompt(question, target);
    let tokens = llm::estimate(&system) + llm::estimate(&user);
    let host = p
        .endpoint()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or("")
        .to_string();
    crate::send_card::SendCard {
        figures: crate::send_card::figures(
            ("1".into(), "次请求", "用一句话问".into()),
            tokens,
            p.cost(tokens, MAX_OUTPUT),
            &host,
            &p.model,
        ),
        each: "发：你的这句话，和 TQL 的写法、每个起点的列名。不含任何轨迹、会话的内容。".into(),
        first: vec![
            format!("你问：{}", crate::send_card::short(question, 40)),
            "TQL：起点、| where、| sort、| select 的写法和例子".into(),
            "列名：started_at、n_tool_errors、cost_usd……".into(),
        ],
        note: String::new(),
        remember: Some(remember),
        blocked: String::new(),
    }
}

/// The confirm box: what goes out, to whom, for how much at most.
pub fn send_vm(p: &llm::Provider, question: &str, target: Target) -> SendVm {
    let (system, user) = prompt(question, target);
    let tokens = llm::estimate(&system) + llm::estimate(&user);
    let cost = p.cost(tokens, MAX_OUTPUT).map_or("价格未知".to_string(), |c| format!("最多 ${c:.3}"));
    let manifest = llm::Manifest {
        service: p.endpoint(),
        model: p.model.clone(),
        prompt_version: PROMPT_VERSION.into(),
        question: question.into(),
        chunks: Vec::new(),
        combine: false,
        tokens_in: tokens,
        tokens_out_max: MAX_OUTPUT,
        cost_max: None,
        too_big: Vec::new(),
    };
    SendVm {
        summary: format!(
            "发给 {} 的 {}：1 次请求，约 {} token（估计），{cost}",
            manifest.host(),
            p.model,
            llm::thousands(tokens)
        ),
        size: format!("约 {} token · {cost}", llm::thousands(tokens)),
        to: format!("{} · {}", manifest.host(), p.model),
        parts: vec![format!("你的这句话：{question}"), "TQL 的写法和每个起点的列名（不含任何轨迹、会话的内容）".into()],
        ok: true,
    }
}

/// The request: instructions (TQL and the box's rules) and the sentence.
pub fn prompt(question: &str, target: Target) -> (String, String) {
    let rule = match target {
        Target::Stats => {
            "这个查询给统计页用：它从 trajectories 选出要统计的会话，只能写 `| where 条件`\
             （可以有几个 where），不能写 group、agg、select、sort、take、derive。"
        }
        Target::Review => {
            "这个查询给审查队列用：结果里要有 traj_id、path、title 三列，一行一条轨迹，按要审查的顺序排。\
             一般写成 `| where parent_traj_id == null and 条件 | sort -started_at, path | select traj_id, path, title`。"
        }
    };
    let system = format!(
        "你把一句话翻译成 TrajScope 的 TQL 查询。{rule}\n\
         只回答一个查询，写在一行里；不要解释，不要代码块，不要 SQL。说不清的地方按最常见的意思写。\n\n{}",
        crate::mcp::tql_reference()
    );
    (system, format!("这句话：{question}"))
}

/// The query in an answer: code fences and a leading "TQL:" taken off, lines joined, `#`
/// comments dropped.
pub fn extract(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("```"))
        .map(|l| l.split(" #").next().unwrap_or(l).trim())
        .filter(|l| !l.starts_with('#'))
        .collect();
    let q = lines.join(" ");
    let q = q.trim().trim_matches('`').trim();
    let q = q.strip_prefix("TQL:").or_else(|| q.strip_prefix("TQL：")).unwrap_or(q).trim();
    q.to_string()
}

/// Why a query would not run in this box, if it would not.
pub fn problem(tql: &str, target: Target, now: i64) -> Option<String> {
    let sql = match tscope_query::tql::compile(tql, now) {
        Ok(s) => s,
        Err(e) => return Some(format!("{e:#}")),
    };
    match target {
        Target::Stats if !sql.contains("SELECT * FROM s0") || sql.contains("GROUP BY") => {
            Some("统计页的查询只能写 where".into())
        }
        Target::Review if !tql.contains("traj_id") && tql.contains("select") => Some("结果里要有 traj_id".into()),
        _ => None,
    }
}

/// A request to run off the key path.
#[derive(Clone, Debug)]
pub struct TqlWork {
    pub id: u64,
    settings: crate::llm::Settings,
    /// The index folder: what was spent is written there.
    data: std::path::PathBuf,
    question: String,
    target: Target,
}

pub struct TqlDone {
    pub id: u64,
    pub result: Result<Generated, String>,
}

impl TqlWork {
    /// Send it (blocking). The key is read here, not on the key path.
    pub fn run(self, http: &dyn Http, keys: &dyn Keys) -> TqlDone {
        let result = (|| -> Result<Generated> {
            let key = crate::llm::key(&self.settings, keys)?;
            let mut p = self.settings.provider.clone();
            p.max_output = MAX_OUTPUT;
            let (system, user) = prompt(&self.question, self.target);
            let (text, _model, usage) = llm::complete(http, &p, &key, &system, &user)?;
            let tql = extract(&text);
            if tql.is_empty() {
                anyhow::bail!("模型没有写出查询");
            }
            let now =
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
            let usd = p.cost(usage.input, usage.output);
            crate::spend::record(&self.data, crate::spend::Feature::Tql, usage.input, usage.output, usd, now);
            let c = usd.map_or("价格未知".to_string(), |c| format!("${c:.4}"));
            Ok(Generated {
                problem: problem(&tql, self.target, now),
                tql,
                cost: format!("输入 {} + 输出 {} token · {c}", usage.input, usage.output),
            })
        })();
        TqlDone { id: self.id, result: result.map_err(|e| format!("{e:#}")) }
    }
}
