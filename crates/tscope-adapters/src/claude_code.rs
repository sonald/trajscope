//! Claude Code sessions: `~/.claude/projects/<cwd-slug>/<session>.jsonl`, with subagents in
//! `<session>/subagents/agent-<id>.jsonl` (02 §4.1, 03 §6.1).
//!
//! Reads the whole file (no incremental reading yet, 05 M1-2). Every non-empty line is counted
//! once (see [`IngestCounts::conserved`]).

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tscope_model::{
    BrokenReason, EarlierCall, Event, EventKind, Fidelity, Harness, IngestCounts, Millis, ModelCall, SideUsage, Span,
    Subagent, ToolCall, ToolKind, ToolResult, Trajectory, TurnOrigin, Usage,
};

use crate::util::{cut_chars, head_lines, parse_iso_millis, replaced_counts, tail_lines};

/// Record types Claude Code writes that are not part of the conversation.
/// Anything not listed here and not user / assistant / system is "未识别".
const META_TYPES: &[&str] = &[
    "attachment",
    "data-flow-records",
    "data-flow-incomplete",
    "api-request",
    "api-request-blob",
    "api-request-route",
    "api-request-shape",
    "last-prompt",
    "session-owner",
    "atis-latch",
    "mode",
    "ai-title",
    "custom-title",
    "agent-name",
    "permission-mode",
    "queue-operation",
    "file-history-delta",
    "file-history-snapshot",
    "tools-used",
    "cost-state",
    "frame-link",
    "artifact-autoreact-ledger",
    "artifact-comment-monitor",
    "derived-from",
    "fork-context-ref",
    "continued-in",
    "summary",
];

/// User messages that wrap harness output rather than something you typed.
static WRAP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*<(command-name|command-message|local-command-stdout|local-command-caveat|system-reminder|task-notification|bash-input|bash-stdout|user-memory-input|scheduled-task)").unwrap()
});
static EXIT_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^Exit code (-?\d+)").unwrap());
/// A subagent's result names the agent in its text; inside a subagent file this is the only
/// place it does (no `toolUseResult`).
static AGENT_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^agentId: ([0-9A-Za-z_-]+)").unwrap());

/// Main session files under a Claude Code projects root (subagent files excluded).
/// Accepts the projects root (`<root>/<project>/<session>.jsonl`) or one project directory.
pub fn discover(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(root) else { return out };
    let is_session = |p: &Path| p.extension().is_some_and(|e| e == "jsonl") && p.is_file();
    for entry in entries.flatten() {
        let p = entry.path();
        if is_session(&p) {
            out.push(p);
            continue;
        }
        // A directory named after a session holds its subagents, not more sessions.
        if p.with_extension("jsonl").is_file() {
            continue;
        }
        let Ok(files) = fs::read_dir(&p) else { continue };
        out.extend(files.flatten().map(|f| f.path()).filter(|p| is_session(p)));
    }
    out.sort();
    out
}

/// Whether these bytes start like a Claude Code session file: one of the first three records
/// has a `sessionId` (every record Claude Code writes carries it).
pub fn sniff(bytes: &[u8]) -> bool {
    bytes
        .split(|&b| b == b'\n')
        .filter(|l| !l.iter().all(u8::is_ascii_whitespace))
        .take(3)
        .filter_map(|l| serde_json::from_slice::<Value>(l).ok())
        .any(|r| r.get("sessionId").is_some_and(Value::is_string))
        // A first record longer than what was read (a big pasted prompt) does not parse.
        || (bytes.first() == Some(&b'{') && bytes.windows(13).take(1 << 20).any(|w| w == b"\"sessionId\":\""))
}

/// Whether the bytes could be a Claude Code session, as a dropped file is told (06 M6-10): a
/// record among the first lines with a `sessionId` and Claude Code's own `uuid` or record type,
/// or the `summary` records a resumed session starts with; or a first record too long to read
/// whole that has both keys. A log that only has a `sessionId` is not one: what fails is read as
/// records of an unknown kind.
pub fn looks_like(bytes: &[u8]) -> bool {
    const TYPES: [&str; 6] = ["user", "assistant", "system", "summary", "attachment", "progress"];
    let ours = |r: &Value| {
        r.get("sessionId").is_some_and(Value::is_string)
            && (r.get("uuid").is_some_and(Value::is_string)
                || r.get("type").and_then(Value::as_str).is_some_and(|t| TYPES.contains(&t)))
            || (r.get("type").and_then(Value::as_str) == Some("summary") && r.get("leafUuid").is_some())
    };
    let mut lines = bytes.split(|&b| b == b'\n').filter(|l| !l.iter().all(u8::is_ascii_whitespace)).take(50).peekable();
    let first_whole = lines.peek().is_some_and(|l| serde_json::from_slice::<Value>(l).is_ok());
    if lines.filter_map(|l| serde_json::from_slice::<Value>(l).ok()).any(|r| ours(&r)) {
        return true;
    }
    // A first record longer than what was read (a big pasted prompt) does not parse.
    let has = |k: &[u8]| bytes.windows(k.len()).take(1 << 20).any(|w| w == k);
    !first_whole && bytes.first() == Some(&b'{') && has(b"\"sessionId\":\"") && has(b"\"uuid\":\"")
}

/// Whether a file is a Claude Code session or subagent file (`.jsonl`, sniffed).
pub fn is_session_file(path: &Path) -> bool {
    use std::io::Read;
    if path.extension().is_none_or(|x| x != "jsonl") {
        return false;
    }
    let mut head = Vec::new();
    let read = fs::File::open(path).and_then(|f| f.take(256 * 1024).read_to_end(&mut head));
    read.is_ok() && sniff(&head)
}

/// Subagent files that belong to a main session file.
pub fn subagent_files(session: &Path) -> Vec<PathBuf> {
    let dir = session.with_extension("").join("subagents");
    let mut out: Vec<PathBuf> = fs::read_dir(&dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "jsonl")).collect())
        .unwrap_or_default();
    out.sort();
    out
}

/// Read a main session and its subagents.
pub fn read_session(path: &Path) -> io::Result<Trajectory> {
    let mut t = read_file(path, false)?;
    for sub in subagent_files(path) {
        let traj = read_file(&sub, true)?;
        let stem = sub.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        let agent_id = stem.strip_prefix("agent-").unwrap_or(stem).to_string();
        t.subagents.push(Subagent { agent_id, trajectory: traj });
    }
    Ok(t)
}

/// Read one file. `is_subagent` keeps sidechain records instead of skipping them.
pub fn read_file(path: &Path, is_subagent: bool) -> io::Result<Trajectory> {
    Ok(parse(path, &fs::read(path)?, is_subagent))
}

/// Read a file's bytes (all of them, or a prefix the caller read). `path` only names the
/// trajectory.
pub fn parse(path: &Path, bytes: &[u8], is_subagent: bool) -> Trajectory {
    parse_from(path, bytes, is_subagent, None).0
}

/// Where reading stopped, and what is needed to go on from there as if the file had been
/// read in one go (M2-2). Kept with the index's checkpoint.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Resume {
    /// Bytes and lines read so far.
    pub offset: u64,
    pub line: u32,
    pub next_seq: u32,
    pub next_group: u32,
    /// Calls still waiting for their result, by tool call id.
    calls: HashMap<String, PendingCall>,
    /// The latest model call and its `message.id`: the next record may continue it.
    last_call: Option<(u32, ModelCall)>,
    id: String,
    ai_title: Option<String>,
    custom_title: Option<String>,
    cwd: Option<String>,
    git_branch: Option<String>,
    model: Option<String>,
    started: Option<Millis>,
    ended: Option<Millis>,
    cost_usd: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct PendingCall {
    seq: u32,
    ts: Option<Millis>,
    name: String,
    kind: ToolKind,
    /// Lines added and removed as the call's input says (kept when the result has no patch).
    /// Absent in checkpoints written before it was kept.
    #[serde(default)]
    lines: (Option<u32>, Option<u32>),
}

/// Read `bytes`, which follow the point `from` stopped at (or start the file when `from` is
/// None). Returns the part read, numbered on from the previous one (see
/// [`Trajectory::extend`]), and where it stopped. To go on later, pass only complete lines:
/// a half line read now is not read again.
pub fn parse_from(path: &Path, bytes: &[u8], is_subagent: bool, from: Option<&Resume>) -> (Trajectory, Resume) {
    let mut b = Builder::new(path, is_subagent, from);
    let base = from.map_or(0, |r| r.offset as usize);
    let mut offset = 0usize;
    let mut line_no = from.map_or(0, |r| r.line);
    while offset < bytes.len() {
        line_no += 1;
        let (end, has_newline) = match memchr(b'\n', &bytes[offset..]) {
            Some(i) => (offset + i, true),
            None => (bytes.len(), false),
        };
        let line = &bytes[offset..end];
        let trimmed_len = line.iter().rposition(|c| !c.is_ascii_whitespace()).map_or(0, |i| i + 1);
        if trimmed_len > 0 {
            let span = Span { line: line_no, offset: (base + offset) as u64, len: trimmed_len as u32 };
            b.line(&line[..trimmed_len], span, has_newline);
        }
        offset = end + 1;
    }
    b.finish((base + bytes.len()) as u64, line_no)
}

fn memchr(needle: u8, hay: &[u8]) -> Option<usize> {
    hay.iter().position(|&c| c == needle)
}

struct Builder {
    t: Trajectory,
    is_subagent: bool,
    calls: HashMap<String, PendingCall>,
    custom_title: Option<String>,
    /// The latest model call: its `message.id` and index. A record with the same id
    /// continues it (records of one response are written one after another).
    last_message: Option<(String, u32)>,
    /// The model call the record being read belongs to.
    group: Option<u32>,
}

impl Builder {
    fn new(path: &Path, is_subagent: bool, from: Option<&Resume>) -> Self {
        let id = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
        let mut b = Builder {
            t: Trajectory {
                id,
                harness: Harness::ClaudeCode,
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
            is_subagent,
            calls: HashMap::new(),
            custom_title: None,
            last_message: None,
            group: None,
        };
        if let Some(r) = from {
            let t = &mut b.t;
            t.id = r.id.clone();
            t.title = r.ai_title.clone();
            t.cwd = r.cwd.clone();
            t.git_branch = r.git_branch.clone();
            t.model = r.model.clone();
            t.started = r.started;
            t.ended = r.ended;
            t.cost_usd = r.cost_usd;
            t.first_seq = r.next_seq;
            t.first_group = r.next_group;
            b.custom_title = r.custom_title.clone();
            b.calls = r.calls.clone();
            if let Some((g, call)) = &r.last_call {
                // The first records may continue this call: carry it as model_calls[0],
                // without its records, its usage already counted.
                t.first_group = *g;
                t.continues_call = true;
                t.model_calls.push(ModelCall { records: 0, ..call.clone() });
                b.last_message = call.message_id.clone().map(|id| (id, *g));
            }
        }
        b
    }

    fn push(&mut self, ts: Option<Millis>, span: Span, kind: EventKind) -> u32 {
        let seq = self.t.first_seq + self.t.events.len() as u32;
        if let Some(ts) = ts {
            self.t.started = Some(self.t.started.map_or(ts, |s| s.min(ts)));
            self.t.ended = Some(self.t.ended.map_or(ts, |e| e.max(ts)));
        }
        self.t.events.push(Event { seq, ts, span, kind, call_group: self.group });
        seq
    }

    fn broken(&mut self, span: Span, reason: BrokenReason) {
        self.t.counts.broken += 1;
        self.t.fidelity.broken_lines += 1;
        self.push(None, span, EventKind::Broken { reason });
    }

    fn line(&mut self, bytes: &[u8], span: Span, has_newline: bool) {
        self.t.counts.lines += 1;
        if std::str::from_utf8(bytes).is_err() {
            return self.broken(span, BrokenReason::InvalidUtf8);
        }
        let value: Value = match serde_json::from_slice(bytes) {
            Ok(Value::Object(m)) => Value::Object(m),
            _ => {
                let reason = if has_newline { BrokenReason::InvalidJson } else { BrokenReason::Unfinished };
                return self.broken(span, reason);
            }
        };
        self.t.counts.records += 1;
        let before = self.t.events.len();
        let kind = self.record(&value, span);
        let produced = self.t.events.len() > before;
        match kind {
            Counted::Sidechain => self.t.counts.sidechain += 1,
            Counted::Unknown => self.t.counts.unknown += 1,
            Counted::Normal if produced => self.t.counts.shown += 1,
            Counted::Normal | Counted::Meta => self.t.counts.meta += 1,
        }
    }

    fn record(&mut self, r: &Value, span: Span) -> Counted {
        let ty = r.get("type").and_then(Value::as_str).unwrap_or("");
        let ts = r.get("timestamp").and_then(Value::as_str).and_then(parse_iso_millis);
        if matches!(ty, "user" | "assistant" | "system") {
            if !self.is_subagent && r.get("isSidechain").and_then(Value::as_bool) == Some(true) {
                return Counted::Sidechain;
            }
            if self.t.cwd.is_none() {
                self.t.cwd = str_field(r, "cwd");
            }
            if self.t.git_branch.is_none() {
                self.t.git_branch = str_field(r, "gitBranch").filter(|b| !b.is_empty());
            }
            if let Some(sid) = str_field(r, "sessionId").filter(|_| !self.is_subagent) {
                self.t.id = sid;
            }
        }
        match ty {
            "user" => self.user(r, ts, span),
            "assistant" => self.assistant(r, ts, span),
            "system" => self.system(r, ts, span),
            "ai-title" => {
                if let Some(t) = str_field(r, "aiTitle") {
                    self.t.title = Some(t);
                }
                Counted::Meta
            }
            "custom-title" => {
                self.custom_title = str_field(r, "customTitle");
                Counted::Meta
            }
            "cost-state" => {
                if let Some(c) = r.get("totalCostUSD").and_then(Value::as_f64) {
                    self.t.cost_usd = Some(c);
                }
                Counted::Meta
            }
            t if META_TYPES.contains(&t) => Counted::Meta,
            other => {
                self.t.fidelity.unknown_records += 1;
                let record_type = if other.is_empty() { "(没有 type)".to_string() } else { other.to_string() };
                self.push(ts, span, EventKind::Unknown { record_type });
                Counted::Unknown
            }
        }
    }

    fn user(&mut self, r: &Value, ts: Option<Millis>, span: Span) -> Counted {
        let content = r.pointer("/message/content");
        if let Some(Value::Array(blocks)) = content
            && blocks.iter().any(|b| b.get("type").and_then(Value::as_str) == Some("tool_result"))
        {
            for block in blocks {
                if block.get("type").and_then(Value::as_str) == Some("tool_result") {
                    self.tool_result(block, r.get("toolUseResult"), ts, span);
                }
            }
            return Counted::Normal;
        }
        if r.get("isMeta").and_then(Value::as_bool) == Some(true) {
            return Counted::Meta;
        }
        let text = match content {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Array(blocks)) => blocks
                .iter()
                .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|b| b.get("text").and_then(Value::as_str))
                .collect(),
            _ => String::new(),
        };
        if r.get("isCompactSummary").and_then(Value::as_bool) == Some(true) {
            self.push(ts, span, EventKind::Meta { record_type: "compact_summary".into() });
            return Counted::Normal;
        }
        if text.contains("[Request interrupted by user") || text.contains("Request interrupted") {
            self.push(ts, span, EventKind::Interrupt);
            return Counted::Normal;
        }
        let kind = match WRAP.captures(&text) {
            Some(c) => {
                let tag = c[1].to_ascii_lowercase();
                if tag == "task-notification" || tag == "scheduled-task" {
                    EventKind::Prompt { origin: TurnOrigin::System, text }
                } else {
                    EventKind::LocalCommand { text }
                }
            }
            None => EventKind::Prompt { origin: TurnOrigin::Human, text },
        };
        self.push(ts, span, kind);
        Counted::Normal
    }

    fn assistant(&mut self, r: &Value, ts: Option<Millis>, span: Span) -> Counted {
        if self.t.model.is_none() {
            self.t.model =
                r.pointer("/message/model").and_then(Value::as_str).filter(|m| !m.starts_with('<')).map(str::to_string);
        }
        self.group = Some(self.model_call(r));
        let Some(Value::Array(blocks)) = r.pointer("/message/content") else {
            self.group = None;
            return Counted::Normal;
        };
        for block in blocks {
            match block.get("type").and_then(Value::as_str) {
                Some("text") => {
                    let text = block.get("text").and_then(Value::as_str).unwrap_or("");
                    if !text.trim().is_empty() {
                        self.push(ts, span, EventKind::AgentText { text: text.to_string() });
                    }
                }
                Some("thinking") | Some("redacted_thinking") => {
                    let text = block.get("thinking").and_then(Value::as_str).unwrap_or("").to_string();
                    let signature_len = block
                        .get("signature")
                        .or_else(|| block.get("data"))
                        .and_then(Value::as_str)
                        .map_or(0, |s| s.len() as u32);
                    if text.trim().is_empty() {
                        self.t.fidelity.thinking_without_text += 1;
                    }
                    self.push(ts, span, EventKind::Thinking { text, signature_len });
                }
                Some("tool_use") => {
                    let call = tool_call(block);
                    let (id, name, kind) = (call.id.clone(), call.name.clone(), call.kind);
                    let lines = (call.lines_added, call.lines_removed);
                    let seq = self.push(ts, span, EventKind::ToolCall(call));
                    self.calls.insert(id, PendingCall { seq, ts, name, kind, lines });
                }
                _ => {}
            }
        }
        self.group = None;
        Counted::Normal
    }

    /// The model call an assistant record belongs to: records with the same `message.id`
    /// share one. Usage is taken from the latest record of the call, so it is counted once
    /// even though every record repeats it.
    fn model_call(&mut self, r: &Value) -> u32 {
        let message_id = r.pointer("/message/id").and_then(Value::as_str).map(str::to_string);
        let usage = r.pointer("/message/usage").map(|u| (usage(u), side_usage(u)));
        let existing = match (&message_id, &self.last_message) {
            (Some(id), Some((last, g))) if id == last => Some(*g),
            _ => None,
        };
        let g = match existing {
            Some(g) => g,
            None => {
                let g = self.t.first_group + self.t.model_calls.len() as u32;
                let model = r.pointer("/message/model").and_then(Value::as_str).map(str::to_string);
                self.t.model_calls.push(ModelCall {
                    message_id: message_id.clone(),
                    model,
                    records: 0,
                    usage: Usage::default(),
                    side: Vec::new(),
                });
                g
            }
        };
        self.last_message = message_id.map(|id| (id, g));
        let call = &mut self.t.model_calls[(g - self.t.first_group) as usize];
        call.records += 1;
        if let Some((u, side)) = usage {
            call.usage = u;
            call.side = side;
        }
        g
    }

    fn system(&mut self, r: &Value, ts: Option<Millis>, span: Span) -> Counted {
        match r.get("subtype").and_then(Value::as_str) {
            Some("compact_boundary") => {
                let trigger = r.pointer("/compactMetadata/trigger").and_then(Value::as_str).map(str::to_string);
                let pre_tokens = r.pointer("/compactMetadata/preTokens").and_then(Value::as_u64);
                self.push(ts, span, EventKind::Compaction { trigger, pre_tokens });
                Counted::Normal
            }
            Some("away_summary") => {
                let text = str_field(r, "content").unwrap_or_default();
                self.push(ts, span, EventKind::Away { text });
                Counted::Normal
            }
            Some("local_command") => {
                let text = str_field(r, "content").unwrap_or_default();
                self.push(ts, span, EventKind::LocalCommand { text });
                Counted::Normal
            }
            _ => Counted::Meta,
        }
    }

    fn tool_result(&mut self, block: &Value, extra: Option<&Value>, ts: Option<Millis>, span: Span) {
        let Some(id) = block.get("tool_use_id").and_then(Value::as_str) else { return };
        // A call has one result; a second one for the same id is not shown.
        let Some(pending) = self.calls.remove(id) else { return };
        let call_seq = pending.seq;
        let text = match block.get("content") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Array(parts)) => {
                parts.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n")
            }
            _ => String::new(),
        };
        let is_error = block.get("is_error").and_then(Value::as_bool).unwrap_or(false);
        let exit_code = EXIT_CODE.captures(&text).and_then(|c| c[1].parse().ok());
        let extra = extra.filter(|v| v.is_object());
        let interrupted = extra.and_then(|e| e.get("interrupted")).and_then(Value::as_bool).unwrap_or(false);
        let is_subagent_call = pending.kind == ToolKind::Subagent;
        let agent_id = extra.and_then(|e| e.get("agentId")).and_then(Value::as_str).map(str::to_string).or_else(|| {
            is_subagent_call.then(|| AGENT_ID.captures_iter(&text).last().map(|c| c[1].to_string())).flatten()
        });
        // What was written: a new file's `content` can differ from the call's (Claude Code stamps
        // files it writes to its memory folder).
        let patch_counts = extra.and_then(|e| e.get("structuredPatch")).and_then(count_patch).or_else(|| {
            let e = extra?;
            (e.get("type").and_then(Value::as_str) == Some("create"))
                .then(|| e.get("content").and_then(Value::as_str))
                .flatten()
                .map(|c| (line_count(c), 0))
        });
        let head = head_lines(&text, 6, 600);
        let tail = if text.lines().count() > 6 { tail_lines(&text, 6, 600) } else { String::new() };
        let result = ToolResult {
            ts,
            span,
            is_error,
            guessed: false,
            exit_code,
            interrupted,
            len: text.len() as u32,
            head,
            tail,
            agent_id,
        };
        // Without a patch the call's own counts stand (as when the call is in this part).
        let (added, removed) = patch_counts.map_or(pending.lines, |(a, r)| (Some(a), Some(r)));
        let here = call_seq.checked_sub(self.t.first_seq).and_then(|i| self.t.events.get_mut(i as usize));
        if let Some(Event { kind: EventKind::ToolCall(call), .. }) = here {
            if patch_counts.is_some() {
                call.lines_added = added;
                call.lines_removed = removed;
            }
            call.result = Some(result);
        } else {
            // The call was read in an earlier part; keep what the result says beside it.
            self.t.earlier_calls.push(EarlierCall {
                seq: call_seq,
                ts: pending.ts,
                call: ToolCall {
                    id: id.to_string(),
                    name: pending.name,
                    kind: pending.kind,
                    command: None,
                    description: None,
                    path: None,
                    pattern: None,
                    lines_added: added,
                    lines_removed: removed,
                    more_files: Vec::new(),
                    result: Some(result),
                },
            });
        }
        self.push(ts, span, EventKind::ToolResult { call_seq });
    }

    fn finish(mut self, offset: u64, line: u32) -> (Trajectory, Resume) {
        let t = &self.t;
        let last_call = self
            .last_message
            .as_ref()
            .map(|(_, g)| (*g, ModelCall { records: 0, ..t.model_calls[(g - t.first_group) as usize].clone() }));
        let resume = Resume {
            offset,
            line,
            next_seq: t.first_seq + t.events.len() as u32,
            next_group: t.first_group + t.model_calls.len() as u32,
            calls: std::mem::take(&mut self.calls),
            last_call,
            id: t.id.clone(),
            ai_title: t.title.clone(),
            custom_title: self.custom_title.clone(),
            cwd: t.cwd.clone(),
            git_branch: t.git_branch.clone(),
            model: t.model.clone(),
            started: t.started,
            ended: t.ended,
            cost_usd: t.cost_usd,
        };
        if let Some(t) = self.custom_title.take() {
            self.t.title = Some(t);
        }
        // A call carried over from the previous part was counted there.
        let skip = usize::from(self.t.continues_call);
        let mut total = Usage::default();
        self.t.model_calls.iter().skip(skip).for_each(|c| total.add(&c.usage));
        self.t.usage = total;
        (self.t, resume)
    }
}

enum Counted {
    Normal,
    Meta,
    Sidechain,
    Unknown,
}

fn usage(u: &Value) -> Usage {
    let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
    Usage {
        input: n("input_tokens"),
        output: n("output_tokens"),
        cache_read: n("cache_read_input_tokens"),
        cache_write: n("cache_creation_input_tokens"),
    }
}

/// `usage.iterations` entries that are not part of the top-level numbers: the top-level
/// numbers are the sum of the `message` entries; other types (an advisor model) are extra.
fn side_usage(u: &Value) -> Vec<SideUsage> {
    let Some(Value::Array(it)) = u.get("iterations") else { return Vec::new() };
    it.iter()
        .filter_map(|x| {
            let kind = x.get("type").and_then(Value::as_str)?;
            (kind != "message").then(|| SideUsage {
                kind: kind.to_string(),
                model: x.get("model").and_then(Value::as_str).map(str::to_string),
                usage: usage(x),
            })
        })
        .collect()
}

fn str_field(r: &Value, key: &str) -> Option<String> {
    r.get(key).and_then(Value::as_str).map(str::to_string)
}

fn tool_kind(name: &str) -> ToolKind {
    match name {
        "Read" | "NotebookRead" => ToolKind::Read,
        "Grep" | "Glob" | "LS" => ToolKind::Search,
        "Edit" | "MultiEdit" | "NotebookEdit" => ToolKind::Edit,
        "Write" => ToolKind::Write,
        "Bash" => ToolKind::Shell,
        "WebFetch" | "WebSearch" => ToolKind::Web,
        "Agent" | "Task" => ToolKind::Subagent,
        "TodoWrite" | "TaskCreate" | "TaskUpdate" | "TaskList" | "TaskGet" => ToolKind::Bookkeeping,
        _ => ToolKind::Other,
    }
}

fn tool_call(block: &Value) -> ToolCall {
    let name = block.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    let input = block.get("input").cloned().unwrap_or(Value::Null);
    let s = |k: &str| input.get(k).and_then(Value::as_str).map(str::to_string);
    let kind = tool_kind(&name);
    let path = s("file_path").or_else(|| s("notebook_path")).or_else(|| s("url")).or_else(|| match kind {
        ToolKind::Search => s("path"),
        _ => None,
    });
    let pattern = s("pattern").or_else(|| s("query"));
    let (lines_added, lines_removed) = match name.as_str() {
        // Until the result's patch says (it does for most edits).
        "Edit" => match (s("old_string"), s("new_string")) {
            (Some(o), Some(n)) => {
                let (a, r) = replaced_counts(&o, &n);
                (Some(a), Some(r))
            }
            _ => (None, None),
        },
        "MultiEdit" => {
            let edits = input.get("edits").and_then(Value::as_array);
            let pairs = edits.map(|es| {
                es.iter().fold((0, 0), |(a, r), e| {
                    let g = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or("");
                    let (x, y) = replaced_counts(g("old_string"), g("new_string"));
                    (a + x, r + y)
                })
            });
            (pairs.map(|p| p.0), pairs.map(|p| p.1))
        }
        "Write" => (s("content").map(|t| line_count(&t)), Some(0)),
        _ => (None, None),
    };
    ToolCall {
        id: block.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
        kind,
        command: s("command"),
        description: s("description").map(|d| cut_chars(&d, 200)),
        path,
        pattern,
        lines_added,
        lines_removed,
        more_files: Vec::new(),
        result: None,
        name,
    }
}

fn line_count(s: &str) -> u32 {
    if s.is_empty() { 0 } else { s.lines().count() as u32 }
}

/// Count `+` and `-` lines in Claude Code's `structuredPatch` (a list of hunks with `lines`).
fn count_patch(v: &Value) -> Option<(u32, u32)> {
    // A new file's patch is empty: the call's content says how many lines it has.
    let hunks = v.as_array().filter(|h| !h.is_empty())?;
    let (mut added, mut removed) = (0, 0);
    for h in hunks {
        for line in h.get("lines").and_then(Value::as_array).into_iter().flatten() {
            match line.as_str().and_then(|l| l.chars().next()) {
                Some('+') => added += 1,
                Some('-') => removed += 1,
                _ => {}
            }
        }
    }
    Some((added, removed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write(dir: &Path, name: &str, body: &str) -> PathBuf {
        let p = dir.join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        let mut f = fs::File::create(&p).unwrap();
        f.write_all(body.as_bytes()).unwrap();
        p
    }

    const SESSION: &str = concat!(
        r#"{"type":"user","sessionId":"s1","cwd":"/w/app","timestamp":"2026-12-12T10:00:00Z","message":{"role":"user","content":"修一下导入"}}"#,
        "\n",
        r#"{"type":"assistant","timestamp":"2026-12-12T10:00:05Z","message":{"model":"m1","content":[{"type":"thinking","thinking":"","signature":"abc"}]}}"#,
        "\n",
        r#"{"type":"assistant","timestamp":"2026-12-12T10:00:06Z","message":{"model":"m1","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"cargo test","description":"Run tests"}}]}}"#,
        "\n",
        r#"{"type":"user","timestamp":"2026-12-12T10:00:09Z","message":{"content":[{"type":"tool_result","tool_use_id":"t1","is_error":true,"content":"Exit code 101\nfailed"}]},"toolUseResult":{"stdout":"","interrupted":false}}"#,
        "\n",
        r#"{"type":"assistant","isSidechain":true,"message":{"content":[]}}"#,
        "\n",
        r#"{"type":"ai-title","aiTitle":"修导入"}"#,
        "\n",
        r#"{"type":"brand-new-type"}"#,
        "\n",
        "not json\n",
        r#"{"type":"user","timestamp":"2026-12-12T10:01:00Z","message":{"content":"[Request interrupted by user]"}}"#,
        "\n",
        r#"{"type":"system","subtype":"compact_boundary","compactMetadata":{"trigger":"auto","preTokens":150000}}"#,
        "\n",
        r#"{"type":"user","message":{"content":"<task-notification><status>failed</status></task-notification>"}}"#,
        "\n",
        r#"{"type":"assistant","message":{"content":[{"type":"text","text":"do"#,
    );

    #[test]
    fn reads_a_session_and_counts_every_line() {
        let dir = tempfile::tempdir().unwrap();
        let p = write(dir.path(), "proj/s1.jsonl", SESSION);
        let t = read_session(&p).unwrap();
        assert_eq!(t.id, "s1");
        assert_eq!(t.title.as_deref(), Some("修导入"));
        assert_eq!(t.cwd.as_deref(), Some("/w/app"));
        assert_eq!(t.model.as_deref(), Some("m1"));
        let c = &t.counts;
        assert_eq!((c.lines, c.records, c.broken, c.sidechain, c.meta, c.unknown), (12, 10, 2, 1, 1, 1));
        assert!(c.conserved(), "{c:?}");
        let kinds: Vec<&str> = t
            .events
            .iter()
            .map(|e| match &e.kind {
                EventKind::Prompt { origin: TurnOrigin::Human, .. } => "prompt",
                EventKind::Prompt { origin: TurnOrigin::System, .. } => "system",
                EventKind::Thinking { .. } => "thinking",
                EventKind::ToolCall(_) => "call",
                EventKind::ToolResult { .. } => "result",
                EventKind::Unknown { .. } => "unknown",
                EventKind::Broken { reason: BrokenReason::InvalidJson } => "broken",
                EventKind::Broken { reason: BrokenReason::Unfinished } => "unfinished",
                EventKind::Interrupt => "interrupt",
                EventKind::Compaction { .. } => "compaction",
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
                "unknown",
                "broken",
                "interrupt",
                "compaction",
                "system",
                "unfinished"
            ]
        );
        let call = t.tool_call(2).unwrap();
        assert_eq!(call.kind, ToolKind::Shell);
        assert_eq!(call.description.as_deref(), Some("Run tests"));
        let r = call.result.as_ref().unwrap();
        assert!(r.is_error);
        assert_eq!(r.exit_code, Some(101));
        assert_eq!(t.fidelity.thinking_without_text, 1);
        assert_eq!(t.events[0].span.line, 1);
        assert_eq!(&SESSION.as_bytes()[t.events[2].span.offset as usize..][..1], b"{");
    }

    #[test]
    fn subagents_are_attached() {
        let dir = tempfile::tempdir().unwrap();
        let p = write(dir.path(), "proj/s2.jsonl", r#"{"type":"user","message":{"content":"hi"}}"#);
        write(
            dir.path(),
            "proj/s2/subagents/agent-a1.jsonl",
            concat!(r#"{"type":"user","isSidechain":true,"message":{"content":"look"}}"#, "\n"),
        );
        let t = read_session(&p).unwrap();
        assert_eq!(t.subagents.len(), 1);
        assert_eq!(t.subagents[0].agent_id, "a1");
        assert_eq!(t.subagents[0].trajectory.counts.shown, 1);
        assert_eq!(discover(dir.path()), vec![p]);
    }

    /// Inside a subagent file a nested subagent's id is only in the result text.
    #[test]
    fn nested_subagent_id_comes_from_the_result_text() {
        let dir = tempfile::tempdir().unwrap();
        let body = concat!(
            r#"{"type":"user","isSidechain":true,"message":{"content":"look around"}}"#,
            "\n",
            r#"{"type":"assistant","isSidechain":true,"message":{"content":[{"type":"tool_use","id":"t1","name":"Agent","input":{"description":"dig"}}]}}"#,
            "\n",
            r#"{"type":"user","isSidechain":true,"message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":[{"type":"text","text":"found it"},{"type":"text","text":"agentId: a9f (use SendMessage to continue)"}]}]}}"#,
            "\n",
            r#"{"type":"assistant","isSidechain":true,"message":{"content":[{"type":"tool_use","id":"t2","name":"Bash","input":{"command":"echo"}}]}}"#,
            "\n",
            r#"{"type":"user","isSidechain":true,"message":{"content":[{"type":"tool_result","tool_use_id":"t2","content":"agentId: zz"}]}}"#,
            "\n",
        );
        let p = write(dir.path(), "s/subagents/agent-a1.jsonl", body);
        let t = read_file(&p, true).unwrap();
        let ids: Vec<Option<String>> = t
            .events
            .iter()
            .filter_map(|e| match &e.kind {
                EventKind::ToolCall(c) => Some(c.result.as_ref().and_then(|r| r.agent_id.clone())),
                _ => None,
            })
            .collect();
        // Only a subagent call takes an id from its text; a shell printing the words does not.
        assert_eq!(ids, [Some("a9f".to_string()), None]);
    }

    #[test]
    fn records_of_one_response_count_usage_once() {
        let dir = tempfile::tempdir().unwrap();
        let u = r#""usage":{"input_tokens":10,"output_tokens":40,"cache_read_input_tokens":500,"cache_creation_input_tokens":7}"#;
        let body = [
            r#"{"type":"user","message":{"content":"go"}}"#.to_string(),
            format!(r#"{{"type":"assistant","message":{{"id":"m1","model":"x-1",{u},"content":[{{"type":"thinking","thinking":"hm"}}]}}}}"#),
            format!(r#"{{"type":"assistant","message":{{"id":"m1","model":"x-1",{u},"content":[{{"type":"text","text":"ok"}}]}}}}"#),
            format!(r#"{{"type":"assistant","message":{{"id":"m1","model":"x-1",{u},"content":[{{"type":"tool_use","id":"t1","name":"Bash","input":{{"command":"ls"}}}}]}}}}"#),
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"a"}]}}"#.to_string(),
            r#"{"type":"assistant","message":{"id":"m2","usage":{"input_tokens":1,"output_tokens":2,"iterations":[{"type":"message","input_tokens":1,"output_tokens":2},{"type":"advisor_message","model":"big-1","input_tokens":900,"output_tokens":30}]},"content":[{"type":"text","text":"done"}]}}"#.to_string(),
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"no id"}]}}"#.to_string(),
        ]
        .join("\n")
            + "\n";
        let p = write(dir.path(), "s.jsonl", &body);
        let t = read_file(&p, false).unwrap();
        assert_eq!(t.model_calls.len(), 3);
        assert_eq!(t.model_calls[0].records, 3);
        assert_eq!(t.model_calls[0].message_id.as_deref(), Some("m1"));
        assert_eq!(t.model_calls[2].message_id, None);
        assert_eq!(t.usage, Usage { input: 11, output: 42, cache_read: 500, cache_write: 7 });
        let groups: Vec<Option<u32>> = t.events.iter().map(|e| e.call_group).collect();
        // prompt, thinking, text, call, result, text, text
        assert_eq!(groups, [None, Some(0), Some(0), Some(0), None, Some(1), Some(2)]);
        assert_eq!(t.model_call(3).map(|c| c.records), Some(3));
        // The advisor's tokens are not in the call's own usage; they are kept beside it.
        assert!(t.model_calls[0].side.is_empty());
        assert_eq!(
            t.model_calls[1].side,
            [SideUsage {
                kind: "advisor_message".into(),
                model: Some("big-1".into()),
                usage: Usage { input: 900, output: 30, ..Usage::default() }
            }]
        );
        assert!(t.counts.conserved());
    }
}
