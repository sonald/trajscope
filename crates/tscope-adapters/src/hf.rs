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

use serde::Deserialize;
use serde_json::{Map, Value, json};

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    /// The preset's name (`nebius/SWE-agent-trajectories`).
    pub name: String,
    /// Columns that all being there picks this preset for a file.
    #[serde(default)]
    pub sniff: Vec<String>,
    #[serde(default)]
    pub fields: Fields,
    pub steps: Steps,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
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
    pub patch: Option<String>,
    pub eval_log: Option<String>,
    /// Endings (`exit_status` values, matched exactly) that are problems of the environment
    /// (06 M6-15): such samples are counted apart, not as failures.
    #[serde(default)]
    pub infra: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Steps {
    pub shape: Shape,
    /// Where the list of steps is.
    pub column: String,
    /// `text_actions`: the key of each message's text and role (default `content`, `role`).
    pub text: Option<String>,
    pub role: Option<String>,
    /// `multi_sample`: the prompt, and the list of each sample's verdict (true / false / null).
    pub prompt: Option<String>,
    pub verdicts: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    #[default]
    OpenaiMessages,
    Events,
    TextActions,
    MultiSample,
}

/// The presets that ship with the app (05 M3-1).
pub const PRESETS: [&str; 6] = [
    include_str!("../presets/nebius-swe-agent.toml"),
    include_str!("../presets/nebius-swe-rebench-leaderboard.toml"),
    include_str!("../presets/swe-gym-openhands.toml"),
    include_str!("../presets/codescout-rollouts.toml"),
    include_str!("../presets/agenttrove.toml"),
    include_str!("../presets/openr1-math.toml"),
];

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
    for (k, v) in
        [("task_id", s(&f.task_id)), ("model", s(&f.model)), ("exit_status", s(&f.exit_status)), ("group", s(&f.group))]
    {
        if let Some(v) = v {
            head.insert(k.into(), v.into());
        }
    }
    if let Some(r) = f.reward.as_deref().and_then(|p| reward(row, p)) {
        head.insert("reward".into(), json!(r));
    }
    if let Some(parts) = f.reward_parts.as_deref().and_then(|p| get(row, p))
        && let Value::Object(o) = parts.as_ref()
    {
        let nums: Map<String, Value> = o.iter().filter_map(|(k, v)| number(v).map(|x| (k.clone(), json!(x)))).collect();
        head.insert("reward_parts".into(), Value::Object(nums));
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
    let mut records = vec![Value::Object(head)];
    records.extend(match m.steps.shape {
        Shape::OpenaiMessages => openai_messages(&steps),
        Shape::Events => events(&steps),
        Shape::TextActions => text_actions(&steps, m.steps.text.as_deref(), m.steps.role.as_deref()),
        Shape::MultiSample => unreachable!("handled above"),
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

fn openai_messages(steps: &Value) -> Vec<Value> {
    let mut out = Vec::new();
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
                    let f = c.get("function").unwrap_or(c);
                    let id = c.get("id").and_then(Value::as_str).map_or_else(|| format!("m{i}c{j}"), str::to_string);
                    out.push(json!({"type": "tool_call", "id": id,
                        "name": f.get("name").and_then(Value::as_str).unwrap_or_default(),
                        "input": arguments(f.get("arguments"))}));
                }
            }
            "tool" | "function" => {
                let id = m.get("tool_call_id").and_then(Value::as_str).unwrap_or_default();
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

fn text_actions(steps: &Value, text_key: Option<&str>, role_key: Option<&str>) -> Vec<Value> {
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
                out.push(json!({"type": "tool_result", "id": id, "output": text, "is_error": false}));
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
    fn presets_parse() {
        let p = presets();
        assert_eq!(p.len(), 6);
        assert!(p.iter().all(|m| !m.sniff.is_empty()));
    }
}
