//! TSM (Trajectory Semantic Model), the subset needed for reading one session (05 M1-1).
//!
//! An adapter turns one source file into a [`Trajectory`]: an ordered list of [`Event`]s,
//! each pointing back at the bytes it came from ([`Span`]). Views (the reader, the overview)
//! are built from this in `tscope-service`; nothing here knows about turns or segments.
//!
//! Numbering (03 §8): `seq` numbers every event from 0 in file order and is internal.
//! The "第 N 步" shown to people only counts tool calls and restarts at 1 in every turn;
//! the reader computes it.

use serde::{Deserialize, Serialize};

/// Where a trajectory came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Harness {
    ClaudeCode,
    Codex,
    Pi,
    Dataset,
    /// A file no adapter knows, read as its records (06 M6-10): opened, never indexed.
    Other,
}

impl Harness {
    pub fn id(self) -> &'static str {
        match self {
            Harness::ClaudeCode => "claude_code",
            Harness::Codex => "codex",
            Harness::Pi => "pi",
            Harness::Dataset => "dataset",
            Harness::Other => "other",
        }
    }
}

/// The bytes one record occupies in its source file. `line` counts from 1 (03 §8, C5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Span {
    pub line: u32,
    pub offset: u64,
    pub len: u32,
}

/// Milliseconds since the Unix epoch, UTC.
pub type Millis = i64;

/// What starts a turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnOrigin {
    /// You typed something.
    Human,
    /// The harness started the turn: a background task notification, a scheduled task.
    System,
}

/// Coarse tool family, decided by the adapter from the tool name alone.
/// The activity (查看 / 修改 / 验证 …) is decided later by the reader's rule table,
/// which also looks at the command text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    Read,
    Search,
    Edit,
    Write,
    Shell,
    Web,
    Subagent,
    Bookkeeping,
    Other,
}

/// One tool call and, once it arrives, its result.
#[derive(Clone, Debug, Serialize)]
pub struct ToolCall {
    /// The harness's id for the call (`toolu_…`); pairs the call with its result.
    pub id: String,
    pub name: String,
    pub kind: ToolKind,
    /// Shell command text (Bash, shell, pi bash).
    pub command: Option<String>,
    /// The harness's own one-line description (Claude Code Bash `description`, Agent `description`).
    pub description: Option<String>,
    /// File path for read / edit / write; URL for web tools.
    pub path: Option<String>,
    /// Search pattern (Grep, Glob) or query (WebSearch).
    pub pattern: Option<String>,
    /// Lines added and removed, when the call edits a file and the record says how.
    pub lines_added: Option<u32>,
    pub lines_removed: Option<u32>,
    /// More files the same call changed (a Codex patch can touch several); `path` and the line
    /// counts above are the first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub more_files: Vec<FileEdit>,
    pub result: Option<ToolResult>,
}

/// A file a call changed and by how many lines.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct FileEdit {
    pub path: String,
    pub added: u32,
    pub removed: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct ToolResult {
    pub ts: Option<Millis>,
    pub span: Span,
    pub is_error: bool,
    /// The error is not in the record: it was read off the output (a dataset of text actions,
    /// 12-24 1C). Counted as an error all the same; drawn apart.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub guessed: bool,
    /// Exit code when the harness records one or the output states it.
    pub exit_code: Option<i32>,
    pub interrupted: bool,
    /// Size of the result text in bytes.
    pub len: u32,
    /// First and last few lines of the result text, for titles and summaries.
    pub head: String,
    pub tail: String,
    /// The subagent this call started, if it was a subagent call.
    pub agent_id: Option<String>,
}

// Tool calls are the biggest variant and also about half of all events, so boxing them would
// add an allocation to most events without saving much memory.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventKind {
    /// Starts a turn. `text` is the whole message.
    Prompt { origin: TurnOrigin, text: String },
    /// "[Request interrupted by user]".
    Interrupt,
    /// Text the agent wrote.
    AgentText { text: String },
    /// Model thinking. Often only a signature is stored; `text` is then empty.
    Thinking { text: String, signature_len: u32 },
    /// A tool call. Its result, when it arrives, is stored on the call and also
    /// marked by a later [`EventKind::ToolResult`] event so its position is known.
    ToolCall(ToolCall),
    /// Points at the [`EventKind::ToolCall`] event (by `seq`) this result belongs to.
    ToolResult { call_seq: u32 },
    /// Context compaction.
    Compaction { trigger: Option<String>, pre_tokens: Option<u64> },
    /// The harness's summary of a long absence (Claude Code `away_summary`).
    Away { text: String },
    /// The conversation went back to an earlier point here (pi `/tree`) and continued; `left`
    /// records on the routes left behind are not shown. `summary`: the harness's summary of
    /// the route left behind, when it wrote one.
    Branch { summary: Option<String>, left: u32 },
    /// A slash command or its output shown in the transcript; never starts a turn.
    LocalCommand { text: String },
    /// A record the adapter knows but does not show (telemetry, titles, permission modes …).
    Meta { record_type: String },
    /// A record type the adapter does not know. Shown as "未识别的记录" (03 §8 C4).
    Unknown { record_type: String },
    /// A line that is not valid JSON / UTF-8, or a half-written last line (01 ING-8).
    Broken { reason: BrokenReason },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BrokenReason {
    InvalidJson,
    InvalidUtf8,
    /// The last line has no newline yet: the file is still being written.
    Unfinished,
}

#[derive(Clone, Debug, Serialize)]
pub struct Event {
    pub seq: u32,
    pub ts: Option<Millis>,
    pub span: Span,
    pub kind: EventKind,
    /// The model call this event came from: an index into [`Trajectory::model_calls`].
    /// Only agent output (text, thinking, tool calls) has one.
    pub call_group: Option<u32>,
}

/// Token counts of one model call, or a sum of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl Usage {
    pub fn add(&mut self, o: &Usage) {
        self.input += o.input;
        self.output += o.output;
        self.cache_read += o.cache_read;
        self.cache_write += o.cache_write;
    }

    pub fn is_zero(&self) -> bool {
        *self == Usage::default()
    }
}

/// One model call (one API response). Claude Code writes one record per content block, all
/// with the same `message.id` and the same usage (02 §3.1); they are merged here so usage
/// is counted once.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelCall {
    /// The harness's id for the response (`msg_…`), when it records one.
    pub message_id: Option<String>,
    pub model: Option<String>,
    /// Records the response was split into.
    pub records: u32,
    /// What the harness records as this call's usage.
    pub usage: Usage,
    /// Usage of other models consulted inside the call and not included in `usage`
    /// (Claude Code `usage.iterations` entries of type `advisor_message`). Each is billed at
    /// its own model's price.
    pub side: Vec<SideUsage>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SideUsage {
    /// The iteration type as recorded (`advisor_message`).
    pub kind: String,
    pub model: Option<String>,
    pub usage: Usage,
}

/// How complete the record is (01 ING-7).
#[derive(Clone, Debug, Default, Serialize)]
pub struct Fidelity {
    /// Thinking blocks with a signature but no text.
    pub thinking_without_text: u32,
    pub unknown_records: u32,
    pub broken_lines: u32,
}

/// Counts kept while reading, so "读入数守恒" can be checked (05 M1-2):
/// `lines == records + broken` and `records == shown + sidechain + meta + unknown`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct IngestCounts {
    /// Non-empty lines in the file.
    pub lines: u32,
    /// Lines that parsed as JSON objects.
    pub records: u32,
    /// Lines that did not (each becomes a [`EventKind::Broken`] event).
    pub broken: u32,
    /// Records that produced at least one event.
    pub shown: u32,
    /// Records skipped because they belong to a subagent stored inline (sidechain), or to a
    /// route of a branching session that is not the one shown (pi).
    pub sidechain: u32,
    /// Known records that are not shown (telemetry, titles, permission modes …).
    pub meta: u32,
    /// Records of a type the adapter does not know (each becomes an [`EventKind::Unknown`] event).
    pub unknown: u32,
}

impl IngestCounts {
    /// Whether every line is accounted for exactly once.
    pub fn conserved(&self) -> bool {
        self.lines == self.records + self.broken
            && self.records == self.shown + self.sidechain + self.meta + self.unknown
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Trajectory {
    /// Session id (Claude Code `sessionId`), or the file stem.
    pub id: String,
    pub harness: Harness,
    pub path: String,
    /// Title the harness wrote (`ai-title`, `custom-title`).
    pub title: Option<String>,
    /// The trajectory this one was started from, when the record names it (a Codex thread's
    /// `parent_thread_id`). Claude Code subagents are linked by where their files are instead.
    pub parent_id: Option<String>,
    pub cwd: Option<String>,
    pub git_branch: Option<String>,
    pub model: Option<String>,
    pub started: Option<Millis>,
    pub ended: Option<Millis>,
    pub cost_usd: Option<f64>,
    /// The part of `cost_usd` copied from the session this one was forked from (pi copies the
    /// entries up to the fork, costs included); counted there already.
    pub cost_inherited_usd: Option<f64>,
    /// For a trajectory from a dataset (an evaluation run or an RL rollout): which task, which
    /// sample, and how it was scored.
    pub eval: Option<Eval>,
    /// Sum of [`ModelCall::usage`] over `model_calls` (this file only, not its subagents).
    pub usage: Usage,
    pub model_calls: Vec<ModelCall>,
    pub events: Vec<Event>,
    /// Subagents started from this trajectory, keyed by agent id.
    pub subagents: Vec<Subagent>,
    pub fidelity: Fidelity,
    pub counts: IngestCounts,
    /// `seq` of `events[0]`. 0 for a whole file; a later part read from a checkpoint
    /// (a delta) starts where the previous part stopped.
    pub first_seq: u32,
    /// Index of `model_calls[0]`, likewise.
    pub first_group: u32,
    /// A delta whose first records belong to a call that started in the previous part:
    /// `model_calls[0]` is that call again, holding only the records in this part, and its
    /// usage is not in `usage` (it was counted with the previous part).
    pub continues_call: bool,
    /// Calls from before `first_seq` whose results are in this delta, with the call's time.
    /// Empty for a whole file, where the result is stored on the call itself.
    pub earlier_calls: Vec<EarlierCall>,
}

/// How a dataset trajectory was scored (03 §6.4). Every field is what the row says; a missing
/// reward is None, never 0 ("没有奖励" is not "奖励为 0").
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Eval {
    /// The dataset, as `org/name` or the file it came from.
    pub dataset: String,
    /// The row in the dataset, counted from 0.
    pub row: u64,
    /// Which of the row's samples, when one row holds several.
    pub sample: Option<u32>,
    pub task_id: Option<String>,
    /// Samples of the same task in one RL step share a group.
    pub group: Option<String>,
    pub train_step: Option<i64>,
    pub reward: Option<f64>,
    /// The reward's parts, as the row names them.
    pub reward_parts: Vec<(String, f64)>,
    /// The reward at or above which a sample counts as passed (the mapping says).
    pub pass_at: Option<f64>,
    pub resolved: Option<bool>,
    /// How the run ended, as the row says (`submitted`, `exit_context`, …).
    pub exit_status: Option<String>,
    /// The mapping counts this ending as a problem of the environment, not of the agent
    /// (06 M6-15): such a sample is left out of the pass rate unless it passed.
    pub infra: bool,
    /// What the RL trainer computed for this sample (06 M6-7), when the dump keeps it.
    pub advantage: Option<f64>,
    /// `group` was not in the dump: it was derived (from the prompt and the step).
    pub group_derived: bool,
}

impl Eval {
    /// Whether the sample passed, as the evaluation says: the row's resolved flag; else its
    /// reward against the mapping's pass line; else, with a reward but no line, above 0. None:
    /// not evaluated. The one definition; the index's `outcomes` view writes the same in SQL.
    pub fn raw_passed(&self) -> Option<bool> {
        self.resolved.or_else(|| {
            let r = self.reward?;
            Some(match self.pass_at {
                Some(p) => r >= p - 1e-9,
                None => r > 0.0,
            })
        })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct EarlierCall {
    pub seq: u32,
    pub ts: Option<Millis>,
    pub call: ToolCall,
}

#[derive(Clone, Debug, Serialize)]
pub struct Subagent {
    pub agent_id: String,
    pub trajectory: Trajectory,
}

impl Trajectory {
    /// The event with this `seq`, if it is in this part.
    pub fn event(&self, seq: u32) -> Option<&Event> {
        self.events.get(seq.checked_sub(self.first_seq)? as usize)
    }

    pub fn tool_call(&self, seq: u32) -> Option<&ToolCall> {
        match self.event(seq).map(|e| &e.kind) {
            Some(EventKind::ToolCall(c)) => Some(c),
            Some(_) => None,
            None => self.earlier_calls.iter().find(|c| c.seq == seq).map(|c| &c.call),
        }
    }

    /// When a tool call was made, wherever it is.
    pub fn call_ts(&self, seq: u32) -> Option<Millis> {
        match self.event(seq) {
            Some(e) => e.ts,
            None => self.earlier_calls.iter().find(|c| c.seq == seq).and_then(|c| c.ts),
        }
    }

    /// The model call an event came from, if it started in this part.
    pub fn model_call(&self, seq: u32) -> Option<&ModelCall> {
        let g = self.event(seq)?.call_group?;
        self.model_calls.get(g.checked_sub(self.first_group)? as usize)
    }

    /// Append the next part of the same file (read from the checkpoint this one stopped at).
    /// The result is what reading the whole file at once gives.
    pub fn extend(&mut self, d: Trajectory) {
        debug_assert_eq!(d.first_seq as usize, self.first_seq as usize + self.events.len());
        for e in d.earlier_calls {
            if let Some(Event { kind: EventKind::ToolCall(c), .. }) =
                e.seq.checked_sub(self.first_seq).and_then(|i| self.events.get_mut(i as usize))
            {
                c.result = e.call.result;
                c.lines_added = e.call.lines_added;
                c.lines_removed = e.call.lines_removed;
            }
        }
        // Metadata: the delta was started from this part's, so it is the newer.
        self.id = d.id;
        self.title = d.title;
        self.cwd = d.cwd;
        self.git_branch = d.git_branch;
        self.model = d.model;
        self.started = d.started;
        self.ended = d.ended;
        self.cost_usd = d.cost_usd;
        self.cost_inherited_usd = d.cost_inherited_usd;
        self.eval = d.eval;
        self.usage.add(&d.usage);
        let mut calls = d.model_calls.into_iter();
        if d.continues_call
            && let (Some(c), Some(last)) = (calls.next(), self.model_calls.last_mut())
        {
            last.records += c.records;
        }
        self.model_calls.extend(calls);
        self.events.extend(d.events);
        self.fidelity.thinking_without_text += d.fidelity.thinking_without_text;
        self.fidelity.unknown_records += d.fidelity.unknown_records;
        self.fidelity.broken_lines += d.fidelity.broken_lines;
        let (a, b) = (&mut self.counts, &d.counts);
        a.lines += b.lines;
        a.records += b.records;
        a.broken += b.broken;
        a.shown += b.shown;
        a.sidechain += b.sidechain;
        a.meta += b.meta;
        a.unknown += b.unknown;
    }

    pub fn subagent(&self, agent_id: &str) -> Option<&Trajectory> {
        self.subagents.iter().find(|s| s.agent_id == agent_id).map(|s| &s.trajectory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn traj(events: Vec<Event>) -> Trajectory {
        Trajectory {
            id: "t".into(),
            harness: Harness::ClaudeCode,
            path: "/x.jsonl".into(),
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
            events,
            subagents: Vec::new(),
            fidelity: Fidelity::default(),
            counts: IngestCounts::default(),
            first_seq: 0,
            first_group: 0,
            continues_call: false,
            earlier_calls: Vec::new(),
        }
    }

    fn call(id: &str) -> ToolCall {
        ToolCall {
            id: id.into(),
            name: "Read".into(),
            kind: ToolKind::Read,
            command: None,
            description: None,
            path: Some("a.rs".into()),
            pattern: None,
            lines_added: None,
            lines_removed: None,
            more_files: Vec::new(),
            result: None,
        }
    }

    #[test]
    fn conservation_needs_both_equations() {
        let mut c = IngestCounts { lines: 10, records: 9, broken: 1, shown: 6, sidechain: 1, meta: 1, unknown: 1 };
        assert!(c.conserved());
        c.meta = 0;
        assert!(!c.conserved());
        c.meta = 1;
        c.broken = 2;
        assert!(!c.conserved());
    }

    #[test]
    fn events_are_found_by_seq() {
        let span = Span::default();
        let t = traj(vec![
            Event {
                seq: 0,
                ts: None,
                span,
                kind: EventKind::Prompt { origin: TurnOrigin::Human, text: "hi".into() },
                call_group: None,
            },
            Event { seq: 1, ts: None, span, kind: EventKind::ToolCall(call("c1")), call_group: Some(0) },
        ]);
        assert!(t.tool_call(0).is_none());
        assert_eq!(t.tool_call(1).map(|c| c.id.as_str()), Some("c1"));
        assert!(t.tool_call(2).is_none());
        assert!(t.subagent("a").is_none());
    }

    #[test]
    fn serializes_with_tagged_kinds() {
        let e = Event {
            seq: 3,
            ts: Some(1),
            span: Span { line: 4, offset: 10, len: 5 },
            kind: EventKind::Interrupt,
            call_group: None,
        };
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["kind"]["type"], "interrupt");
        assert_eq!(v["span"]["line"], 4);
        assert_eq!(Harness::Codex.id(), "codex");
    }
}
