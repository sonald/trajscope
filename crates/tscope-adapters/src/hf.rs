//! Dataset rows to trajectories (05 M3-1, 02 §4.2): a mapping (`mapping.toml`) says where a
//! row keeps its steps and how it was scored; [`convert`] turns one row into one or more
//! trajectories in the normalised form [`crate::dataset`] reads.
//!
//! Field paths are dotted keys into the row (`reward_dict.file_reward`). A string met on the
//! way that holds JSON is parsed (columns stored as JSON strings). A reward can be one path or
//! a sum (`a + b + c`); a missing or null value stays missing, a boolean is 1 or 0.
//!
//! Shapes of the steps:
//! - `openai_messages`: `role` / `content` / `tool_calls` / `tool_call_id`; content a string or
//!   a list of `{type, text}` parts; arguments a JSON string or an object.
//! - `events`: a normalised event list (`prompt`, `assistant_message`, `tool_call`,
//!   `tool_result`, `final_message`, …), as nebius' SWE-rebench leaderboard writes it.
//! - `text_actions`: messages whose actions are written in the text (SWE-agent: the last fenced
//!   block; terminus: a JSON object with `commands`); the next user message is the output.
//!   A message whose action cannot be found stays text.
//! - `multi_sample`: one row, several answers to one prompt: each answer is a trajectory of its
//!   own, all in one group.
//! - `prompt_completion`: RL dumps (06 M6-7): a prompt and a completion, each a string (verl,
//!   TRL before 1.15) or a list of `openai_messages`.
//! - `episodes`: verifiers v1 Episodes (`vf-run`'s `traces.jsonl`, prime-rl's trace stream):
//!   one row, one trajectory per agent trace. A trace is a tree of messages (`nodes`, each with
//!   its `parent`); the trajectory is the branch that ends at the last node (`Trace.messages`,
//!   the last of `Trace.branches`), and a note at its start says how many branches there were,
//!   how many messages are on the others, and which branches the advantage credits when that
//!   is another one. Reward:
//!   each named reward's `score × weight` is a part, their sum the reward; none scored, no
//!   reward. A trace that is not `ok`, timed out, or `dropped` (left out of training) is a
//!   problem of the environment. The training step is the one that dispatched it
//!   (`run.work.step`, train work only); `info.advantage` is the trainer's (prime-rl writes it
//!   in an update, which the importer folds into `info` first).
//!
//! RL dumps also use (06 M6-7):
//! - `reward_parts = "*"`: every number at the top of the row that no other field takes, except
//!   timings (`…_ms`) and advantages (`advantage…`): verifiers and TRL write each reward function as a column of its own.
//! - `reward = "sum"`: the parts added up, missing ones left out (TRL keeps no total and no
//!   weights; its default weight is 1 and it adds with nansum).
//! - `derive_group`: with no group in the row, samples of the same prompt at the same training
//!   step are one group (and, with no task, one task); the trajectory says the group was derived.
//! - `group_cut = n`: the group is the value without its last `n` `_`-separated parts (verl's
//!   `uid` is `{group}_{session}_{index}`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    /// The preset's name (`nebius/SWE-agent-trajectories`).
    pub name: String,
    /// Columns that all being there picks this preset for a file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sniff: Vec<String>,
    #[serde(default)]
    pub fields: Fields,
    pub steps: Steps,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Fields {
    pub task_id: Option<String>,
    pub model: Option<String>,
    /// A path, or paths joined with `+`.
    pub reward: Option<String>,
    /// An object of numbers: each is a part of the reward.
    pub reward_parts: Option<String>,
    /// Reward at or above which a sample passed.
    pub pass_at: Option<f64>,
    pub resolved: Option<String>,
    pub exit_status: Option<String>,
    pub group: Option<String>,
    pub sample: Option<String>,
    pub train_step: Option<String>,
    /// The RL trainer's advantage for the sample (06 M6-7).
    pub advantage: Option<String>,
    /// With no group: samples of the same prompt and step are one (06 M6-7).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub derive_group: bool,
    /// Drop this many `_`-separated parts from the end of the group's value.
    pub group_cut: Option<usize>,
    pub patch: Option<String>,
    pub eval_log: Option<String>,
    /// Endings (`exit_status` values, matched exactly) that are problems of the environment
    /// (06 M6-15): such samples are counted apart, not as failures.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub infra: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Steps {
    /// Default `openai_messages`.
    #[serde(default)]
    pub shape: Shape,
    /// Where the list of steps is.
    pub column: String,
    /// `text_actions`: the key of each message's text and role (default `content`, `role`).
    pub text: Option<String>,
    pub role: Option<String>,
    /// `multi_sample`: the prompt, and the list of each sample's verdict (true / false / null).
    pub prompt: Option<String>,
    pub verdicts: Option<String>,
    /// `text_actions`: whether a step whose output says it failed (a traceback, `XxxError:`, …)
    /// counts as one that reported an error. Such errors are marked `guessed` (12-24 1C: drawn
    /// apart from errors the record states). On unless turned off; written only when off.
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub guess_errors: bool,
}

impl Default for Steps {
    fn default() -> Steps {
        Steps {
            shape: Shape::default(),
            column: String::new(),
            text: None,
            role: None,
            prompt: None,
            verdicts: None,
            guess_errors: true,
        }
    }
}

fn on() -> bool {
    true
}

fn is_on(b: &bool) -> bool {
    *b
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    #[default]
    OpenaiMessages,
    Events,
    TextActions,
    MultiSample,
    PromptCompletion,
    Episodes,
}

/// The presets that ship with the app (05 M3-1).
pub const PRESETS: [&str; 6 + RL_PRESETS] = [
    include_str!("../presets/nebius-swe-agent.toml"),
    include_str!("../presets/nebius-swe-rebench-leaderboard.toml"),
    include_str!("../presets/swe-gym-openhands.toml"),
    include_str!("../presets/codescout-rollouts.toml"),
    include_str!("../presets/agenttrove.toml"),
    include_str!("../presets/openr1-math.toml"),
    include_str!("../presets/rl-trl-grpo.toml"),
    include_str!("../presets/rl-verifiers-eval.toml"),
    include_str!("../presets/rl-verifiers-eval-v015.toml"),
    include_str!("../presets/rl-verl-dump.toml"),
    include_str!("../presets/rl-verifiers-episodes.toml"),
];

/// How many of the presets are RL dumps (06 M6-7).
pub const RL_PRESETS: usize = 5;

pub fn presets() -> Vec<Mapping> {
    PRESETS.iter().map(|p| toml::from_str(p).expect("a preset that parses")).collect()
}

/// The preset whose columns a row has (the first that matches).
pub fn sniff(row: &Value) -> Option<Mapping> {
    presets().into_iter().find(|m| !m.sniff.is_empty() && m.sniff.iter().all(|c| get(row, c).is_some()))
}

/// One trajectory in the normalised form: its first record, then one record per event.
#[derive(Clone, Debug, PartialEq)]
pub struct Normalised {
    /// 0 for a row that is one trajectory; the sample's index for `multi_sample`.
    pub sample: Option<u32>,
    pub records: Vec<Value>,
}

impl Normalised {
    /// The file's text: one record per line.
    pub fn to_jsonl(&self) -> String {
        self.records.iter().map(|r| r.to_string() + "\n").collect()
    }
}

/// The value at a dotted path, parsing JSON strings met on the way. A path segment that is a
/// number indexes a list.
pub fn get<'a>(row: &'a Value, path: &str) -> Option<std::borrow::Cow<'a, Value>> {
    use std::borrow::Cow;
    let mut cur: Cow<'a, Value> = Cow::Borrowed(row);
    for key in path.split('.').filter(|k| !k.is_empty()) {
        if let Value::String(s) = cur.as_ref()
            && let Ok(v @ (Value::Object(_) | Value::Array(_))) = serde_json::from_str::<Value>(s)
        {
            cur = Cow::Owned(v);
        }
        cur = match cur {
            Cow::Borrowed(v) => Cow::Borrowed(match v {
                Value::Object(o) => o.get(key)?,
                Value::Array(a) => a.get(key.parse::<usize>().ok()?)?,
                _ => return None,
            }),
            Cow::Owned(v) => Cow::Owned(match v {
                Value::Object(mut o) => o.remove(key)?,
                Value::Array(mut a) => {
                    let i = key.parse::<usize>().ok()?;
                    if i < a.len() { a.swap_remove(i) } else { return None }
                }
                _ => return None,
            }),
        };
    }
    if cur.is_null() {
        return None;
    }
    // A JSON string at the end is parsed too (a list or object stored as text).
    if let Value::String(s) = cur.as_ref()
        && let Ok(v @ (Value::Object(_) | Value::Array(_))) = serde_json::from_str::<Value>(s)
    {
        return Some(Cow::Owned(v));
    }
    Some(cur)
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn text_of(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// A reward path or sum; None when any part is missing.
fn reward(row: &Value, spec: &str) -> Option<f64> {
    spec.split('+').map(|p| get(row, p.trim()).and_then(|v| number(&v))).sum()
}

/// One row to its trajectories. `dataset` names where it came from, `row` is its index.
pub fn convert(row: &Value, m: &Mapping, dataset: &str, row_idx: u64) -> Vec<Normalised> {
    let f = &m.fields;
    let s = |p: &Option<String>| p.as_deref().and_then(|p| get(row, p)).and_then(|v| text_of(&v));
    let mut head = Map::new();
    head.insert("type".into(), "trajectory".into());
    head.insert("version".into(), 1.into());
    head.insert("dataset".into(), dataset.into());
    head.insert("row".into(), row_idx.into());
    head.insert("preset".into(), m.name.clone().into());
    let group = s(&f.group).map(|g| match f.group_cut {
        Some(n) => {
            let parts: Vec<&str> = g.split('_').collect();
            if parts.len() > n { parts[..parts.len() - n].join("_") } else { g }
        }
        None => g,
    });
    for (k, v) in
        [("task_id", s(&f.task_id)), ("model", s(&f.model)), ("exit_status", s(&f.exit_status)), ("group", group)]
    {
        if let Some(v) = v {
            head.insert(k.into(), v.into());
        }
    }
    let parts: Option<Map<String, Value>> = match f.reward_parts.as_deref() {
        Some("*") => Some(rest_numbers(row, f)),
        Some(p) => match get(row, p).as_deref() {
            Some(Value::Object(o)) => {
                Some(o.iter().filter_map(|(k, v)| number(v).map(|x| (k.clone(), json!(x)))).collect())
            }
            _ => None,
        },
        None => None,
    };
    let total = match f.reward.as_deref() {
        Some("sum") => parts.as_ref().filter(|p| !p.is_empty()).map(|p| p.values().filter_map(Value::as_f64).sum()),
        Some(p) => reward(row, p),
        None => None,
    };
    if let Some(r) = total {
        head.insert("reward".into(), json!(r));
    }
    if let Some(nums) = parts.filter(|p| !p.is_empty()) {
        head.insert("reward_parts".into(), Value::Object(nums));
    }
    if let Some(a) = f.advantage.as_deref().and_then(|p| get(row, p)).and_then(|v| number(&v)) {
        head.insert("advantage".into(), json!(a));
    }
    if let Some(p) = f.pass_at {
        head.insert("pass_at".into(), json!(p));
    }
    if head.get("exit_status").and_then(Value::as_str).is_some_and(|e| f.infra.iter().any(|x| x == e)) {
        head.insert("infra".into(), true.into());
    }
    if let Some(r) = f.resolved.as_deref().and_then(|p| get(row, p)).and_then(|v| number(&v)) {
        head.insert("resolved".into(), (r > 0.0).into());
    }
    for (k, p) in [("sample", &f.sample), ("train_step", &f.train_step)] {
        if let Some(n) = p.as_deref().and_then(|p| get(row, p)).and_then(|v| number(&v)) {
            head.insert(k.into(), json!(n as i64));
        }
    }
    if f.derive_group {
        let prompt = m.steps.prompt.as_deref().and_then(|p| get(row, p)).map(|v| v.into_owned());
        let key = prompt_key(prompt.as_ref().unwrap_or(&Value::Null));
        if !head.contains_key("group") {
            let step = head.get("train_step").map_or(String::new(), |s| format!("{s}:"));
            head.insert("group".into(), format!("{step}{key}").into());
            head.insert("group_derived".into(), true.into());
        }
        head.entry("task_id").or_insert_with(|| format!("prompt:{key}").into());
    }
    let id = match head.get("sample") {
        Some(sm) => format!("{dataset}#{row_idx}#{sm}"),
        None => format!("{dataset}#{row_idx}"),
    };
    head.insert("id".into(), id.into());
    let evaluation = {
        let mut e = Map::new();
        e.insert("type".into(), "evaluation".into());
        if let Some(p) = s(&f.patch) {
            e.insert("patch".into(), p.into());
        }
        if let Some(l) = s(&f.eval_log) {
            e.insert("log".into(), l.into());
        }
        (e.len() > 1).then_some(Value::Object(e))
    };
    let steps = get(row, &m.steps.column).map(|v| v.into_owned()).unwrap_or(Value::Null);
    if m.steps.shape == Shape::MultiSample {
        return multi_sample(row, m, &steps, head, dataset, row_idx);
    }
    if m.steps.shape == Shape::Episodes {
        return episodes(row, &steps, head, dataset, row_idx);
    }
    let mut records = vec![Value::Object(head)];
    records.extend(match m.steps.shape {
        Shape::OpenaiMessages => openai_messages(&steps),
        Shape::PromptCompletion => {
            let prompt = m.steps.prompt.as_deref().and_then(|p| get(row, p)).map(|v| v.into_owned());
            prompt_completion(prompt.as_ref().unwrap_or(&Value::Null), &steps)
        }
        Shape::Events => events(&steps),
        Shape::TextActions => {
            text_actions(&steps, m.steps.text.as_deref(), m.steps.role.as_deref(), m.steps.guess_errors)
        }
        Shape::MultiSample | Shape::Episodes => unreachable!("handled above"),
    });
    records.extend(evaluation);
    vec![Normalised { sample: None, records }]
}

fn record(ty: &str, text: String) -> Value {
    json!({"type": ty, "text": text})
}

/// Message content: a string, or a list of parts with `text`.
fn content(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(Value::as_str).or_else(|| p.as_str()))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn arguments(v: Option<&Value>) -> Value {
    match v {
        Some(Value::String(s)) => serde_json::from_str(s).unwrap_or_else(|_| json!({ "input": s })),
        Some(v @ Value::Object(_)) => v.clone(),
        _ => json!({}),
    }
}

/// The numbers at the top of a row that no field of the mapping takes (timings left out).
fn rest_numbers(row: &Value, f: &Fields) -> Map<String, Value> {
    let taken: Vec<&str> = [&f.task_id, &f.group, &f.sample, &f.train_step, &f.reward, &f.advantage, &f.resolved]
        .into_iter()
        .filter_map(|p| p.as_deref())
        .collect();
    row.as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| !taken.contains(&k.as_str()) && !k.ends_with("_ms") && !k.starts_with("advantage"))
        .filter_map(|(k, v)| match v {
            Value::Number(n) => n.as_f64().map(|x| (k.clone(), json!(x))),
            _ => None,
        })
        .collect()
}

/// A short stable name for a prompt (FNV-1a of its JSON text).
fn prompt_key(v: &Value) -> String {
    let text = match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// A prompt and a completion, each a string or a list of messages.
fn prompt_completion(prompt: &Value, completion: &Value) -> Vec<Value> {
    let mut msgs = Vec::new();
    match prompt {
        Value::Array(a) => msgs.extend(a.iter().cloned()),
        Value::Null => {}
        other => msgs
            .push(json!({"role": "user", "content": other.as_str().map_or_else(|| other.to_string(), str::to_string)})),
    }
    match completion {
        Value::Array(a) => msgs.extend(a.iter().cloned()),
        Value::Null => {}
        other => msgs.push(
            json!({"role": "assistant", "content": other.as_str().map_or_else(|| other.to_string(), str::to_string)}),
        ),
    }
    openai_messages(&Value::Array(msgs))
}

fn openai_messages(steps: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    // Calls not answered yet, oldest first: a tool message without an id answers the oldest.
    let mut waiting: std::collections::VecDeque<String> = Default::default();
    for (i, m) in steps.as_array().into_iter().flatten().enumerate() {
        let text = content(m.get("content"));
        match m.get("role").and_then(Value::as_str).unwrap_or_default() {
            "system" => out.push(record("system", text)),
            "user" => out.push(record("user", text)),
            "assistant" => {
                if let Some(r) = m.get("reasoning_content").and_then(Value::as_str).filter(|r| !r.is_empty()) {
                    out.push(record("thinking", r.to_string()));
                }
                if !text.trim().is_empty() {
                    out.push(record("assistant", text));
                }
                for (j, c) in m.get("tool_calls").and_then(Value::as_array).into_iter().flatten().enumerate() {
                    // verifiers writes each call as a JSON string.
                    let parsed = c.as_str().and_then(|s| serde_json::from_str::<Value>(s).ok());
                    let c = parsed.as_ref().unwrap_or(c);
                    let f = c.get("function").unwrap_or(c);
                    let id = c.get("id").and_then(Value::as_str).map_or_else(|| format!("m{i}c{j}"), str::to_string);
                    waiting.push_back(id.clone());
                    out.push(json!({"type": "tool_call", "id": id,
                        "name": f.get("name").and_then(Value::as_str).unwrap_or_default(),
                        "input": arguments(f.get("arguments"))}));
                }
            }
            "tool" | "function" => {
                let id = match m.get("tool_call_id").and_then(Value::as_str) {
                    Some(id) => {
                        waiting.retain(|w| w != id);
                        id.to_string()
                    }
                    None => waiting.pop_front().unwrap_or_default(),
                };
                out.push(json!({"type": "tool_result", "id": id, "output": text, "is_error": false}));
            }
            _ => out.push(record("assistant", text)),
        }
    }
    out
}

fn events(steps: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    for e in steps.as_array().into_iter().flatten() {
        let s = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        match s("type").as_str() {
            "prompt" => {
                for m in e.get("messages").and_then(Value::as_array).into_iter().flatten() {
                    let ty = if m.get("role").and_then(Value::as_str) == Some("system") { "system" } else { "user" };
                    out.push(record(ty, content(m.get("content"))));
                }
            }
            "user_message" => out.push(record("user", content(e.get("content")))),
            "assistant_message" | "final_message" => out.push(record("assistant", content(e.get("content")))),
            "reasoning" | "thinking" => out.push(record("thinking", content(e.get("content")))),
            "tool_call" => out.push(json!({"type": "tool_call", "id": s("tool_call_id"),
                "name": e.get("tool").or_else(|| e.get("name")).and_then(Value::as_str).unwrap_or_default(),
                "input": e.get("input").cloned().unwrap_or(json!({}))})),
            "tool_result" => {
                let status = s("status");
                out.push(json!({"type": "tool_result", "id": s("tool_call_id"), "output": content(e.get("content")),
                    "is_error": !status.is_empty() && status != "success" && status != "ok"}));
            }
            _ => {}
        }
    }
    out
}

/// The action in a text-action message: SWE-agent's last fenced block, or terminus' JSON
/// `commands`.
fn action_in(text: &str) -> Option<String> {
    // terminus: the whole message (or its fenced json) is an object with commands.
    let body = text.trim().trim_start_matches("```json").trim_start_matches("```").trim_end_matches("```").trim();
    if let Ok(v) = serde_json::from_str::<Value>(body)
        && let Some(cmds) = v.get("commands").and_then(Value::as_array)
    {
        let ks: Vec<String> = cmds
            .iter()
            .filter_map(|c| c.get("keystrokes").and_then(Value::as_str))
            .map(|k| k.trim_end().to_string())
            .collect();
        return (!ks.is_empty()).then(|| ks.join("\n"));
    }
    // SWE-agent: the last ``` block.
    let mut blocks = text.split("```");
    let mut last = None;
    blocks.next();
    while let (Some(code), _) = (blocks.next(), blocks.next()) {
        let code = code.split_once('\n').map_or(code, |(first, rest)| {
            if first.trim().chars().all(|c| c.is_ascii_alphanumeric()) && !rest.is_empty() { rest } else { code }
        });
        if !code.trim().is_empty() {
            last = Some(code.trim().to_string());
        }
    }
    last
}

/// Whether a command's output (text-action datasets carry no exit code) says it failed: a Python
/// traceback, an `XxxError:` / `XxxException:` line, the shell not finding a command or file,
/// pytest's summary counting failures ("1 failed, 57 passed", "==== 2 errors in 0.3s ====").
fn looks_failed(text: &str) -> bool {
    text.lines().any(|l| {
        let l = l.trim_start();
        let head = l.split(':').next().unwrap_or_default();
        pytest_failed(l)
            || l.starts_with("Traceback (most recent call last)")
            || (l.contains(':')
                && !head.is_empty()
                && head.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
                && (head.ends_with("Error") || head.ends_with("Exception")))
            || l.ends_with(": command not found")
            || l.ends_with(": No such file or directory")
    })
}

/// pytest's last line when something failed: "1 failed, 57 passed in 0.41s", "== 2 errors ==" —
/// every part a count and a word, the first count a failure.
fn pytest_failed(l: &str) -> bool {
    let l = l.trim_matches(|c: char| c == '=' || c.is_whitespace());
    let l = l
        .rsplit_once(" in ")
        .filter(|(_, t)| t.ends_with('s') && t.starts_with(|c: char| c.is_ascii_digit()))
        .map_or(l, |(a, _)| a);
    let parts: Vec<(&str, &str)> = l
        .split(", ")
        .filter_map(|p| {
            p.split_once(' ')
                .filter(|(n, w)| n.chars().all(|c| c.is_ascii_digit()) && !n.is_empty() && !w.contains(' '))
        })
        .collect();
    parts.len() == l.split(", ").count()
        && parts.iter().any(|(n, w)| *n != "0" && (*w == "failed" || w.starts_with("error")))
}

/// `guess`: a command's output that says it failed ([`looks_failed`]) marks the step as one
/// that reported an error, `guessed` (the dataset has no exit codes).
fn text_actions(steps: &Value, text_key: Option<&str>, role_key: Option<&str>, guess: bool) -> Vec<Value> {
    let (tk, rk) = (text_key.unwrap_or("content"), role_key.unwrap_or("role"));
    let mut out = Vec::new();
    let mut pending: Option<String> = None;
    let mut asked = false;
    for (i, m) in steps.as_array().into_iter().flatten().enumerate() {
        let text = content(m.get(tk));
        match m.get(rk).and_then(Value::as_str).unwrap_or_default() {
            "system" => out.push(record("system", text)),
            "user" | "human" if !asked || pending.is_none() => {
                asked = true;
                out.push(record("user", text));
            }
            "user" | "human" => {
                let id = pending.take().expect("checked above");
                if guess && looks_failed(&text) {
                    out.push(
                        json!({"type": "tool_result", "id": id, "output": text, "is_error": true, "guessed": true}),
                    );
                } else {
                    out.push(json!({"type": "tool_result", "id": id, "output": text, "is_error": false}));
                }
            }
            _ => {
                if let Some(id) = pending.take() {
                    // The action had no output: close it empty.
                    out.push(json!({"type": "tool_result", "id": id, "output": "", "is_error": false}));
                }
                match action_in(&text) {
                    Some(cmd) => {
                        out.push(record("assistant", text));
                        let id = format!("a{i}");
                        out.push(json!({"type": "tool_call", "id": id, "name": "command", "input": {"command": cmd}}));
                        pending = Some(id);
                    }
                    None => out.push(record("assistant", text)),
                }
            }
        }
    }
    out
}

fn multi_sample(
    row: &Value,
    m: &Mapping,
    samples: &Value,
    head: Map<String, Value>,
    dataset: &str,
    row_idx: u64,
) -> Vec<Normalised> {
    let prompt = m.steps.prompt.as_deref().and_then(|p| get(row, p)).map(|v| content(Some(&v))).unwrap_or_default();
    let verdicts = m.steps.verdicts.as_deref().and_then(|p| get(row, p)).map(|v| v.into_owned());
    samples
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, answer)| {
            let mut h = head.clone();
            h.insert("sample".into(), json!(i));
            h.insert("id".into(), format!("{dataset}#{row_idx}#{i}").into());
            h.entry("group").or_insert_with(|| format!("{dataset}#{row_idx}").into());
            match verdicts.as_ref().and_then(|v| v.get(i)).and_then(number) {
                Some(r) => {
                    h.insert("reward".into(), json!(r));
                    h.insert("resolved".into(), (r > 0.0).into());
                }
                None => {
                    h.remove("reward");
                    h.remove("resolved");
                }
            }
            let records =
                vec![Value::Object(h), record("user", prompt.clone()), record("assistant", content(Some(answer)))];
            Normalised { sample: Some(i as u32), records }
        })
        .collect()
}

/// Which verifiers trace versions [`episodes`] was written for.
const TRACE_VERSION: u64 = 1;

/// A verifiers v1 Episode: one trajectory per trace (see the module's notes).
fn episodes(row: &Value, traces: &Value, mut head: Map<String, Value>, dataset: &str, row_idx: u64) -> Vec<Normalised> {
    let train = |run: Option<&Value>| {
        let work = run.and_then(|r| r.get("work"));
        let kind = work.and_then(|w| w.get("type")).or_else(|| run.and_then(|r| r.get("type")));
        (kind.and_then(Value::as_str) == Some("train")).then(|| work.and_then(|w| w.get("step"))?.as_i64()).flatten()
    };
    head.remove("train_step");
    if head.get("task_id").is_none()
        && let Some(h) = get(row, "task.hash").and_then(|v| text_of(&v))
    {
        head.insert("task_id".into(), h.into());
    }
    traces
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, t)| {
            let mut h = head.clone();
            h.insert("sample".into(), json!(i));
            h.insert("id".into(), format!("{dataset}#{row_idx}#{i}").into());
            if let Some(step) = train(t.get("run")).or_else(|| train(row.get("run"))) {
                h.insert("train_step".into(), json!(step));
            }
            let model =
                t.get("calls").and_then(Value::as_array).into_iter().flatten().find_map(|c| c.get("model")?.as_str());
            let model = model.or_else(|| t.pointer("/agent/config/model")?.as_str());
            if let Some(m) = model {
                h.insert("model".into(), m.into());
            }
            let scored: Map<String, Value> = t
                .get("rewards")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .filter_map(|(k, r)| {
                    let score = r.get("score")?.as_f64()?;
                    let weight = r.get("weight").and_then(Value::as_f64).unwrap_or(1.0);
                    Some((k.clone(), json!(score * weight)))
                })
                .collect();
            if !scored.is_empty() {
                h.insert("reward".into(), json!(scored.values().filter_map(Value::as_f64).sum::<f64>()));
                h.insert("reward_parts".into(), Value::Object(scored));
            }
            if let Some(a) = t.pointer("/info/advantage").and_then(number) {
                h.insert("advantage".into(), json!(a));
            }
            let dropped = t.get("dropped").and_then(Value::as_str);
            let flag = |k: &str| t.get(k).and_then(Value::as_bool);
            let error = t.pointer("/errors/0/type").and_then(Value::as_str);
            let ending = match (dropped, flag("ok"), flag("is_timeout")) {
                (Some(d), _, _) => Some(format!("dropped: {d}")),
                (_, _, Some(true)) => Some("timeout".to_string()),
                (_, Some(false), _) => Some(error.map_or("error".to_string(), |e| format!("error: {e}"))),
                _ => None,
            };
            if let Some(e) = &ending {
                h.insert("infra".into(), true.into());
                h.insert("exit_status".into(), e.clone().into());
            } else if let Some(s) = t.get("stop_condition").and_then(Value::as_str) {
                h.insert("exit_status".into(), s.into());
            }
            let nodes: &[Value] = t.get("nodes").and_then(Value::as_array).map_or(&[], Vec::as_slice);
            let parent = |n: &Value| n.get("parent").and_then(Value::as_u64).map(|p| p as usize);
            let has_child: std::collections::HashSet<usize> = nodes.iter().filter_map(parent).collect();
            let leaves = (0..nodes.len()).filter(|i| !has_child.contains(i)).count();
            let mut path = Vec::new();
            let mut cur = (0..nodes.len()).rev().find(|i| !has_child.contains(i));
            while let Some(c) = cur.filter(|c| *c < nodes.len() && !path.contains(c)) {
                path.push(c);
                cur = parent(&nodes[c]);
            }
            path.reverse();
            let mut records = vec![Value::Object(h)];
            let version = t.get("version").and_then(Value::as_u64).unwrap_or(TRACE_VERSION);
            let mut notes = Vec::new();
            if version != TRACE_VERSION {
                notes.push(format!("这条 trace 是第 {version} 版，按第 {TRACE_VERSION} 版读的，可能有地方没读对。"));
            }
            if leaves > 1 {
                notes.push(format!(
                    "这条 trace 有 {leaves} 个分支，这里是最后一个（第 {leaves} 个，verifiers 的 messages 也是它）；其他分支上的 {} 条消息没有放进来。",
                    nodes.len() - path.len()
                ));
                let credited: Vec<u64> = t
                    .pointer("/info/advantage_branches")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_u64)
                    .collect();
                if !credited.is_empty() && !credited.contains(&(leaves as u64 - 1)) {
                    let which: Vec<String> = credited.iter().map(|b| format!("第 {} 个", b + 1)).collect();
                    notes.push(format!("训练用的优势记在{}分支上，不是这一个。", which.join("、")));
                }
            }
            if !notes.is_empty() {
                records.push(record("system", notes.join("\n")));
            }
            let messages: Vec<Value> = path.iter().filter_map(|i| nodes[*i].get("message").cloned()).collect();
            records.extend(openai_messages(&Value::Array(messages)));
            Normalised { sample: Some(i as u32), records }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_parse_json_strings_and_index_lists() {
        let row = json!({"a": "{\"b\": [1, {\"c\": true}]}", "n": null});
        assert_eq!(get(&row, "a.b.1.c").as_deref(), Some(&json!(true)));
        assert_eq!(get(&row, "n"), None);
        assert_eq!(get(&row, "missing"), None);
    }

    #[test]
    fn rewards_missing_is_not_zero() {
        let row = json!({"ok": false, "a": 0.5, "b": 1, "none": null});
        assert_eq!(reward(&row, "ok"), Some(0.0));
        assert_eq!(reward(&row, "a + b"), Some(1.5));
        assert_eq!(reward(&row, "none"), None);
        assert_eq!(reward(&row, "a + missing"), None);
    }

    #[test]
    fn actions_in_text() {
        assert_eq!(action_in("Let me look.\n```\nls -la\n```").as_deref(), Some("ls -la"));
        assert_eq!(action_in("a\n```bash\nfind . -name x\n```\nthen\n```\nsubmit\n```").as_deref(), Some("submit"));
        assert_eq!(action_in(r#"{"analysis": "x", "commands": [{"keystrokes": "ls\n"}]}"#).as_deref(), Some("ls"));
        assert_eq!(action_in("just talking"), None);
    }

    #[test]
    fn failed_outputs_in_text() {
        let tb =
            "Traceback (most recent call last):\n  File \"reproduce.py\", line 7\nAssertionError: expected 2, got 1";
        assert!(looks_failed(tb));
        assert!(looks_failed("ModuleNotFoundError: No module named 'x'"));
        assert!(looks_failed("bash: pytes: command not found"));
        assert!(looks_failed("1 failed, 57 passed in 0.41s"));
        assert!(looks_failed("========= 2 errors in 0.30s ========="));
        assert!(!looks_failed("58 passed in 0.2s"));
        assert!(!looks_failed("0 failed"));
        assert!(!looks_failed("3 failed attempts were retried"));
        assert!(looks_failed("2 failed, 56 passed"));
        assert!(looks_failed("cat: setup.cfg: No such file or directory"));
        assert!(!looks_failed("12 passed in 0.31s"));
        assert!(!looks_failed("src/errors.py:12: class ParseError(Exception):"));
        assert!(!looks_failed("Found 3 matches for \"Error\""));
    }

    /// A failure read off the output is marked as such (12-24 1C), and the mapping can turn
    /// the reading off; the switch is written only when off.
    #[test]
    fn failures_read_off_the_output_are_marked_and_can_be_turned_off() {
        let row = json!({"instance_id": "a__b-1", "target": false, "exit_status": "submitted", "generated_patch": "",
        "trajectory": [
            {"role": "system", "text": "s"},
            {"role": "user", "text": "Fix it."},
            {"role": "ai", "text": "Run it.\n```\npython reproduce.py\n```"},
            {"role": "user", "text": "Traceback (most recent call last):\nAssertionError: 2 != 1"},
            {"role": "ai", "text": "Look.\n```\nls\n```"},
            {"role": "user", "text": "setup.py"},
        ]});
        let mut m = sniff(&row).unwrap();
        let results = |m: &Mapping| -> Vec<(bool, bool)> {
            convert(&row, m, "d", 0)[0]
                .records
                .iter()
                .filter(|r| r["type"] == "tool_result")
                .map(|r| (r["is_error"] == true, r.get("guessed") == Some(&json!(true))))
                .collect()
        };
        assert!(m.steps.guess_errors);
        assert_eq!(results(&m), [(true, true), (false, false)]);
        assert!(!toml::to_string(&m).unwrap().contains("guess_errors"));
        m.steps.guess_errors = false;
        assert_eq!(results(&m), [(false, false), (false, false)]);
        let text = toml::to_string(&m).unwrap();
        assert!(text.contains("guess_errors = false"), "{text}");
        assert_eq!(toml::from_str::<Mapping>(&text).unwrap(), m);
    }

    #[test]
    fn presets_parse() {
        let p = presets();
        assert_eq!(p.len(), 6 + RL_PRESETS);
        assert!(p.iter().all(|m| !m.sniff.is_empty()));
    }
}

#[cfg(test)]
mod mapping_text {
    use super::*;

    /// A mapping written out reads back the same (06 M6-8: mappings edited in the apps are saved
    /// as TOML files), every preset included.
    #[test]
    fn mappings_round_trip_as_toml() {
        for m in presets() {
            let text = toml::to_string(&m).unwrap();
            assert_eq!(toml::from_str::<Mapping>(&text).unwrap(), m, "{text}");
            assert!(!text.contains("derive_group = false") && !text.contains("infra = []"), "{text}");
        }
    }
}
