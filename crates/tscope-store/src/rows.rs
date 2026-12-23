//! The rows of the two segment files: `steps.parquet` (one row per event) and `traj.parquet`
//! (one row per trajectory). Only columns the adapters fill today (02 §3.2, §3.3 list more).
//!
//! No row is ever patched after it is written (M2-2 appends delta segments): facts that
//! arrive later live on the later row. A tool result's status is on the result row, which
//! points back at its call with `pair_seq`; a model call's usage is on its first block.
//!
//! No session text except titles, paths and tool names: the preview column waits for the
//! redaction 02 §10 asks for.

use std::sync::Arc;

use anyhow::{Result, anyhow};
use arrow::array::{
    Array, ArrayRef, BooleanArray, Float64Array, Int32Array, Int64Array, StringArray, UInt32Array, UInt64Array,
};
use arrow::datatypes::{Field, Schema};
use arrow::record_batch::RecordBatch;
use sha2::{Digest, Sha256};
use tscope_model::{EventKind, Trajectory, TurnOrigin, Usage};

/// A field type that maps to one nullable Arrow column.
pub trait Col: Sized {
    type Item;
    fn opt(&self) -> Option<Self::Item>;
    fn from_opt(v: Option<Self::Item>) -> Self;
}

macro_rules! col {
    ($($t:ty),*) => {$(
        impl Col for $t {
            type Item = $t;
            fn opt(&self) -> Option<$t> { Some(self.clone()) }
            fn from_opt(v: Option<$t>) -> Self { v.unwrap_or_default() }
        }
        impl Col for Option<$t> {
            type Item = $t;
            fn opt(&self) -> Option<$t> { self.clone() }
            fn from_opt(v: Option<$t>) -> Self { v }
        }
    )*};
}
col!(u32, u64, i32, i64, f64, bool, String);

/// Reads one value out of an Arrow array.
trait Get {
    type Item;
    fn get(&self, i: usize) -> Self::Item;
}

macro_rules! get {
    ($($a:ty => $t:ty),*) => {$(
        impl Get for $a {
            type Item = $t;
            fn get(&self, i: usize) -> $t { self.value(i) }
        }
    )*};
}
get!(UInt32Array => u32, UInt64Array => u64, Int32Array => i32, Int64Array => i64, Float64Array => f64, BooleanArray => bool);

impl Get for StringArray {
    type Item = String;
    fn get(&self, i: usize) -> String {
        self.value(i).to_string()
    }
}

macro_rules! table {
    ($(#[$m:meta])* $name:ident { $($(#[$fm:meta])* $f:ident : $t:ty => $arr:ty),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct $name { $($(#[$fm])* pub $f: $t),* }

        impl $name {
            /// The segment's columns (what [`Self::to_batch`] writes).
            pub fn schema() -> Schema {
                (*Self::to_batch(&[]).schema()).clone()
            }

            pub fn to_batch(rows: &[Self]) -> RecordBatch {
                let mut fields = Vec::new();
                let mut cols: Vec<ArrayRef> = Vec::new();
                $(
                    let a = <$arr>::from(rows.iter().map(|r| Col::opt(&r.$f)).collect::<Vec<_>>());
                    fields.push(Field::new(stringify!($f), a.data_type().clone(), true));
                    cols.push(Arc::new(a));
                )*
                RecordBatch::try_new(Arc::new(Schema::new(fields)), cols).expect("columns match the schema")
            }

            pub fn from_batch(b: &RecordBatch) -> Result<Vec<Self>> {
                let mut out = vec![Self::default(); b.num_rows()];
                $(
                    let a = b
                        .column_by_name(stringify!($f))
                        .and_then(|c| c.as_any().downcast_ref::<$arr>())
                        .ok_or_else(|| anyhow!("column {} missing or of another type", stringify!($f)))?;
                    for (i, r) in out.iter_mut().enumerate() {
                        r.$f = Col::from_opt(if a.is_null(i) { None } else { Some(a.get(i)) });
                    }
                )*
                Ok(out)
            }
        }
    };
}

table! {
    /// One event.
    StepRow {
        traj_id: u64 => UInt64Array,
        seq: u32 => UInt32Array,
        /// 第 N 回合 as the reader shows it; 0 before the first prompt.
        turn: u32 => UInt32Array,
        /// 第 N 步 within the turn; 0 for anything that is not a tool call.
        step: u32 => UInt32Array,
        kind: String => StringArray,
        call_group: Option<u32> => UInt32Array,
        // On the first block of a model call only.
        message_id: Option<String> => StringArray,
        model: Option<String> => StringArray,
        tok_in: Option<u64> => UInt64Array,
        tok_out: Option<u64> => UInt64Array,
        tok_cache_read: Option<u64> => UInt64Array,
        tok_cache_write: Option<u64> => UInt64Array,
        /// Another model consulted inside the call (an advisor), billed at its own price.
        side_model: Option<String> => StringArray,
        side_tok_in: Option<u64> => UInt64Array,
        side_tok_out: Option<u64> => UInt64Array,
        /// Milliseconds since the epoch, UTC.
        ts: Option<i64> => Int64Array,
        // Tool calls.
        tool_name: Option<String> => StringArray,
        tool_cat: Option<String> => StringArray,
        /// A shell command that runs tests (by its words: `cargo test`, `pytest`, …).
        is_test: Option<bool> => BooleanArray,
        call_id: Option<String> => StringArray,
        path: Option<String> => StringArray,
        // Tool results: everything known about how the call went.
        pair_seq: Option<u32> => UInt32Array,
        is_error: Option<bool> => BooleanArray,
        exit_code: Option<i32> => Int32Array,
        interrupted: Option<bool> => BooleanArray,
        dur_ms: Option<i64> => Int64Array,
        lines_added: Option<u32> => UInt32Array,
        lines_removed: Option<u32> => UInt32Array,
        result_len: Option<u32> => UInt32Array,
        agent_id: Option<String> => StringArray,
        // Where the record is in the source file.
        line: u32 => UInt32Array,
        offset: u64 => UInt64Array,
        len: u32 => UInt32Array,
    }
}

table! {
    /// One trajectory.
    TrajRow {
        traj_id: u64 => UInt64Array,
        native_id: String => StringArray,
        harness: String => StringArray,
        path: String => StringArray,
        parent_traj_id: Option<u64> => UInt64Array,
        agent_id: Option<String> => StringArray,
        title: Option<String> => StringArray,
        /// The first thing you asked (its first line, at most 60 characters): a list's title
        /// when the harness wrote none (Codex).
        first_prompt: Option<String> => StringArray,
        /// The small strip of a list ([`crate::track::Track::encode`]), from all of the file's
        /// steps (worked out again whenever the file grows).
        track: Option<String> => StringArray,
        cwd: Option<String> => StringArray,
        git_branch: Option<String> => StringArray,
        model: Option<String> => StringArray,
        started: Option<i64> => Int64Array,
        ended: Option<i64> => Int64Array,
        n_events: u32 => UInt32Array,
        n_turns: u32 => UInt32Array,
        n_tool_calls: u32 => UInt32Array,
        n_tool_errors: u32 => UInt32Array,
        n_model_calls: u32 => UInt32Array,
        n_interrupts: u32 => UInt32Array,
        n_compactions: u32 => UInt32Array,
        /// Usage summed over this file's model calls. The same response can also appear in
        /// another file (a resumed or forked session); sum across files on `steps.message_id`.
        tok_in: u64 => UInt64Array,
        tok_out: u64 => UInt64Array,
        tok_cache_read: u64 => UInt64Array,
        tok_cache_write: u64 => UInt64Array,
        side_tok_in: u64 => UInt64Array,
        side_tok_out: u64 => UInt64Array,
        cost_usd: Option<f64> => Float64Array,
        /// The part of `cost_usd` a fork copied from its parent (counted there).
        cost_inherited_usd: Option<f64> => Float64Array,
        // A dataset trajectory's scoring (model `Eval`); null for a session.
        dataset: Option<String> => StringArray,
        task_id: Option<String> => StringArray,
        group_id: Option<String> => StringArray,
        sample_idx: Option<u32> => UInt32Array,
        train_step: Option<i64> => Int64Array,
        /// Null when the row has none (not 0).
        reward: Option<f64> => Float64Array,
        /// The reward's parts as a JSON object.
        reward_parts: Option<String> => StringArray,
        pass_at: Option<f64> => Float64Array,
        resolved: Option<bool> => BooleanArray,
        exit_status: Option<String> => StringArray,
        /// The mapping says this ending is the environment's problem (06 M6-15); null outside
        /// datasets.
        infra: Option<bool> => BooleanArray,
        /// The RL trainer's advantage for this sample (06 M6-7); null when the dump has none.
        advantage: Option<f64> => Float64Array,
        /// `group_id` was derived (from the prompt and the step), not in the dump.
        group_derived: Option<bool> => BooleanArray,
        /// One character per step (02 §3.4), for sequence patterns: `URRSXE!XE!T✓`.
        glyphs: String => StringArray,
        lines: u32 => UInt32Array,
        broken: u32 => UInt32Array,
        thinking_without_text: u32 => UInt32Array,
    }
}

/// One trajectory to store, with what the store cannot work out itself.
pub struct Doc {
    pub traj: Trajectory,
    /// Stable across re-reads: the harness's id for the trajectory, or its path below the
    /// source root.
    pub native_id: String,
    pub parent_native_id: Option<String>,
    pub agent_id: Option<String>,
    /// `(turn, step)` per event of `traj.events` (in that order), from the reader
    /// (`service::reader::numbering`).
    pub numbering: Vec<(u32, u32)>,
}

/// A stable 63-bit id from the harness and its native id (02 §3.2 `traj_id`).
pub fn traj_id(harness: &str, native_id: &str) -> u64 {
    let h = Sha256::new().chain_update(harness).chain_update(":").chain_update(native_id).finalize();
    u64::from_be_bytes(h[..8].try_into().unwrap()) >> 1
}

fn kind_name(k: &EventKind) -> &'static str {
    match k {
        EventKind::Prompt { origin: TurnOrigin::Human, .. } => "prompt",
        EventKind::Prompt { origin: TurnOrigin::System, .. } => "notification",
        EventKind::Interrupt => "interrupt",
        EventKind::AgentText { .. } => "agent_text",
        EventKind::Thinking { .. } => "thinking",
        EventKind::ToolCall(_) => "tool_call",
        EventKind::ToolResult { .. } => "tool_result",
        EventKind::Compaction { .. } => "compaction",
        EventKind::Away { .. } => "away",
        EventKind::Branch { .. } => "branch",
        EventKind::LocalCommand { .. } => "local_command",
        EventKind::Meta { .. } => "meta",
        EventKind::Unknown { .. } => "unknown",
        EventKind::Broken { .. } => "broken",
    }
}

pub fn step_rows(doc: &Doc) -> Vec<StepRow> {
    let t = &doc.traj;
    let traj_id = traj_id(t.harness.id(), &doc.native_id);
    // A call carried over from the previous part had its first block there.
    let mut first_of_call: Vec<bool> = (0..t.model_calls.len()).map(|i| i > 0 || !t.continues_call).collect();
    t.events
        .iter()
        .map(|e| {
            let (turn, step) = doc.numbering.get((e.seq - t.first_seq) as usize).copied().unwrap_or_default();
            let mut r = StepRow {
                traj_id,
                seq: e.seq,
                turn,
                step,
                kind: kind_name(&e.kind).to_string(),
                call_group: e.call_group,
                ts: e.ts,
                line: e.span.line,
                offset: e.span.offset,
                len: e.span.len,
                ..StepRow::default()
            };
            if let Some(i) = e.call_group.and_then(|g| g.checked_sub(t.first_group))
                && first_of_call.get(i as usize).copied().unwrap_or(false)
            {
                first_of_call[i as usize] = false;
                let c = &t.model_calls[i as usize];
                r.message_id = c.message_id.clone();
                r.model = c.model.clone();
                r.tok_in = Some(c.usage.input);
                r.tok_out = Some(c.usage.output);
                r.tok_cache_read = Some(c.usage.cache_read);
                r.tok_cache_write = Some(c.usage.cache_write);
                if let Some(s) = c.side.first() {
                    let mut side = Usage::default();
                    c.side.iter().for_each(|s| side.add(&s.usage));
                    r.side_model = s.model.clone();
                    r.side_tok_in = Some(side.input);
                    r.side_tok_out = Some(side.output);
                }
            }
            match &e.kind {
                EventKind::ToolCall(c) => {
                    r.tool_name = Some(c.name.clone());
                    r.tool_cat = Some(format!("{:?}", c.kind).to_lowercase());
                    r.call_id = Some(c.id.clone());
                    r.path = c.path.clone();
                    r.is_test = Some(c.command.as_deref().is_some_and(is_test_command));
                }
                EventKind::ToolResult { call_seq } => {
                    r.pair_seq = Some(*call_seq);
                    let call_ts = t.call_ts(*call_seq);
                    if let Some(c) = t.tool_call(*call_seq) {
                        r.tool_name = Some(c.name.clone());
                        r.lines_added = c.lines_added;
                        r.lines_removed = c.lines_removed;
                        if let Some(res) = &c.result {
                            r.is_error = Some(res.is_error);
                            r.exit_code = res.exit_code;
                            r.interrupted = Some(res.interrupted);
                            r.result_len = Some(res.len);
                            r.agent_id = res.agent_id.clone();
                            r.dur_ms = res.ts.zip(call_ts).map(|(a, b)| a - b);
                        }
                    }
                }
                _ => {}
            }
            r
        })
        .collect()
}

/// A shell command that runs tests, by its words.
pub fn is_test_command(cmd: &str) -> bool {
    const RUNNERS: [&str; 16] = [
        "cargo test",
        "cargo nextest",
        "pytest",
        "py.test",
        "go test",
        "npm test",
        "npm run test",
        "yarn test",
        "pnpm test",
        "jest",
        "vitest",
        "mvn test",
        "gradle test",
        "rspec",
        "phpunit",
        "unittest",
    ];
    let c = cmd.to_ascii_lowercase();
    RUNNERS.iter().any(|r| c.contains(r)) || c.contains("make test") || c.contains("tox ") || c == "tox"
}

/// The glyph of one event (02 §3.4), with `!` right after a call that failed (parallel calls
/// keep their own marks). Empty for events that are not steps (meta, unknown, …). A result
/// whose call was read in an earlier part marks the failure where the result is.
fn glyph(t: &tscope_model::Trajectory, e: &tscope_model::Event) -> String {
    let failed = |c: &tscope_model::ToolCall| c.result.as_ref().is_some_and(|r| r.is_error);
    match &e.kind {
        EventKind::ToolCall(c) => format!("{}{}", call_glyph(c), if failed(c) { "!" } else { "" }),
        EventKind::ToolResult { call_seq } if *call_seq < t.first_seq => {
            let earlier = t.earlier_calls.iter().find(|x| x.seq == *call_seq);
            if earlier.is_some_and(|x| failed(&x.call)) { "!".into() } else { String::new() }
        }
        _ => event_glyph(e).into(),
    }
}

fn call_glyph(c: &tscope_model::ToolCall) -> &'static str {
    use tscope_model::ToolKind;
    match c.kind {
        ToolKind::Read => "R",
        ToolKind::Edit | ToolKind::Write => "E",
        ToolKind::Search => "S",
        ToolKind::Web => "W",
        ToolKind::Subagent => "G",
        ToolKind::Shell if c.command.as_deref().is_some_and(is_test_command) => "T",
        ToolKind::Shell => "X",
        _ if c.name.starts_with("mcp__") => "M",
        _ => "?",
    }
}

fn event_glyph(e: &tscope_model::Event) -> &'static str {
    match &e.kind {
        EventKind::Prompt { origin: TurnOrigin::Human, .. } => "U",
        EventKind::AgentText { .. } => "A",
        EventKind::Thinking { .. } => "K",
        EventKind::Interrupt => "I",
        EventKind::Compaction { .. } => "C",
        _ => "",
    }
}

pub fn traj_row(doc: &Doc) -> TrajRow {
    let t = &doc.traj;
    let harness = t.harness.id();
    // A call carried over from the previous part was counted there.
    let skip = usize::from(t.continues_call);
    let mut side = Usage::default();
    t.model_calls.iter().skip(skip).flat_map(|c| &c.side).for_each(|s| side.add(&s.usage));
    let count = |f: fn(&EventKind) -> bool| t.events.iter().filter(|e| f(&e.kind)).count() as u32;
    TrajRow {
        traj_id: traj_id(harness, &doc.native_id),
        native_id: doc.native_id.clone(),
        harness: harness.to_string(),
        path: t.path.clone(),
        parent_traj_id: doc.parent_native_id.as_deref().map(|p| traj_id(harness, p)),
        agent_id: doc.agent_id.clone(),
        title: t.title.clone(),
        track: None,
        first_prompt: t.events.iter().find_map(|e| match &e.kind {
            EventKind::Prompt { origin: TurnOrigin::Human, text } => {
                let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
                Some(if line.chars().count() > 60 {
                    line.chars().take(59).chain(['…']).collect()
                } else {
                    line.to_string()
                })
            }
            _ => None,
        }),
        cwd: t.cwd.clone(),
        git_branch: t.git_branch.clone(),
        model: t.model.clone(),
        started: t.started,
        ended: t.ended,
        n_events: t.events.len() as u32,
        glyphs: {
            let mut g: String = t.events.iter().map(|e| glyph(t, e)).collect();
            // A dataset sample ends with how it was judged.
            if let Some(e) = &t.eval {
                // As evaluated: a person's 改判 is not in the index (it changes after indexing).
                match e.raw_passed() {
                    Some(true) => g.push('✓'),
                    Some(false) => g.push('✗'),
                    None => {}
                }
            }
            g
        },
        n_turns: doc.numbering.iter().map(|n| n.0).max().unwrap_or(0),
        n_tool_calls: count(|k| matches!(k, EventKind::ToolCall(_))),
        // Counted where the result is, which may be a later part than the call.
        n_tool_errors: t
            .events
            .iter()
            .filter_map(|e| match &e.kind {
                EventKind::ToolResult { call_seq } => t.tool_call(*call_seq)?.result.as_ref(),
                _ => None,
            })
            .filter(|r| r.is_error)
            .count() as u32,
        n_model_calls: (t.model_calls.len() - skip) as u32,
        n_interrupts: count(|k| matches!(k, EventKind::Interrupt)),
        n_compactions: count(|k| matches!(k, EventKind::Compaction { .. })),
        tok_in: t.usage.input,
        tok_out: t.usage.output,
        tok_cache_read: t.usage.cache_read,
        tok_cache_write: t.usage.cache_write,
        side_tok_in: side.input,
        side_tok_out: side.output,
        cost_usd: t.cost_usd,
        cost_inherited_usd: t.cost_inherited_usd,
        dataset: t.eval.as_ref().map(|e| e.dataset.clone()),
        task_id: t.eval.as_ref().and_then(|e| e.task_id.clone()),
        group_id: t.eval.as_ref().and_then(|e| e.group.clone()),
        sample_idx: t.eval.as_ref().and_then(|e| e.sample),
        train_step: t.eval.as_ref().and_then(|e| e.train_step),
        reward: t.eval.as_ref().and_then(|e| e.reward),
        reward_parts: t.eval.as_ref().filter(|e| !e.reward_parts.is_empty()).map(|e| {
            let o: serde_json::Map<String, serde_json::Value> =
                e.reward_parts.iter().map(|(k, v)| (k.clone(), serde_json::json!(v))).collect();
            serde_json::Value::Object(o).to_string()
        }),
        pass_at: t.eval.as_ref().and_then(|e| e.pass_at),
        resolved: t.eval.as_ref().and_then(|e| e.resolved),
        exit_status: t.eval.as_ref().and_then(|e| e.exit_status.clone()),
        infra: t.eval.as_ref().map(|e| e.infra),
        advantage: t.eval.as_ref().and_then(|e| e.advantage),
        group_derived: t.eval.as_ref().map(|e| e.group_derived),
        lines: t.counts.lines,
        broken: t.counts.broken,
        thinking_without_text: t.fidelity.thinking_without_text,
    }
}

/// The row of a whole file from the row of its first part and the row of the next part.
pub fn merge_traj(old: &TrajRow, d: &TrajRow) -> TrajRow {
    TrajRow {
        glyphs: old.glyphs.clone() + &d.glyphs,
        n_events: old.n_events + d.n_events,
        n_turns: old.n_turns.max(d.n_turns),
        n_tool_calls: old.n_tool_calls + d.n_tool_calls,
        n_tool_errors: old.n_tool_errors + d.n_tool_errors,
        n_model_calls: old.n_model_calls + d.n_model_calls,
        n_interrupts: old.n_interrupts + d.n_interrupts,
        n_compactions: old.n_compactions + d.n_compactions,
        tok_in: old.tok_in + d.tok_in,
        tok_out: old.tok_out + d.tok_out,
        tok_cache_read: old.tok_cache_read + d.tok_cache_read,
        tok_cache_write: old.tok_cache_write + d.tok_cache_write,
        side_tok_in: old.side_tok_in + d.side_tok_in,
        side_tok_out: old.side_tok_out + d.side_tok_out,
        lines: old.lines + d.lines,
        broken: old.broken + d.broken,
        thinking_without_text: old.thinking_without_text + d.thinking_without_text,
        first_prompt: old.first_prompt.clone().or_else(|| d.first_prompt.clone()),
        // Titles, times, model and cost: the next part was read on from the first part's,
        // so its values are the newer.
        ..d.clone()
    }
}
