//! Codex rollouts: `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl.zst` and
//! `~/.codex/archived_sessions/` (02 §4.1). Written against the format on this machine
//! (CLI 0.1xx, "code mode": the model calls one `exec` tool whose input is a script that calls
//! `tools.*`; the shell commands it runs come as `item_completed` events).
//!
//! Every record is one line `{timestamp, type, payload, ordinal, metadata?}`. What becomes an
//! event:
//! - `response_item` `message` with role `user` and `metadata.user_input_order`: a prompt you
//!   typed (in a guardian review thread, the harness's request). Other user and developer
//!   messages (environment context, instructions) are meta.
//! - `message` with role `assistant`: agent text. `reasoning`: thinking; only its summary is
//!   readable (the rest is encrypted), so a reasoning item without a summary counts as
//!   thinking without text.
//! - `custom_tool_call` / `function_call` and their `*_output`: a tool call and its result. The
//!   commands and file changes that complete while a call is open (`item_completed`
//!   `CommandExecution`, `FileChange`) belong to it: they give its command text, exit code,
//!   kind and changed lines. A command that completes outside any call is a step of its own.
//! - `token_usage_record`: the usage of one model response (not a running total), closing the
//!   model call that the agent output since the previous record belongs to.
//! - `compacted`: a compaction. `event_msg` `turn_aborted`: an interrupt.
//! - Everything else the harness writes (turn context, world state, settings, token counts,
//!   other events) is meta. Unknown record types are "未识别".
//!
//! Spans are offsets into the decompressed bytes; `tscope_payload::record::read_at` reads a
//! compressed file the same way.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;
use tscope_model::{
    BrokenReason, Event, EventKind, Fidelity, FileEdit, Harness, IngestCounts, Millis, ModelCall, Span, ToolCall,
    ToolKind, ToolResult, Trajectory, TurnOrigin, Usage,
};

use crate::util::{head_lines, parse_iso_millis, tail_lines};

/// Rollout files under a Codex home (`~/.codex`) or its `sessions` directory, sorted.
pub fn discover(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let roots: Vec<PathBuf> = if root.join("sessions").is_dir() || root.join("archived_sessions").is_dir() {
        vec![root.join("sessions"), root.join("archived_sessions")]
    } else {
        vec![root.to_path_buf()]
    };
    for r in roots {
        walk(&r, &mut out, 0);
    }
    out.sort();
    out
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() && depth < 4 {
            walk(&p, out, depth + 1);
        } else if is_rollout(&p) {
            out.push(p);
        }
    }
}

/// `rollout-*.jsonl` or `rollout-*.jsonl.zst`.
/// Whether the bytes start like a rollout (its first record is the `session_meta`), whatever
/// the file is called (06 M6-10).
pub fn sniff(head: &[u8]) -> bool {
    head.split(|&b| b == b'\n')
        .find(|l| !l.iter().all(u8::is_ascii_whitespace))
        .and_then(|l| serde_json::from_slice::<Value>(l).ok())
        .is_some_and(|r| {
            r.get("type").and_then(Value::as_str) == Some("session_meta")
                && r.get("payload").is_some_and(Value::is_object)
        })
}

pub fn is_rollout(p: &Path) -> bool {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    name.starts_with("rollout-") && (name.ends_with(".jsonl") || name.ends_with(".jsonl.zst"))
}

/// Read one rollout, decompressing it if it is zstd.
pub fn read_file(path: &Path) -> io::Result<Trajectory> {
    let bytes = tscope_payload::record::read_source(path)?;
    Ok(parse(path, &bytes))
}

/// A command or file change that completed while a call was open.
#[derive(Default)]
struct Work {
    commands: Vec<String>,
    exit_code: Option<i32>,
    failed: bool,
    /// Files changed, in order, with lines added and removed in each.
    changed: Vec<FileEdit>,
}

struct Builder {
    t: Trajectory,
    /// Tool calls without their output yet: call id → seq, in the order they were made.
    open: Vec<(String, u32)>,
    work: HashMap<String, Work>,
    /// Background processes an exec call started (its output names the session): process id →
    /// that call's seq. Their completion arrives after the call returned.
    processes: HashMap<String, u32>,
    /// The model call the agent output since the last usage record belongs to.
    group: Option<u32>,
    guardian: bool,
}

pub fn parse(path: &Path, bytes: &[u8]) -> Trajectory {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let id = name.trim_end_matches(".zst").trim_end_matches(".jsonl").to_string();
    let mut b = Builder {
        t: Trajectory {
            id,
            harness: Harness::Codex,
            path: path.display().to_string(),
            title: None,
            parent_id: None,
            cwd: None,
            git_branch: None,
            model: None,
            started: None,
            ended: None,
            cost_usd: None,
            cost_inherited_usd: None,
            eval: None,
            usage: Usage::default(),
            model_calls: Vec::new(),
            events: Vec::new(),
            subagents: Vec::new(),
            fidelity: Fidelity::default(),
            counts: IngestCounts::default(),
            first_seq: 0,
            first_group: 0,
            continues_call: false,
            earlier_calls: Vec::new(),
        },
        open: Vec::new(),
        work: HashMap::new(),
        processes: HashMap::new(),
        group: None,
        guardian: false,
    };
    let mut offset = 0usize;
    let mut line_no = 0u32;
    while offset < bytes.len() {
        line_no += 1;
        let (end, has_newline) = match bytes[offset..].iter().position(|&c| c == b'\n') {
            Some(i) => (offset + i, true),
            None => (bytes.len(), false),
        };
        let line = &bytes[offset..end];
        let trimmed_len = line.iter().rposition(|c| !c.is_ascii_whitespace()).map_or(0, |i| i + 1);
        if trimmed_len > 0 {
            let span = Span { line: line_no, offset: offset as u64, len: trimmed_len as u32 };
            b.line(&line[..trimmed_len], span, has_newline);
        }
        offset = end + 1;
    }
    let mut total = Usage::default();
    b.t.model_calls.iter().for_each(|c| total.add(&c.usage));
    b.t.usage = total;
    b.t
}

enum Counted {
    Shown,
    Meta,
    Unknown,
}

impl Builder {
    fn push(&mut self, ts: Option<Millis>, span: Span, kind: EventKind, agent: bool) -> u32 {
        let seq = self.t.events.len() as u32;
        if let Some(ts) = ts {
            self.t.started = Some(self.t.started.map_or(ts, |s| s.min(ts)));
            self.t.ended = Some(self.t.ended.map_or(ts, |e| e.max(ts)));
        }
        let call_group = if agent { Some(self.agent_group()) } else { None };
        self.t.events.push(Event { seq, ts, span, kind, call_group });
        seq
    }

    /// The model call agent output belongs to: the open one, or a new one.
    fn agent_group(&mut self) -> u32 {
        if let Some(g) = self.group {
            self.t.model_calls[g as usize].records += 1;
            return g;
        }
        let g = self.t.model_calls.len() as u32;
        self.t.model_calls.push(ModelCall {
            message_id: None,
            model: self.t.model.clone(),
            records: 1,
            usage: Usage::default(),
            side: Vec::new(),
        });
        self.group = Some(g);
        g
    }

    fn line(&mut self, bytes: &[u8], span: Span, has_newline: bool) {
        self.t.counts.lines += 1;
        let broken = |b: &mut Self, reason| {
            b.t.counts.broken += 1;
            b.t.fidelity.broken_lines += 1;
            b.push(None, span, EventKind::Broken { reason }, false);
        };
        if std::str::from_utf8(bytes).is_err() {
            return broken(self, BrokenReason::InvalidUtf8);
        }
        let r: Value = match serde_json::from_slice(bytes) {
            Ok(v @ Value::Object(_)) => v,
            _ => return broken(self, if has_newline { BrokenReason::InvalidJson } else { BrokenReason::Unfinished }),
        };
        self.t.counts.records += 1;
        let before = self.t.events.len();
        let counted = self.record(&r, span);
        match counted {
            Counted::Unknown => self.t.counts.unknown += 1,
            Counted::Shown if self.t.events.len() > before => self.t.counts.shown += 1,
            Counted::Shown | Counted::Meta => self.t.counts.meta += 1,
        }
    }

    fn record(&mut self, r: &Value, span: Span) -> Counted {
        let ty = r.get("type").and_then(Value::as_str).unwrap_or("");
        let ts = r.get("timestamp").and_then(Value::as_str).and_then(parse_iso_millis);
        let p = r.get("payload").unwrap_or(&Value::Null);
        let pt = p.get("type").and_then(Value::as_str).unwrap_or("");
        match ty {
            "session_meta" => {
                if let Some(id) = str_at(p, "/id") {
                    self.t.id = id;
                }
                self.t.cwd = str_at(p, "/cwd").or(self.t.cwd.take());
                self.t.git_branch = str_at(p, "/git/branch").or(self.t.git_branch.take());
                self.t.parent_id = str_at(p, "/parent_thread_id");
                self.guardian = str_at(p, "/thread_source").as_deref() == Some("guardian_review");
                Counted::Meta
            }
            "turn_context" => {
                if let Some(m) = str_at(p, "/model") {
                    self.t.model.get_or_insert(m);
                }
                Counted::Meta
            }
            "response_item" => self.response_item(r, p, pt, ts, span),
            "event_msg" => self.event(p, pt, ts, span),
            "token_usage_record" => {
                let u = p.get("usage").map(usage).unwrap_or_default();
                let g = match self.group.take() {
                    Some(g) => g,
                    None => {
                        // Usage with no agent output in between (after a compaction): still counted.
                        let g = self.t.model_calls.len() as u32;
                        self.t.model_calls.push(ModelCall {
                            message_id: None,
                            model: self.t.model.clone(),
                            records: 0,
                            usage: Usage::default(),
                            side: Vec::new(),
                        });
                        g
                    }
                };
                let c = &mut self.t.model_calls[g as usize];
                c.usage = u;
                c.message_id = str_at(p, "/response_id");
                Counted::Meta
            }
            "compacted" => {
                let pre =
                    p.pointer("/latest_token_usage_record/thread_token_usage/total_tokens").and_then(Value::as_u64);
                self.push(ts, span, EventKind::Compaction { trigger: None, pre_tokens: pre }, false);
                Counted::Shown
            }
            "world_state" => Counted::Meta,
            other => {
                self.t.fidelity.unknown_records += 1;
                let record_type = if other.is_empty() { "(没有 type)".to_string() } else { other.to_string() };
                self.push(ts, span, EventKind::Unknown { record_type }, false);
                Counted::Unknown
            }
        }
    }

    fn response_item(&mut self, r: &Value, p: &Value, pt: &str, ts: Option<Millis>, span: Span) -> Counted {
        match pt {
            "message" => {
                let role = p.get("role").and_then(Value::as_str).unwrap_or("");
                let text: String = p
                    .get("content")
                    .and_then(Value::as_array)
                    .map(|parts| parts.iter().filter_map(|c| c.get("text").and_then(Value::as_str)).collect())
                    .unwrap_or_default();
                match role {
                    "assistant" if !text.trim().is_empty() => {
                        self.push(ts, span, EventKind::AgentText { text }, true);
                        Counted::Shown
                    }
                    "user" if r.pointer("/metadata/user_input_order").is_some() => {
                        let origin = if self.guardian { TurnOrigin::System } else { TurnOrigin::Human };
                        self.push(ts, span, EventKind::Prompt { origin, text }, false);
                        Counted::Shown
                    }
                    _ => Counted::Meta,
                }
            }
            "reasoning" => {
                let text = p
                    .get("summary")
                    .and_then(Value::as_array)
                    .map(|s| {
                        s.iter().filter_map(|x| x.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n\n")
                    })
                    .unwrap_or_default();
                let signature_len = p.get("encrypted_content").and_then(Value::as_str).map_or(0, |s| s.len() as u32);
                if text.trim().is_empty() {
                    self.t.fidelity.thinking_without_text += 1;
                }
                self.push(ts, span, EventKind::Thinking { text, signature_len }, true);
                Counted::Shown
            }
            "custom_tool_call" | "function_call" => {
                let id = str_at(p, "/call_id").unwrap_or_default();
                let name = str_at(p, "/name").unwrap_or_default();
                // The script (custom tool) or the JSON arguments: shown until the commands it
                // runs are known.
                let input = str_at(p, "/input").or_else(|| str_at(p, "/arguments")).unwrap_or_default();
                let call = ToolCall {
                    id: id.clone(),
                    kind: ToolKind::Other,
                    command: None,
                    description: input.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string),
                    path: None,
                    pattern: None,
                    lines_added: None,
                    lines_removed: None,
                    more_files: Vec::new(),
                    result: None,
                    name,
                };
                let seq = self.push(ts, span, EventKind::ToolCall(call), true);
                self.open.push((id, seq));
                Counted::Shown
            }
            "custom_tool_call_output" | "function_call_output" => {
                let id = str_at(p, "/call_id").unwrap_or_default();
                let Some(i) = self.open.iter().position(|(c, _)| *c == id) else { return Counted::Meta };
                let (_, call_seq) = self.open.remove(i);
                let text = output_text(p.get("output"));
                let work = self.work.remove(&id).unwrap_or_default();
                let result = result(ts, span, &text, &work);
                for pid in session_ids(&text) {
                    self.processes.insert(pid, call_seq);
                }
                if let Some(Event { kind: EventKind::ToolCall(c), .. }) = self.t.events.get_mut(call_seq as usize) {
                    apply_work(c, &work);
                    c.result = Some(result);
                }
                self.push(ts, span, EventKind::ToolResult { call_seq }, false);
                Counted::Shown
            }
            "additional_tools" | "configuration_update" | "compaction" => Counted::Meta,
            other => {
                self.t.fidelity.unknown_records += 1;
                self.push(ts, span, EventKind::Unknown { record_type: format!("response_item/{other}") }, false);
                Counted::Unknown
            }
        }
    }

    fn event(&mut self, p: &Value, pt: &str, ts: Option<Millis>, span: Span) -> Counted {
        match pt {
            "turn_aborted" => {
                self.push(ts, span, EventKind::Interrupt, false);
                Counted::Shown
            }
            "item_completed" => {
                let item = p.get("item").unwrap_or(&Value::Null);
                let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
                if !matches!(kind, "CommandExecution" | "FileChange") {
                    return Counted::Meta;
                }
                let mut w = Work::default();
                add_work(&mut w, item);
                let started_by = item
                    .get("process_id")
                    .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string))
                    .and_then(|pid| self.processes.get(&pid).copied());
                match (self.open.last().map(|(id, _)| id.clone()), started_by) {
                    (Some(id), _) => {
                        add_work(self.work.entry(id).or_default(), item);
                        Counted::Meta
                    }
                    // A process an earlier call left running finished: the agent reads its output
                    // through later calls, so it adds the command to the call that started it.
                    (None, Some(seq)) => {
                        if let Some(Event { kind: EventKind::ToolCall(c), .. }) = self.t.events.get_mut(seq as usize) {
                            for cmd in w.commands {
                                let known = c.command.as_deref().is_some_and(|k| k.lines().any(|l| l == cmd));
                                if !known {
                                    c.command = Some(match c.command.take() {
                                        Some(k) => format!("{k}\n{cmd}"),
                                        None => cmd,
                                    });
                                }
                            }
                            if c.kind == ToolKind::Other && c.command.is_some() {
                                c.kind = ToolKind::Shell;
                            }
                        }
                        Counted::Meta
                    }
                    (None, None) => {
                        // Ran outside any call: a step of its own, call and result in one record.
                        let mut call = ToolCall {
                            id: str_at(item, "/id").unwrap_or_default(),
                            name: if kind == "FileChange" { "file_change".into() } else { "command".into() },
                            kind: ToolKind::Other,
                            command: None,
                            description: None,
                            path: None,
                            pattern: None,
                            lines_added: None,
                            lines_removed: None,
                            more_files: Vec::new(),
                            result: None,
                        };
                        let text = str_at(item, "/aggregated_output").unwrap_or_default();
                        apply_work(&mut call, &w);
                        call.result = Some(result(ts, span, &text, &w));
                        let call_seq = self.push(ts, span, EventKind::ToolCall(call), false);
                        self.push(ts, span, EventKind::ToolResult { call_seq }, false);
                        Counted::Shown
                    }
                }
            }
            _ => Counted::Meta,
        }
    }
}

fn add_work(w: &mut Work, item: &Value) {
    match item.get("type").and_then(Value::as_str) {
        Some("CommandExecution") => {
            if let Some(c) = item.get("command").and_then(Value::as_array) {
                let parts: Vec<&str> = c.iter().filter_map(Value::as_str).collect();
                // ["bash", "-lc", "cargo test"] → "cargo test"
                let cmd = match parts.as_slice() {
                    [_, flag, script] if flag.starts_with('-') && flag.contains('c') => script.to_string(),
                    _ => parts.join(" "),
                };
                w.commands.push(cmd);
            }
            let code = item.get("exit_code").and_then(Value::as_i64).map(|c| c as i32);
            if code.is_some_and(|c| c != 0) || w.exit_code.is_none() {
                w.exit_code = code.or(w.exit_code);
            }
            if item.get("status").and_then(Value::as_str) == Some("failed") || code.is_some_and(|c| c != 0) {
                w.failed = true;
            }
        }
        Some("FileChange") => {
            if let Some(changes) = item.get("changes").and_then(Value::as_object) {
                for (path, ch) in changes {
                    let at = match w.changed.iter().position(|f| f.path == *path) {
                        Some(i) => i,
                        None => {
                            w.changed.push(FileEdit { path: path.clone(), added: 0, removed: 0 });
                            w.changed.len() - 1
                        }
                    };
                    let diff = ch.get("unified_diff").and_then(Value::as_str).unwrap_or("");
                    let (added, removed) = diff_counts(diff);
                    w.changed[at].added += added;
                    w.changed[at].removed += removed;
                }
            }
            if item.get("status").and_then(Value::as_str) == Some("failed") {
                w.failed = true;
            }
        }
        _ => {}
    }
}

/// What the commands and file changes inside a call say about it.
/// Process ids an exec output reports as still running: `session_id` and then the number.
fn session_ids(text: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for (i, _) in text.match_indices("session_id") {
        let rest = &text[i + "session_id".len()..];
        let skip = rest.find(|c: char| c.is_ascii_digit()).filter(|&n| n <= 4);
        if let Some(n) = skip
            && rest[..n].chars().all(|c| !c.is_alphanumeric())
        {
            let digits: String = rest[n..].chars().take_while(char::is_ascii_digit).collect();
            ids.push(digits);
        }
    }
    ids
}

/// Lines added and removed in a unified diff (its `---` / `+++` header lines are not counted).
pub fn diff_counts(diff: &str) -> (u32, u32) {
    let (mut added, mut removed) = (0, 0);
    for l in diff.lines() {
        if l.starts_with('+') && !l.starts_with("+++") {
            added += 1;
        } else if l.starts_with('-') && !l.starts_with("---") {
            removed += 1;
        }
    }
    (added, removed)
}

fn apply_work(c: &mut ToolCall, w: &Work) {
    if let Some((first, more)) = w.changed.split_first() {
        c.kind = ToolKind::Edit;
        c.path = Some(first.path.clone());
        c.lines_added = Some(first.added);
        c.lines_removed = Some(first.removed);
        c.more_files = more.to_vec();
    } else if !w.commands.is_empty() {
        c.kind = ToolKind::Shell;
    }
    if !w.commands.is_empty() {
        c.command = Some(w.commands.join("\n"));
    }
}

fn result(ts: Option<Millis>, span: Span, text: &str, w: &Work) -> ToolResult {
    ToolResult {
        ts,
        span,
        is_error: w.failed,
        guessed: false,
        exit_code: w.exit_code,
        interrupted: false,
        len: text.len() as u32,
        head: head_lines(text, 6, 600),
        tail: if text.lines().count() > 6 { tail_lines(text, 6, 600) } else { String::new() },
        agent_id: None,
    }
}

fn output_text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => {
            parts.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n")
        }
        _ => String::new(),
    }
}

/// Codex counts cached input inside `input_tokens`; the TSM keeps them apart.
fn usage(u: &Value) -> Usage {
    let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
    Usage {
        input: n("input_tokens").saturating_sub(n("cached_input_tokens")),
        output: n("output_tokens"),
        cache_read: n("cached_input_tokens"),
        cache_write: n("cache_write_input_tokens"),
    }
}

fn str_at(v: &Value, pointer: &str) -> Option<String> {
    v.pointer(pointer).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(ty: &str, payload: &str) -> String {
        format!(r#"{{"timestamp":"2026-01-01T00:00:00.000Z","type":"{ty}","ordinal":1,"payload":{payload}}}"#)
    }

    #[test]
    fn maps_a_code_mode_turn() {
        let lines = [
            rec(
                "session_meta",
                r#"{"id":"th1","cwd":"/w","git":{"branch":"main"},"thread_source":"user","parent_thread_id":null}"#,
            ),
            rec("turn_context", r#"{"model":"gpt-x","cwd":"/w"}"#),
            rec("response_item", r#"{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>x</environment_context>"}]}"#),
            r#"{"timestamp":"2026-01-01T00:00:01.000Z","type":"response_item","ordinal":2,"metadata":{"user_input_order":0},"payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"run the tests"}]}}"#.to_string(),
            rec("response_item", r#"{"type":"reasoning","summary":[],"encrypted_content":"abcd"}"#),
            rec("response_item", r#"{"type":"custom_tool_call","call_id":"c1","name":"exec","input":"const r = await tools.exec_command({cmd: 'cargo test'});"}"#),
            rec("event_msg", r#"{"type":"item_completed","item":{"type":"CommandExecution","id":"x","command":["bash","-lc","cargo test"],"exit_code":101,"status":"failed","aggregated_output":"FAILED"}}"#),
            rec("response_item", r#"{"type":"custom_tool_call_output","call_id":"c1","output":[{"type":"text","text":"1 failed"}]}"#),
            rec("token_usage_record", r#"{"response_id":"resp1","usage":{"input_tokens":100,"cached_input_tokens":60,"cache_write_input_tokens":5,"output_tokens":7}}"#),
            rec("response_item", r#"{"type":"custom_tool_call","call_id":"c2","name":"exec","input":"tools.apply_patch(...)"}"#),
            rec("event_msg", r#"{"type":"item_completed","item":{"type":"FileChange","id":"y","changes":{"src/a.rs":{"type":"update","unified_diff":"--- a\n+++ b\n-x\n+y\n+z"}},"status":"completed"}}"#),
            rec("response_item", r#"{"type":"custom_tool_call_output","call_id":"c2","output":"ok"}"#),
            rec("response_item", r#"{"type":"message","role":"assistant","content":[{"type":"output_text","text":"fixed"}]}"#),
            rec("token_usage_record", r#"{"response_id":"resp2","usage":{"input_tokens":10,"cached_input_tokens":0,"output_tokens":3}}"#),
            rec("event_msg", r#"{"type":"item_completed","item":{"type":"CommandExecution","id":"z","command":["git","status"],"exit_code":0,"status":"completed","aggregated_output":""}}"#),
            rec("event_msg", r#"{"type":"turn_aborted","reason":"interrupted"}"#),
            rec("compacted", r#"{"latest_token_usage_record":{"thread_token_usage":{"total_tokens":5000}}}"#),
            rec("world_state", r#"{"full":true}"#),
            rec("mystery", r#"{}"#),
            "{not json".to_string(),
        ];
        let body = lines.join("\n") + "\n";
        let t = parse(Path::new("/x/rollout-a.jsonl"), body.as_bytes());
        assert_eq!(t.id, "th1");
        assert_eq!(
            (t.cwd.as_deref(), t.git_branch.as_deref(), t.model.as_deref()),
            (Some("/w"), Some("main"), Some("gpt-x"))
        );
        let kinds: Vec<&str> = t
            .events
            .iter()
            .map(|e| match &e.kind {
                EventKind::Prompt { .. } => "prompt",
                EventKind::Thinking { .. } => "thinking",
                EventKind::ToolCall(_) => "call",
                EventKind::ToolResult { .. } => "result",
                EventKind::AgentText { .. } => "text",
                EventKind::Interrupt => "interrupt",
                EventKind::Compaction { .. } => "compaction",
                EventKind::Unknown { .. } => "unknown",
                EventKind::Broken { .. } => "broken",
                _ => "other",
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "prompt",
                "thinking",
                "call",
                "result",
                "call",
                "result",
                "text",
                "call",
                "result",
                "interrupt",
                "compaction",
                "unknown",
                "broken"
            ]
        );
        let c1 = t.tool_call(2).unwrap();
        assert_eq!((c1.kind, c1.command.as_deref()), (ToolKind::Shell, Some("cargo test")));
        let r1 = c1.result.as_ref().unwrap();
        assert_eq!((r1.is_error, r1.exit_code), (true, Some(101)));
        let c2 = t.tool_call(4).unwrap();
        assert_eq!(
            (c2.kind, c2.path.as_deref(), c2.lines_added, c2.lines_removed),
            (ToolKind::Edit, Some("src/a.rs"), Some(2), Some(1))
        );
        // A command outside any call is its own step.
        let c3 = t.tool_call(7).unwrap();
        assert_eq!((c3.name.as_str(), c3.command.as_deref()), ("command", Some("git status")));
        // Two model calls, usage counted once each, cached input kept apart.
        assert_eq!(t.model_calls.len(), 2);
        assert_eq!(t.model_calls[0].records, 2);
        assert_eq!(t.model_calls[0].message_id.as_deref(), Some("resp1"));
        assert_eq!(t.usage, Usage { input: 50, output: 10, cache_read: 60, cache_write: 5 });
        assert_eq!(t.fidelity.thinking_without_text, 1);
        assert!(t.counts.conserved());
        assert_eq!((t.counts.unknown, t.counts.broken), (1, 1));
    }

    #[test]
    fn a_process_left_running_belongs_to_the_call_that_started_it() {
        let lines = [
            rec("session_meta", r#"{"id":"th2","thread_source":"user"}"#),
            r#"{"timestamp":"2026-01-01T00:00:01.000Z","type":"response_item","ordinal":2,"metadata":{"user_input_order":0},"payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"serve it"}]}}"#.to_string(),
            rec("response_item", r#"{"type":"custom_tool_call","call_id":"c1","name":"exec","input":"tools.exec_command({cmd: 'npm run dev'})"}"#),
            rec("response_item", r#"{"type":"custom_tool_call_output","call_id":"c1","output":[{"type":"text","text":"Process running with session_id: 4242"}]}"#),
            rec("token_usage_record", r#"{"response_id":"r1","usage":{"input_tokens":10,"cached_input_tokens":0,"output_tokens":2}}"#),
            rec("event_msg", r#"{"type":"item_completed","item":{"type":"CommandExecution","id":"p","source":"unified_exec_startup","process_id":4242,"command":["bash","-lc","npm run dev"],"exit_code":0,"status":"completed","aggregated_output":"ready"}}"#),
            rec("event_msg", r#"{"type":"item_completed","item":{"type":"CommandExecution","id":"q","source":"unified_exec_startup","process_id":7,"command":["make"],"exit_code":0,"status":"completed","aggregated_output":""}}"#),
        ];
        let t = parse(Path::new("/x/rollout-b.jsonl"), (lines.join("\n") + "\n").as_bytes());
        let calls: Vec<&ToolCall> =
            t.events.iter().filter_map(|e| if let EventKind::ToolCall(c) = &e.kind { Some(c) } else { None }).collect();
        // The known process joins its call; the unknown one stays a step of its own.
        assert_eq!(calls.len(), 2);
        assert_eq!((calls[0].kind, calls[0].command.as_deref()), (ToolKind::Shell, Some("npm run dev")));
        assert_eq!((calls[1].name.as_str(), calls[1].command.as_deref()), ("command", Some("make")));
        assert_eq!(session_ids("a session_id: 12 b \"session_id\":34 session_identity 5"), ["12", "34"]);
    }

    #[test]
    fn guardian_threads_link_to_their_parent() {
        let body = rec("session_meta", r#"{"id":"g1","thread_source":"guardian_review","parent_thread_id":"th1"}"#)
            + "\n"
            + r#"{"timestamp":"2026-01-01T00:00:01.000Z","type":"response_item","ordinal":2,"metadata":{"user_input_order":0},"payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"review this"}]}}"#
            + "\n";
        let t = parse(Path::new("/x/rollout-g.jsonl"), body.as_bytes());
        assert_eq!(t.parent_id.as_deref(), Some("th1"));
        assert!(matches!(t.events[0].kind, EventKind::Prompt { origin: TurnOrigin::System, .. }));
    }
}
