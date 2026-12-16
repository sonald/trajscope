//! Training data (06 M6-4, 01 X-2): SFT and DPO as JSONL, in the shapes TRL documents (v1.20.0,
//! <https://huggingface.co/docs/trl/dataset_formats>), one line at a time to a temporary name,
//! read back and checked before it is renamed.
//!
//! - SFT, conversational language modelling: `{"messages": [...], "meta": {...}}`, one
//!   trajectory per line. An assistant message is what one model call wrote: `content` and its
//!   `tool_calls`, each `{"id", "type": "function", "function": {"name", "arguments": {…}}}` with
//!   the arguments a JSON object (as TRL's example has them); a tool's answer is
//!   `{"role": "tool", "name", "tool_call_id", "content"}`. TRL loads tool arguments as `Json()`
//!   (or `on_mixed_types="use_json"`); every other field has one type in every line.
//! - DPO, conversational preference with an explicit prompt: `{"prompt": [...], "chosen":
//!   [...], "rejected": [...], "meta": {...}}`. The prompt is what comes before the first
//!   assistant message, and it must be the same in both samples.
//!
//! Which trajectories: the query's. Filtering by labels, judge columns or results is TQL over
//! `labels`, `judged` and `outcomes` (`outcomes | where outcome == "pass"`).
//!
//! The DPO pair rule: samples are grouped by dataset and RL group when the row has one, else by
//! dataset, task and training step. A sample ranks by what counts as its result
//! ([`crate::outcome`], a person's 改判 included): passed over not evaluated over failed; an
//! environment problem is never in a pair. Within the same result the higher reward ranks
//! higher. Chosen is the best of the group, rejected the worst; ties are broken by traj_id, and a
//! group whose best and worst rank the same gives no pair. Every group or sample that gives no
//! pair is counted by why.
//!
//! A dataset's system prompt (kept in its row file, not made an event) comes first as a
//! `system` message. Left out, and said so: thinking (no documented place in these formats).
//! Commands a dataset row wrote inside its text (SWE-agent's fenced block) stay in `content` and
//! are also `tool_calls`: those are the adapter's reading of the text, not what the model sent.
//!
//! Whether a trajectory or a pair is written is decided before anything is redacted, so the
//! redaction counts are of what was written.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tscope_analysis::redact::Redactor;
use tscope_model::Trajectory;
use tscope_store::labels::Labels;

use crate::export::{Msg, Outcome, id_of, messages, part};

/// What `describe` adds for both formats.
pub const NOTE: &str = "思考没有导出（这两种格式里没有统一的位置）；数据集里写在文字中的命令（SWE-agent 那样的）\
留在 content 里，同时写成 tool_calls，那是解析出来的，不是模型原样发出的；\
工具参数按 JSON 对象写，用 datasets 载入时按 Json 类型读\n";

/// Messages in TRL's shape; thinking is counted in `dropped`.
pub fn chat(msgs: &[Msg], dropped: &mut BTreeMap<&'static str, usize>) -> Vec<Value> {
    let mut out = Vec::new();
    for m in msgs {
        if !m.reasoning.is_empty() {
            *dropped.entry("思考").or_default() += 1;
        }
        out.push(match m.role {
            "assistant" => {
                let mut v = json!({"role": "assistant", "content": m.content});
                if !m.calls.is_empty() {
                    let calls: Vec<Value> = m
                        .calls
                        .iter()
                        .map(|(id, name, input)| {
                            json!({"id": id, "type": "function", "function": {"name": name, "arguments": arguments(input)}})
                        })
                        .collect();
                    v["tool_calls"] = Value::Array(calls);
                }
                v
            }
            "tool" => json!({
                "role": "tool",
                "name": m.call_name.clone().unwrap_or_default(),
                "tool_call_id": m.call_id.clone().unwrap_or_default(),
                "content": m.content,
            }),
            role => json!({"role": role, "content": m.content}),
        });
    }
    out
}

/// A dataset row's system prompt: its row file keeps it as a `system` record.
fn system_of(t: &Trajectory) -> Option<String> {
    if t.harness != tscope_model::Harness::Dataset {
        return None;
    }
    let text = std::fs::read_to_string(&t.path).ok()?;
    text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).find_map(|v| {
        (v["type"] == "system").then(|| v["text"].as_str().map(str::to_string)).flatten().filter(|s| !s.is_empty())
    })
}

/// The whole conversation of a trajectory: its system prompt, then its messages.
fn conversation(
    t: &Trajectory,
    mut red: Option<&mut Redactor>,
    at: &str,
    dropped: &mut BTreeMap<&'static str, usize>,
) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(sys) = system_of(t) {
        let sys = match red.as_deref_mut() {
            Some(r) => r.text(&sys, at),
            None => sys,
        };
        out.push(json!({"role": "system", "content": sys}));
    }
    let msgs = messages(t, red, at, dropped);
    out.extend(chat(&msgs, dropped));
    out
}

/// Whether the agent wrote anything (an SFT line needs an assistant message).
fn answered(t: &Trajectory) -> bool {
    use tscope_model::EventKind;
    t.events.iter().any(|e| match &e.kind {
        EventKind::AgentText { .. } | EventKind::ToolCall(_) => true,
        EventKind::Thinking { text, .. } => !text.is_empty(),
        _ => false,
    })
}

/// A call's input as a JSON object, which TRL's tool calls have.
fn arguments(input: &Value) -> Value {
    match input {
        Value::Object(_) => input.clone(),
        Value::Null => json!({}),
        other => json!({ "input": other }),
    }
}

/// What a line says about where it came from: every key in every line, null when unknown.
fn meta(t: &Trajectory, labels: Option<&Labels>) -> Value {
    let e = t.eval.as_ref();
    let o = crate::outcome::of(t, labels);
    json!({
        "traj_id": id_of(t),
        "harness": t.harness,
        "model": t.model,
        "dataset": e.map(|e| e.dataset.clone()),
        "task_id": e.and_then(|e| e.task_id.clone()),
        "group": e.and_then(|e| e.group.clone()),
        "train_step": e.and_then(|e| e.train_step),
        "reward": e.and_then(|e| e.reward),
        "advantage": e.and_then(|e| e.advantage),
        "group_derived": e.map(|e| e.group_derived),
        "outcome": o.outcome,
        "outcome_by": o.by,
        "overridden": o.overridden,
    })
}

/// Counts of what was read back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub lines: usize,
    pub messages: usize,
    pub calls: usize,
    pub results: usize,
}

/// One list of messages: roles known, `content` text, tool calls with an id, a name and object
/// arguments, each tool answer answering a call made before it (`ids` carries the calls).
fn check_messages(m: &Value, ids: &mut HashSet<String>, n: &mut Counts, what: &str) -> Result<(), String> {
    let list = m.as_array().ok_or(format!("{what} 不是数组"))?;
    for (i, m) in list.iter().enumerate() {
        let at = format!("{what} 第 {} 条", i + 1);
        let role = m["role"].as_str().unwrap_or("");
        if !["system", "user", "assistant", "tool"].contains(&role) {
            return Err(format!("{at} 的 role 不对"));
        }
        if !m["content"].is_string() {
            return Err(format!("{at} 的 content 不是文本"));
        }
        if let Some(calls) = m.get("tool_calls") {
            if role != "assistant" {
                return Err(format!("{at} 不是 assistant 却有 tool_calls"));
            }
            for c in calls.as_array().ok_or(format!("{at} 的 tool_calls 不是数组"))? {
                let id = c["id"].as_str().ok_or(format!("{at} 有调用没有 id"))?;
                if c["type"] != "function" || !c["function"]["name"].is_string() {
                    return Err(format!("{at} 有调用不是带名字的 function"));
                }
                if !c["function"]["arguments"].is_object() {
                    return Err(format!("{at} 的 arguments 不是 JSON 对象"));
                }
                ids.insert(id.to_string());
                n.calls += 1;
            }
        }
        if role == "tool" {
            let id = m["tool_call_id"].as_str().ok_or(format!("{at} 的工具结果没有 tool_call_id"))?;
            if !ids.contains(id) || !m["name"].is_string() {
                return Err(format!("{at} 的工具结果对不上前面的调用"));
            }
            n.results += 1;
        }
        n.messages += 1;
    }
    Ok(())
}

/// One SFT line's structure.
pub fn check_sft(line: &str, n: &mut Counts) -> Result<(), String> {
    let v: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
    check_messages(&v["messages"], &mut HashSet::new(), n, "messages")?;
    if !v["messages"].as_array().is_some_and(|m| m.iter().any(|m| m["role"] == "assistant")) {
        return Err("没有 assistant 消息".into());
    }
    if !v["meta"]["traj_id"].is_string() {
        return Err("meta 里没有 traj_id".into());
    }
    n.lines += 1;
    Ok(())
}

/// One DPO line's structure: a prompt with no assistant message, two completions that start
/// with one, each read after the prompt, from two different trajectories.
pub fn check_dpo(line: &str, n: &mut Counts) -> Result<(), String> {
    let v: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
    let mut ids = HashSet::new();
    check_messages(&v["prompt"], &mut ids, n, "prompt")?;
    let prompt = v["prompt"].as_array().map_or(&[][..], Vec::as_slice);
    if prompt.is_empty() || prompt.iter().any(|m| m["role"] == "assistant") {
        return Err("prompt 是空的或者有 assistant 消息".into());
    }
    for side in ["chosen", "rejected"] {
        check_messages(&v[side], &mut ids.clone(), n, side)?;
        if v[side].as_array().and_then(|m| m.first()).is_none_or(|m| m["role"] != "assistant") {
            return Err(format!("{side} 不是以 assistant 消息开头"));
        }
    }
    let (c, r) = (&v["meta"]["chosen"]["traj_id"], &v["meta"]["rejected"]["traj_id"]);
    if !c.is_string() || c == r {
        return Err("meta 里 chosen 和 rejected 不是两条轨迹".into());
    }
    n.lines += 1;
    Ok(())
}

/// The types each field took over all lines (lists as `[]`; tool arguments not looked into).
#[derive(Default)]
pub struct Shape(BTreeMap<String, BTreeSet<&'static str>>);

impl Shape {
    pub fn add(&mut self, v: &Value) {
        self.walk(v, String::new());
    }

    fn walk(&mut self, v: &Value, path: String) {
        let ty = match v {
            Value::Null => return,
            Value::Bool(_) => "bool",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            Value::Array(_) => "list",
            Value::Object(_) => "object",
        };
        self.0.entry(path.clone()).or_default().insert(ty);
        if path.ends_with(".function.arguments") {
            return;
        }
        match v {
            Value::Array(a) => a.iter().for_each(|x| self.walk(x, format!("{path}[]"))),
            Value::Object(o) => o.iter().for_each(|(k, x)| self.walk(x, format!("{path}.{k}"))),
            _ => {}
        }
    }

    /// A field that took more than one type (a columnar reader would refuse it).
    pub fn conflict(&self) -> Option<String> {
        self.0.iter().find(|(_, t)| t.len() > 1).map(|(p, t)| {
            let t: Vec<&str> = t.iter().copied().collect();
            format!("{} 有 {} 几种类型", p.trim_start_matches('.'), t.join("、"))
        })
    }
}

/// Lines written one at a time under the temporary name (none for a dry run).
struct Lines {
    tmp: Option<PathBuf>,
    w: Option<std::io::BufWriter<std::fs::File>>,
}

impl Lines {
    fn open(out: Option<&Path>) -> Result<Lines> {
        let tmp = out.map(part);
        let w = match &tmp {
            Some(p) => Some(std::io::BufWriter::new(
                std::fs::File::create(p).with_context(|| format!("写不了 {}", p.display()))?,
            )),
            None => None,
        };
        Ok(Lines { tmp, w })
    }

    fn put(&mut self, v: &Value) -> Result<()> {
        if let Some(w) = &mut self.w {
            serde_json::to_writer(&mut *w, v)?;
            w.write_all(b"\n")?;
        }
        Ok(())
    }

    /// Read back every line with `check`, check the fields' types, then rename. What was read.
    fn finish(
        self,
        out: Option<&Path>,
        rows: usize,
        check: fn(&str, &mut Counts) -> Result<(), String>,
    ) -> Result<Option<Counts>> {
        let (Some(out), Some(tmp), Some(w)) = (out, self.tmp, self.w) else { return Ok(None) };
        w.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        let fail = |why: String| -> Result<Option<Counts>> {
            let _ = std::fs::remove_file(&tmp);
            bail!("{why}：没有导出")
        };
        let mut n = Counts::default();
        let mut shape = Shape::default();
        for (i, line) in std::io::BufReader::new(std::fs::File::open(&tmp)?).lines().enumerate() {
            let line = line?;
            if let Err(e) = check(&line, &mut n) {
                return fail(format!("读回第 {} 行不合结构（{e}）", i + 1));
            }
            shape.add(&serde_json::from_str(&line)?);
        }
        if n.lines != rows {
            return fail(format!("读回 {} 行，写的是 {rows} 行", n.lines));
        }
        if let Some(c) = shape.conflict() {
            return fail(format!("读回的字段类型不一致（{c}）"));
        }
        std::fs::rename(&tmp, out)?;
        Ok(Some(n))
    }
}

/// One conversation per trajectory.
pub(crate) fn sft(
    paths: &[PathBuf],
    out: Option<&Path>,
    mut red: Option<&mut Redactor>,
    labels: Option<&Labels>,
) -> Result<Outcome> {
    let mut o = Outcome::default();
    let mut lines = Lines::open(out)?;
    for (i, p) in paths.iter().enumerate() {
        let Ok(t) = crate::open(p) else {
            o.unreadable += 1;
            continue;
        };
        if !answered(&t) {
            *o.dropped.entry("没有 agent 回答的整条轨迹").or_default() += 1;
            continue;
        }
        let chat = conversation(&t, red.as_deref_mut(), &format!("第 {} 条轨迹", i + 1), &mut o.dropped);
        lines.put(&json!({"messages": chat, "meta": meta(&t, labels)}))?;
        o.rows += 1;
    }
    if let Some(n) = lines.finish(out, o.rows, check_sft)? {
        o.checked = format!(
            "读回：{} 条对话都合 TRL 对话格式的结构，{} 条消息、{} 次工具调用、{} 个结果；除工具参数外每个字段在每行都是同一种类型",
            n.lines, n.messages, n.calls, n.results
        );
        o.written = out.map(Path::to_path_buf);
    }
    Ok(o)
}

/// Where a sample stands in its group: result first, then reward.
#[derive(Clone, Debug)]
struct Cand {
    rank: u8,
    reward: Option<f64>,
    traj: String,
    path: PathBuf,
}

impl Cand {
    /// Better first; ties by traj_id.
    fn order(a: &Cand, b: &Cand) -> std::cmp::Ordering {
        let r = |c: &Cand| c.reward.unwrap_or(f64::NEG_INFINITY);
        b.rank.cmp(&a.rank).then(r(b).total_cmp(&r(a))).then(a.traj.cmp(&b.traj))
    }

    fn same(a: &Cand, b: &Cand) -> bool {
        a.rank == b.rank && a.reward.unwrap_or(f64::NEG_INFINITY) == b.reward.unwrap_or(f64::NEG_INFINITY)
    }
}

/// The group a sample is in (its name for `meta`), or why it is in none.
fn group_of(t: &Trajectory) -> Result<String, &'static str> {
    let e = t.eval.as_ref().ok_or("不是数据集里的样本")?;
    match (&e.group, &e.task_id) {
        (Some(g), _) => Ok(format!("{} · 组 {g}", e.dataset)),
        (None, Some(task)) => Ok(match e.train_step {
            Some(s) => format!("{} · {task} · 第 {s} 步", e.dataset),
            None => format!("{} · {task}", e.dataset),
        }),
        (None, None) => Err("没有组也没有题目"),
    }
}

/// The best and the worst sample of each group.
pub(crate) fn dpo(
    paths: &[PathBuf],
    out: Option<&Path>,
    mut red: Option<&mut Redactor>,
    labels: Option<&Labels>,
) -> Result<Outcome> {
    let mut o = Outcome::default();
    let mut groups: BTreeMap<String, Vec<Cand>> = BTreeMap::new();
    for p in paths {
        let Ok(t) = crate::open(p) else {
            o.unreadable += 1;
            continue;
        };
        let g = match group_of(&t) {
            Ok(g) => g,
            Err(why) => {
                *o.unpaired.entry(why).or_default() += 1;
                continue;
            }
        };
        let result = crate::outcome::of(&t, labels).outcome;
        let reward = t.eval.as_ref().and_then(|e| e.reward);
        let rank = match result {
            Some("infra") => {
                *o.unpaired.entry("环境问题的样本").or_default() += 1;
                continue;
            }
            Some("pass") => 2,
            Some(_) => 0,
            None if reward.is_none() => {
                *o.unpaired.entry("没有结果也没有奖励的样本").or_default() += 1;
                continue;
            }
            None => 1,
        };
        groups.entry(g).or_default().push(Cand { rank, reward, traj: id_of(&t), path: p.clone() });
    }
    let mut lines = Lines::open(out)?;
    for (g, mut cands) in groups {
        if cands.len() < 2 {
            *o.unpaired.entry("只有一条样本的组").or_default() += 1;
            continue;
        }
        cands.sort_by(Cand::order);
        let (best, worst) = (&cands[0], &cands[cands.len() - 1]);
        if Cand::same(best, worst) {
            *o.unpaired.entry("结果和奖励都一样的组").or_default() += 1;
            continue;
        }
        let (Ok(c), Ok(r)) = (crate::open(&best.path), crate::open(&worst.path)) else {
            o.unreadable += 1;
            continue;
        };
        let split = |mut chat: Vec<Value>| {
            let first = chat.iter().position(|m| m["role"] == "assistant").unwrap_or(chat.len());
            let rest = chat.split_off(first);
            (chat, rest)
        };
        // Whether it is a pair is decided on the text as it is; only a pair is redacted.
        let plain = |t: &Trajectory| split(conversation(t, None, "", &mut BTreeMap::new()));
        let ((prompt, chosen), (prompt_r, rejected)) = (plain(&c), plain(&r));
        if prompt != prompt_r {
            *o.unpaired.entry("题面不一样的组").or_default() += 1;
            continue;
        }
        if prompt.is_empty() || chosen.is_empty() || rejected.is_empty() {
            *o.unpaired.entry("缺题面或者缺 agent 回答的组").or_default() += 1;
            continue;
        }
        let at = format!("第 {} 对", o.rows + 1);
        let (prompt, chosen) = split(conversation(&c, red.as_deref_mut(), &at, &mut o.dropped));
        let (_, rejected) = split(conversation(&r, red.as_deref_mut(), &at, &mut o.dropped));
        let meta = json!({"group": g, "chosen": meta(&c, labels), "rejected": meta(&r, labels)});
        lines.put(&json!({"prompt": prompt, "chosen": chosen, "rejected": rejected, "meta": meta}))?;
        o.rows += 1;
    }
    if let Some(n) = lines.finish(out, o.rows, check_dpo)? {
        o.checked = format!(
            "读回：{} 对都合 TRL 偏好数据的结构（prompt、chosen、rejected），chosen 和 rejected 来自两条轨迹；除工具参数外每个字段在每行都是同一种类型",
            n.lines
        );
        o.written = out.map(Path::to_path_buf);
    }
    Ok(o)
}
