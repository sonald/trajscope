//! The single-session reader's view model (03 §2–§5, 05 M1-3).
//!
//! Built from a [`Trajectory`] alone; no network, no model. Front ends only draw it.
//! Turn → (rounds →) segments → steps, with the agent's text placed between or inside them.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use tscope_model::{EventKind, Millis, ToolCall, ToolKind, Trajectory, TurnOrigin};

use crate::activity::{Activity, Base, Rules, ShellClass};

/// Turns with more segments than this get a "轮" layer (03 §4).
pub const ROUND_THRESHOLD: usize = 12;

#[derive(Clone, Debug, Default)]
pub struct ReaderOpts {
    /// The selected step: (turn index from 1, step number from 1).
    pub selected: Option<(usize, usize)>,
    /// Turns shown as 乙 (one row per call), toggled with `v`.
    pub flat_turns: HashSet<usize>,
    /// Expand / collapse overrides by block id (`t3.r2`, `t3.s5`).
    pub expand: HashMap<String, bool>,
    /// Offset added to UTC when showing clock times.
    pub tz_offset_min: i32,
    /// A subagent file: only its first prompt starts a turn.
    pub subagent: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReaderModel {
    pub title: String,
    /// Last path component of the working directory.
    pub project: Option<String>,
    pub harness: &'static str,
    pub model: Option<String>,
    pub started: Option<Millis>,
    pub cost_usd: Option<f64>,
    pub n_steps: usize,
    pub turns: Vec<TurnVm>,
    pub highlights: Vec<Highlight>,
    /// A subagent's own run: its first message comes from the main agent.
    pub subagent: bool,
    /// Clock times are shown at UTC plus this many minutes.
    pub tz_offset_min: i32,
}

#[derive(Clone, Debug, Serialize)]
pub struct TurnVm {
    /// From 1. Calls before the first prompt go into turn 0, which is only kept when non-empty.
    pub index: usize,
    pub origin: TurnOrigin,
    /// One line for the outline: the prompt's first line, or for a background task's
    /// notification "后台任务 bg-7 失败：…".
    pub headline: String,
    pub prompt: String,
    pub prompt_seq: Option<u32>,
    pub ts: Option<Millis>,
    pub clock: Option<String>,
    pub duration_ms: Option<i64>,
    /// Tool calls in the turn (the "第 N 步" count).
    pub n_steps: usize,
    pub n_segments: usize,
    /// Rounds by the 03 §5.1 rule, counted for every turn; only shown when `rounds_shown`.
    pub n_rounds: usize,
    pub rounds_shown: bool,
    pub files_edited: usize,
    /// The last test or check in the turn failed.
    pub ends_failed: bool,
    /// Tags under the turn in the outline (03 §2.2): "测试失败 2 次，已修复", "被你中断"…
    pub tags: Vec<String>,
    pub flat: bool,
    pub blocks: Vec<Block>,
    /// Every tool call of the turn, in order, with its round (03 §5.1; bookkeeping goes with
    /// the call before it): what the session strip draws (design/v4).
    #[serde(skip)]
    pub calls: Vec<CallMark>,
    /// Sent again from an earlier point (回头重来): the position of the first turn on the
    /// route that was left, which the card's Enter shows.
    pub rewound_from: Option<usize>,
}

/// A tool call as the session strip sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallMark {
    pub seq: u32,
    pub round: usize,
    /// A test or check that did not pass (red on the strip).
    pub check_failed: bool,
    pub subagent: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "block", rename_all = "snake_case")]
pub enum Block {
    Text {
        seq: u32,
        text: String,
        last: bool,
    },
    Thinking {
        seq: u32,
        chars: usize,
        /// Its first words, for the conversation's 思考 row.
        head: String,
    },
    Note {
        seq: u32,
        kind: NoteKind,
        text: String,
    },
    Step(StepVm),
    /// 乙: consecutive reads merged into one line.
    Reads {
        title: String,
        steps: Vec<StepVm>,
    },
    Segment(SegmentVm),
    Round(RoundVm),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteKind {
    Interrupt,
    Compaction,
    Away,
    /// The route went back to an earlier point; other routes are not shown.
    Branch,
    LocalCommand,
    /// A later prompt inside a subagent run.
    Prompt,
    Unknown,
    Broken,
    Meta,
}

#[derive(Clone, Debug, Serialize)]
pub struct RoundVm {
    pub id: String,
    pub index: usize,
    pub title: String,
    pub failed: bool,
    pub expanded: bool,
    pub n_steps: usize,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SegmentVm {
    pub id: String,
    pub activity: &'static str,
    pub title: String,
    pub summary: String,
    pub failed: bool,
    pub expanded: bool,
    pub n_steps: usize,
    pub items: Vec<Block>,
}

#[derive(Clone, Debug, Serialize)]
pub struct StepVm {
    /// "第 N 步": counts tool calls from 1 within the turn (03 §8).
    pub n: usize,
    pub seq: u32,
    pub tag: &'static str,
    pub title: String,
    /// The command, shown faint after the title.
    pub detail: Option<String>,
    pub status: StepStatus,
    /// Short result: "退出码 1", "✗ 2 项失败".
    pub outcome: Option<String>,
    pub duration_ms: Option<i64>,
    pub subagent: Option<String>,
    pub selected: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Ok,
    Failed,
    /// Failed in a way that does not matter (`rg` with no match): shown, never flagged.
    Minor,
    Interrupted,
    NoResult,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HighlightKind {
    TestFailed,
    Interrupted,
    Corrected,
    BackgroundFailed,
    Compaction,
}

impl HighlightKind {
    pub fn label(self) -> &'static str {
        match self {
            HighlightKind::TestFailed => "测试失败",
            HighlightKind::Interrupted => "你中断",
            HighlightKind::Corrected => "你纠正",
            HighlightKind::BackgroundFailed => "后台任务失败",
            HighlightKind::Compaction => "上下文压缩",
        }
    }
}

/// One "值得看的地方" (03 §5.4), counted per event.
#[derive(Clone, Debug, Serialize)]
pub struct Highlight {
    pub kind: HighlightKind,
    pub turn: usize,
    pub step: Option<usize>,
    pub seq: u32,
    /// The evidence shown when it is opened. Never a confidence number (03 §8 C7).
    pub evidence: String,
}

// ---------------------------------------------------------------------------------------------

/// Per-turn counts used to compare with the Python probe (05 M1-3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnCounts {
    pub calls: usize,
    pub segments: usize,
    pub rounds: usize,
}

static CORRECTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(停|别|不对|不是|撤销|不要|错了|no\b|don'?t\b|revert\b|stop\b|wrong\b|undo\b)").unwrap()
});
static NOTIFY_FAILED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<status>failed</status>").unwrap());
static CARGO_FAILED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"test result: FAILED\. \d+ passed; (\d+) failed").unwrap());
static PYTEST_FAILED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(\d+) failed\b").unwrap());
static COMPILE_ERRORS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"could not compile .* due to (\d+) previous errors?").unwrap());

/// A call inside a turn, with its activity decided.
struct Call<'a> {
    seq: u32,
    n: usize,
    call: &'a ToolCall,
    base: Base,
    activity: Activity,
    ts: Option<Millis>,
}

/// Anything in a turn's body, in order.
enum Item<'a> {
    Call(Call<'a>),
    Other(Block),
}

struct RawTurn<'a> {
    origin: TurnOrigin,
    prompt: String,
    prompt_seq: Option<u32>,
    ts: Option<Millis>,
    last_ts: Option<Millis>,
    items: Vec<Item<'a>>,
    after_interrupt: bool,
}

/// Split a trajectory into turns and decide each call's activity (ccseg3's state machine).
fn split<'a>(t: &'a Trajectory, rules: &Rules, subagent: bool) -> Vec<RawTurn<'a>> {
    let mut turns: Vec<RawTurn<'a>> = vec![RawTurn {
        origin: TurnOrigin::Human,
        prompt: String::new(),
        prompt_seq: None,
        ts: None,
        last_ts: None,
        items: Vec::new(),
        after_interrupt: false,
    }];
    let mut failed = false;
    let mut base_of: HashMap<u32, Base> = HashMap::new();
    let mut n = 0usize;
    let mut last_was_interrupt = false;
    for e in &t.events {
        let n_turns = turns.len();
        let cur = turns.last_mut().unwrap();
        // A turn lasts until the last thing the agent or a tool did (03 §5.5); compaction, away
        // summaries and bookkeeping records written later do not stretch it.
        let works = matches!(
            e.kind,
            EventKind::AgentText { .. }
                | EventKind::Thinking { .. }
                | EventKind::ToolCall(_)
                | EventKind::ToolResult { .. }
                | EventKind::Interrupt
        );
        if let (true, Some(ts)) = (works, e.ts) {
            cur.last_ts = Some(cur.last_ts.map_or(ts, |l| l.max(ts)));
        }
        match &e.kind {
            EventKind::Prompt { origin, text } => {
                let starts = !(subagent && n_turns > 1);
                if starts {
                    turns.push(RawTurn {
                        origin: *origin,
                        prompt: text.clone(),
                        prompt_seq: Some(e.seq),
                        ts: e.ts,
                        last_ts: e.ts,
                        items: Vec::new(),
                        after_interrupt: last_was_interrupt,
                    });
                    failed = false;
                    n = 0;
                } else {
                    cur.items.push(Item::Other(Block::Note { seq: e.seq, kind: NoteKind::Prompt, text: text.clone() }));
                }
                last_was_interrupt = false;
                continue;
            }
            EventKind::ToolCall(call) => {
                let base = rules.base(call);
                base_of.insert(e.seq, base);
                if base == Base::Edit {
                    failed = false;
                }
                let activity = match base {
                    Base::Look | Base::Command => {
                        if failed {
                            Activity::Debug
                        } else {
                            Activity::Look
                        }
                    }
                    Base::Edit => Activity::Edit,
                    Base::Verify(_) => Activity::Verify,
                    Base::Subagent => Activity::Subagent,
                    Base::Bookkeeping => Activity::Bookkeeping,
                };
                n += 1;
                cur.items.push(Item::Call(Call { seq: e.seq, n, call, base, activity, ts: e.ts }));
            }
            EventKind::ToolResult { call_seq } => {
                let errored = t.tool_call(*call_seq).and_then(|c| c.result.as_ref()).is_some_and(|r| r.is_error);
                if errored && !matches!(base_of.get(call_seq), Some(Base::Look) | None) {
                    failed = true;
                }
            }
            EventKind::AgentText { text } => {
                cur.items.push(Item::Other(Block::Text { seq: e.seq, text: text.clone(), last: false }))
            }
            EventKind::Thinking { text, .. } => cur.items.push(Item::Other(Block::Thinking {
                seq: e.seq,
                chars: text.chars().count(),
                head: first_line(text, 48),
            })),
            EventKind::Interrupt => {
                cur.items.push(Item::Other(Block::Note {
                    seq: e.seq,
                    kind: NoteKind::Interrupt,
                    text: if n > 0 { format!("你中断了，模型停在第 {n} 步") } else { "你中断了".into() },
                }));
                last_was_interrupt = true;
                continue;
            }
            EventKind::Compaction { trigger, pre_tokens } => {
                let how = match trigger.as_deref() {
                    Some("auto") => "（自动）",
                    Some("manual") => "（手动）",
                    Some("extension") => "（扩展）",
                    Some(other) => &format!("（{other}）"),
                    None => "",
                };
                let text = match pre_tokens {
                    // "（自动）· …", but "上下文压缩 · …" with nothing in brackets.
                    Some(n) => {
                        let gap = if how.is_empty() { " " } else { "" };
                        format!("上下文压缩{how}{gap}· 压缩前 {} token", group_digits(*n))
                    }
                    None => format!("上下文压缩{how}"),
                };
                cur.items.push(Item::Other(Block::Note { seq: e.seq, kind: NoteKind::Compaction, text }));
            }
            EventKind::Away { text } => {
                cur.items.push(Item::Other(Block::Note { seq: e.seq, kind: NoteKind::Away, text: text.clone() }))
            }
            EventKind::Branch { summary, left } => {
                let mut text = format!("从这里回到了前面重来；另一条路线上的 {left} 条记录没有显示");
                if let Some(s) = summary {
                    text = format!("{text}\n{s}");
                }
                cur.items.push(Item::Other(Block::Note { seq: e.seq, kind: NoteKind::Branch, text }))
            }
            EventKind::LocalCommand { text } => cur.items.push(Item::Other(Block::Note {
                seq: e.seq,
                kind: NoteKind::LocalCommand,
                text: command_text(text),
            })),
            EventKind::Unknown { record_type } => cur.items.push(Item::Other(Block::Note {
                seq: e.seq,
                kind: NoteKind::Unknown,
                text: format!("未识别的记录（{record_type}）"),
            })),
            EventKind::Broken { reason } => cur.items.push(Item::Other(Block::Note {
                seq: e.seq,
                kind: NoteKind::Broken,
                text: match reason {
                    tscope_model::BrokenReason::InvalidJson => {
                        format!("第 {} 行不是有效的 JSON，跳过了", group_digits(e.span.line as u64))
                    }
                    tscope_model::BrokenReason::InvalidUtf8 => {
                        format!("第 {} 行不是有效的 UTF-8，跳过了", group_digits(e.span.line as u64))
                    }
                    tscope_model::BrokenReason::Unfinished => "最后一行还没写完".into(),
                },
            })),
            EventKind::Meta { .. } => {}
        }
        last_was_interrupt = false;
    }
    if turns[0].items.is_empty() {
        turns.remove(0);
    }
    turns
}

/// Where numbering stopped, to go on with the next part of a file (M2-2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Numbering {
    pub turn: u32,
    pub step: u32,
    /// A turn with a prompt has started. In a subagent only the first prompt starts one.
    pub started: bool,
}

/// Turn and step number of every event in `t` (a whole file or the next part of one), as the
/// reader shows them: turns with a prompt count from 1, whatever comes before the first
/// prompt is turn 0; steps count tool calls from 1 in each turn and are 0 for everything else.
/// `tscope check` compares these with the reader's own numbers on every session.
pub fn numbering(t: &Trajectory, subagent: bool, n: &mut Numbering) -> Vec<(u32, u32)> {
    t.events
        .iter()
        .map(|e| match &e.kind {
            EventKind::Prompt { .. } if !(subagent && n.started) => {
                n.turn += 1;
                n.step = 0;
                n.started = true;
                (n.turn, 0)
            }
            EventKind::ToolCall(_) => {
                n.step += 1;
                (n.turn, n.step)
            }
            _ => (n.turn, 0),
        })
        .collect()
}

/// Labels after 03 §5.1: bookkeeping dropped, looks between two edits merged into the edit.
fn labels(calls: &[&Call<'_>]) -> Vec<Activity> {
    let mut lab: Vec<Activity> = calls.iter().map(|c| c.activity).collect();
    let n = lab.len();
    for i in 0..n {
        if matches!(lab[i], Activity::Look | Activity::Debug) && i > 0 && lab[i - 1] == Activity::Edit {
            let mut j = i;
            while j < n && matches!(lab[j], Activity::Look | Activity::Debug) {
                j += 1;
            }
            if j < n && lab[j] == Activity::Edit {
                for l in lab.iter_mut().take(j).skip(i) {
                    *l = Activity::Edit;
                }
            }
        }
    }
    lab
}

/// Segment index for each (non-bookkeeping) call.
fn segment_ids(lab: &[Activity]) -> Vec<usize> {
    let mut out = Vec::with_capacity(lab.len());
    let mut seg = 0usize;
    for (i, a) in lab.iter().enumerate() {
        if i > 0 && (*a != lab[i - 1] || *a == Activity::Subagent) {
            seg += 1;
        }
        out.push(seg);
    }
    out
}

/// Round index for each call: a round closes when a verification run ends or a subagent returns.
fn round_ids(lab: &[Activity]) -> Vec<usize> {
    let mut out = Vec::with_capacity(lab.len());
    let mut round = 0usize;
    let mut size = 0usize;
    let mut prev: Option<Activity> = None;
    for a in lab {
        if prev == Some(Activity::Verify) && *a != Activity::Verify {
            round += 1;
            size = 0;
        }
        out.push(round);
        size += 1;
        if *a == Activity::Subagent {
            round += 1;
            size = 0;
            prev = None;
            continue;
        }
        prev = Some(*a);
    }
    let _ = size;
    out
}

/// Number of rounds as the probe counts them (a trailing empty round is not counted).
fn count_rounds(lab: &[Activity]) -> usize {
    let ids = round_ids(lab);
    let mut distinct = BTreeSet::new();
    for id in ids {
        distinct.insert(id);
    }
    distinct.len()
}

/// Every step in a turn, in order, wherever the fold put it.
pub fn steps_in(turn: &TurnVm) -> Vec<&StepVm> {
    fn walk<'a>(b: &'a Block, out: &mut Vec<&'a StepVm>) {
        match b {
            Block::Step(s) => out.push(s),
            Block::Reads { steps, .. } => out.extend(steps),
            Block::Segment(s) => s.items.iter().for_each(|b| walk(b, out)),
            Block::Round(r) => r.blocks.iter().for_each(|b| walk(b, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    turn.blocks.iter().for_each(|b| walk(b, &mut out));
    out
}

/// A step's tag and title as its row shows them (design/v4): the command itself when there
/// is one ("测试 cargo test -p config"), else the path or pattern after its verb ("读
/// src/config/mod.rs", "新建 src/config/layers.rs").
pub fn step_text(s: &StepVm) -> (String, String, bool) {
    if let Some(cmd) = s.detail.as_deref().and_then(|d| d.lines().map(str::trim).find(|l| !l.is_empty())) {
        return (s.tag.to_string(), cmd.to_string(), true);
    }
    for verb in ["读", "改", "新建", "搜索", "列出"] {
        if let Some(rest) = s.title.strip_prefix(verb).and_then(|r| r.strip_prefix(' '))
            && !rest.is_empty()
        {
            return (verb.to_string(), rest.to_string(), true);
        }
    }
    // A shell step without a description: its title is already the command.
    let shell = matches!(s.tag, "测试" | "检查" | "构建" | "命令");
    (s.tag.to_string(), s.title.clone(), shell)
}

/// Check a built model against the cheap counts: every turn lists its steps exactly once as
/// 1..n, and its segment and round counts equal [`turn_counts`]. Returns the turns that differ.
pub fn verify(t: &Trajectory, rules: &Rules, opts: &ReaderOpts) -> (usize, Vec<usize>) {
    let m = build(t, rules, opts);
    let counts = turn_counts(t, rules, opts.subagent);
    let human: Vec<&TurnVm> = m.turns.iter().filter(|t| t.prompt_seq.is_some()).collect();
    let mut bad = Vec::new();
    if human.len() != counts.len() {
        bad.push(0);
    }
    for turn in &m.turns {
        let ns: Vec<usize> = steps_in(turn).iter().map(|s| s.n).collect();
        if ns != (1..=turn.n_steps).collect::<Vec<_>>() {
            bad.push(turn.index);
        }
    }
    for (vm, c) in human.iter().zip(&counts) {
        if (vm.n_steps, vm.n_segments, vm.n_rounds) != (c.calls, c.segments, c.rounds) && !bad.contains(&vm.index) {
            bad.push(vm.index);
        }
    }
    (m.turns.len(), bad)
}

/// Per-turn call, segment and round counts, without building the view (for seg-compare).
pub fn turn_counts(t: &Trajectory, rules: &Rules, subagent: bool) -> Vec<TurnCounts> {
    split(t, rules, subagent)
        .into_iter()
        .filter(|turn| turn.prompt_seq.is_some())
        .map(|turn| {
            let calls: Vec<&Call<'_>> = turn
                .items
                .iter()
                .filter_map(|i| match i {
                    Item::Call(c) => Some(c),
                    _ => None,
                })
                .collect();
            let visible: Vec<&Call<'_>> =
                calls.iter().copied().filter(|c| c.activity != Activity::Bookkeeping).collect();
            let lab = labels(&visible);
            let segments = segment_ids(&lab).last().map_or(0, |s| s + 1);
            TurnCounts { calls: calls.len(), segments, rounds: count_rounds(&lab) }
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------

pub fn build(t: &Trajectory, rules: &Rules, opts: &ReaderOpts) -> ReaderModel {
    let raw = split(t, rules, opts.subagent);
    let cwd = t.cwd.as_deref();
    let mut turns = Vec::new();
    let mut highlights = Vec::new();
    let mut n_steps = 0;
    let first_index = if raw.first().is_some_and(|r| r.prompt_seq.is_none()) { 0 } else { 1 };
    for (k, turn) in raw.into_iter().enumerate() {
        let index = first_index + k;
        let vm = build_turn(index, turn, t, rules, opts, cwd, &mut highlights);
        n_steps += vm.n_steps;
        turns.push(vm);
    }
    mark_rewinds(t, &mut turns);
    // Mark the last agent text of each turn: it is always shown.
    for turn in &mut turns {
        if let Some(Block::Text { last, .. }) = turn.blocks.iter_mut().rev().find(|b| matches!(b, Block::Text { .. })) {
            *last = true;
        }
    }
    let project = t.cwd.as_deref().and_then(|c| c.trim_end_matches('/').rsplit('/').next()).map(str::to_string);
    let title = t
        .title
        .clone()
        .or_else(|| turns.iter().find(|tv| tv.origin == TurnOrigin::Human).map(|tv| first_line(&tv.prompt, 60)))
        .unwrap_or_else(|| t.id.clone());
    ReaderModel {
        title,
        project,
        harness: t.harness.id(),
        model: t.model.clone(),
        started: t.started,
        cost_usd: t.cost_usd,
        n_steps,
        turns,
        highlights,
        subagent: opts.subagent,
        tz_offset_min: opts.tz_offset_min,
    }
}

/// 01 RDR-5 for Claude Code: a prompt sent again from an earlier point (a rewind, or a
/// message edited and sent again) has the same `parentUuid` as the prompt that was sent from
/// there before. Claude Code writes both routes into the file one after the other, so both are
/// shown, in file order; the later prompt's turn gets a card saying which turns were left,
/// and those turns a tag. Only the prompts' own lines are read; no event is added, so the
/// events' numbers (which labels and answers point at) stay as they are.
fn mark_rewinds(t: &Trajectory, turns: &mut [TurnVm]) {
    if t.harness != tscope_model::Harness::ClaudeCode {
        return;
    }
    let path = std::path::Path::new(&t.path);
    let mut by_parent: HashMap<String, Vec<usize>> = HashMap::new();
    let mut order = Vec::new();
    for (pos, tv) in turns.iter().enumerate() {
        if tv.origin != TurnOrigin::Human {
            continue;
        }
        let Some(ev) = tv.prompt_seq.and_then(|s| s.checked_sub(t.first_seq)).and_then(|i| t.events.get(i as usize))
        else {
            continue;
        };
        let Ok(bytes) = tscope_payload::record::read_at(path, ev.span.offset, ev.span.len) else { return };
        let parent = serde_json::from_slice::<serde_json::Value>(&bytes)
            .ok()
            .and_then(|v| v.get("parentUuid").and_then(|p| p.as_str()).map(str::to_string));
        if let Some(p) = parent {
            if !by_parent.contains_key(&p) {
                order.push(p.clone());
            }
            by_parent.entry(p).or_default().push(pos);
        }
    }
    for p in order {
        let sent = &by_parent[&p];
        for w in sent.windows(2) {
            let (left, again) = (w[0], w[1]);
            let span = |pos: usize| {
                turns[pos]
                    .prompt_seq
                    .and_then(|s| s.checked_sub(t.first_seq))
                    .and_then(|i| t.events.get(i as usize))
                    .map(|e| e.span)
            };
            let (Some(from), Some(to)) = (span(left), span(again)) else { continue };
            // The route left: the records that hang off the first prompt (by parentUuid), read
            // once from the stretch of file between the two prompts. Other records in that
            // stretch (snapshots, commands spliced out of the chain) are not counted.
            let Some(route) = route_lines(path, from, to) else { continue };
            let records = route.len();
            let on_route: Vec<usize> =
                (left..again).filter(|&pos| span(pos).is_some_and(|s| route.contains(&s.line))).collect();
            let steps: usize = on_route.iter().map(|&pos| turns[pos].n_steps).sum();
            let failed: usize =
                on_route.iter().map(|&pos| turns[pos].calls.iter().filter(|c| c.check_failed).count()).sum();
            let failed = if failed > 0 { format!("，没通过 {failed} 次") } else { String::new() };
            let last = *on_route.last().unwrap_or(&left);
            let (a, b) = (turns[left].index, turns[last].index);
            let which = if a == b { format!("第 {a} 回合") } else { format!("第 {a}–{b} 回合") };
            let first = first_line(&turns[left].prompt, 60);
            // Three lines: what happened, the route left, its first words (the card's Enter).
            let text = format!(
                "回头重来：这一句是退回到第 {a} 回合之前重新发的\n{which}那条路线没有接着走（{records} 行记录，{steps} 步{failed}）。会话条上它们是灰色斜纹。\n它的第一句：“{first}”"
            );
            let seq = turns[again].prompt_seq.unwrap_or_default();
            turns[again].blocks.insert(0, Block::Note { seq, kind: NoteKind::Branch, text });
            turns[again].tags.push("回头重来".into());
            turns[again].rewound_from = Some(left);
            for pos in on_route {
                let tv = &mut turns[pos];
                if !tv.tags.iter().any(|x| x == "没接着走") {
                    tv.tags.push("没接着走".into());
                }
            }
        }
    }
}

/// The lines of the records that descend from the prompt at `from` (it included), among the
/// lines from it up to the prompt at `to`. None when the file cannot be read there.
fn route_lines(path: &std::path::Path, from: tscope_model::Span, to: tscope_model::Span) -> Option<HashSet<u32>> {
    let len = u32::try_from(to.offset.checked_sub(from.offset)?).ok()?;
    let bytes = tscope_payload::record::read_at(path, from.offset, len).ok()?;
    let mut ids: HashSet<String> = HashSet::new();
    let mut lines = HashSet::new();
    for (i, line) in bytes.split(|b| *b == b'\n').enumerate() {
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(line) else { continue };
        let (Some(id), parent) = (v.get("uuid").and_then(|u| u.as_str()), v.get("parentUuid").and_then(|p| p.as_str()))
        else {
            continue;
        };
        if i == 0 || parent.is_some_and(|p| ids.contains(p)) {
            ids.insert(id.to_string());
            lines.insert(from.line + i as u32);
        }
    }
    (!lines.is_empty()).then_some(lines)
}

fn build_turn<'a>(
    index: usize,
    turn: RawTurn<'a>,
    t: &'a Trajectory,
    rules: &Rules,
    opts: &ReaderOpts,
    cwd: Option<&str>,
    highlights: &mut Vec<Highlight>,
) -> TurnVm {
    let selected_step = opts.selected.filter(|(ti, _)| *ti == index).map(|(_, s)| s);
    let flat = opts.flat_turns.contains(&index);

    // Highlights that belong to the turn itself.
    if let Some(seq) = turn.prompt_seq {
        if turn.origin == TurnOrigin::Human {
            let by_word = CORRECTION.find(&turn.prompt).map(|m| m.as_str().trim().to_string());
            if turn.after_interrupt || by_word.is_some() {
                let evidence = match (turn.after_interrupt, by_word) {
                    (true, _) => "紧跟在你中断之后的消息".to_string(),
                    (false, Some(w)) => format!("按措辞判断，命中“{w}”，可能不准"),
                    _ => unreachable!(),
                };
                highlights.push(Highlight { kind: HighlightKind::Corrected, turn: index, step: None, seq, evidence });
            }
        } else if NOTIFY_FAILED.is_match(&turn.prompt) {
            highlights.push(Highlight {
                kind: HighlightKind::BackgroundFailed,
                turn: index,
                step: None,
                seq,
                evidence: notification(&turn.prompt)
                    .and_then(|(_, _, summary)| summary.map(|m| first_line(m, 200)))
                    .unwrap_or_else(|| headline(&turn.prompt)),
            });
        }
    }

    let calls: Vec<&Call<'_>> = turn
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Call(c) => Some(c),
            _ => None,
        })
        .collect();
    let n_steps = calls.len();
    let visible: Vec<&Call<'_>> = calls.iter().copied().filter(|c| c.activity != Activity::Bookkeeping).collect();
    let lab = labels(&visible);
    let seg_of_visible = segment_ids(&lab);
    let round_of_visible = round_ids(&lab);
    let n_segments = seg_of_visible.last().map_or(0, |s| s + 1);
    let n_rounds = count_rounds(&lab);
    let rounds_shown = !flat && n_segments > ROUND_THRESHOLD;

    // Per-call placement: (segment, round, label) by seq.
    let mut place: HashMap<u32, (usize, usize, Activity)> = HashMap::new();
    for (i, c) in visible.iter().enumerate() {
        place.insert(c.seq, (seg_of_visible[i], round_of_visible[i], lab[i]));
    }

    // Step view models and the highlights that come from steps.
    let mut steps: HashMap<u32, StepVm> = HashMap::new();
    let mut last_call_title: Option<(usize, String)> = None;
    let mut edited: BTreeSet<String> = BTreeSet::new();
    let mut test_fails = 0usize;
    let mut last_verify_failed: Option<bool> = None;
    let mut interrupted = false;
    for item in &turn.items {
        match item {
            Item::Call(c) => {
                let vm = step_vm(c, t, rules, cwd, selected_step);
                if c.base == Base::Verify(ShellClass::Test) && vm.status == StepStatus::Failed {
                    highlights.push(Highlight {
                        kind: HighlightKind::TestFailed,
                        turn: index,
                        step: Some(c.n),
                        seq: c.seq,
                        evidence: format!(
                            "{} · {}",
                            vm.detail.clone().unwrap_or_else(|| vm.title.clone()),
                            vm.outcome.clone().unwrap_or_else(|| "失败".into())
                        ),
                    });
                }
                if c.base == Base::Verify(ShellClass::Test) && vm.status == StepStatus::Failed {
                    test_fails += 1;
                }
                if matches!(c.base, Base::Verify(_)) {
                    last_verify_failed = Some(vm.status == StepStatus::Failed);
                }
                if c.base == Base::Edit
                    && let Some(p) = &c.call.path
                {
                    edited.insert(p.clone());
                }
                last_call_title = Some((c.n, vm.title.clone()));
                steps.insert(c.seq, vm);
            }
            Item::Other(Block::Note { seq, kind: NoteKind::Interrupt, .. }) => {
                interrupted = true;
                let evidence = match &last_call_title {
                    Some((n, title)) => format!("中断时正在做第 {n} 步：{title}"),
                    None => "中断时还没有开始调用工具".into(),
                };
                highlights.push(Highlight {
                    kind: HighlightKind::Interrupted,
                    turn: index,
                    step: last_call_title.as_ref().map(|(n, _)| *n),
                    seq: *seq,
                    evidence,
                });
            }
            Item::Other(Block::Note { seq, kind: NoteKind::Compaction, text }) => highlights.push(Highlight {
                kind: HighlightKind::Compaction,
                turn: index,
                step: None,
                seq: *seq,
                evidence: text.clone(),
            }),
            _ => {}
        }
    }

    let mut marks: Vec<CallMark> = Vec::with_capacity(calls.len());
    for c in &calls {
        let round = place.get(&c.seq).map(|p| p.1).or_else(|| marks.last().map(|m| m.round)).unwrap_or(0);
        let failed = steps.get(&c.seq).is_some_and(|v| v.status == StepStatus::Failed);
        marks.push(CallMark {
            seq: c.seq,
            round,
            check_failed: matches!(c.base, Base::Verify(_)) && failed,
            subagent: c.activity == Activity::Subagent,
        });
    }

    let blocks = if flat {
        flat_blocks(&turn.items, &mut steps, rules)
    } else {
        fold_blocks(index, &turn.items, &place, &mut steps, rounds_shown, t, rules, opts, cwd)
    };

    let mut tags = Vec::new();
    if turn.prompt_seq.is_some() && turn.origin == TurnOrigin::System {
        tags.push("系统触发".to_string());
    }
    if highlights.iter().any(|h| h.turn == index && h.kind == HighlightKind::Corrected) {
        tags.push("你的纠正".to_string());
    }
    if test_fails > 0 {
        tags.push(match last_verify_failed {
            Some(true) => format!("测试失败 {test_fails} 次，最后一次没过"),
            _ => format!("测试失败 {test_fails} 次，已修复"),
        });
    } else if last_verify_failed == Some(true) {
        tags.push("最后一次检查没过".to_string());
    }
    if interrupted {
        tags.push("被你中断".to_string());
    }

    let duration_ms = match (turn.ts, turn.last_ts) {
        (Some(a), Some(b)) if b >= a => Some(b - a),
        _ => None,
    };
    TurnVm {
        index,
        origin: turn.origin,
        headline: headline(&turn.prompt),
        prompt: turn.prompt,
        prompt_seq: turn.prompt_seq,
        ts: turn.ts,
        clock: turn.ts.map(|ts| clock(ts, opts.tz_offset_min)),
        duration_ms,
        n_steps,
        n_segments,
        n_rounds,
        rounds_shown,
        files_edited: edited.len(),
        ends_failed: last_verify_failed == Some(true),
        tags,
        flat,
        blocks,
        calls: marks,
        rewound_from: None,
    }
}

/// 甲: segments, optionally grouped into rounds; text and notes placed between or inside.
#[allow(clippy::too_many_arguments)]
fn fold_blocks(
    turn: usize,
    items: &[Item<'_>],
    place: &HashMap<u32, (usize, usize, Activity)>,
    steps: &mut HashMap<u32, StepVm>,
    rounds_shown: bool,
    t: &Trajectory,
    rules: &Rules,
    opts: &ReaderOpts,
    cwd: Option<&str>,
) -> Vec<Block> {
    // For every item, the segment (and round) of the visible call before and after it.
    let n = items.len();
    let mut prev: Vec<Option<(usize, usize)>> = vec![None; n];
    let mut next: Vec<Option<(usize, usize)>> = vec![None; n];
    let mut last = None;
    for i in 0..n {
        prev[i] = last;
        if let Item::Call(c) = &items[i]
            && let Some(&(s, r, _)) = place.get(&c.seq)
        {
            last = Some((s, r));
        }
    }
    last = None;
    for i in (0..n).rev() {
        next[i] = last;
        if let Item::Call(c) = &items[i]
            && let Some(&(s, r, _)) = place.get(&c.seq)
        {
            last = Some((s, r));
        }
    }

    // Collect items per segment, and top-level items between segments.
    enum Slot {
        Seg(usize),
        Top(Block),
    }
    let mut seg_items: Vec<Vec<Block>> = Vec::new();
    let mut seg_calls: Vec<Vec<(u32, Activity)>> = Vec::new();
    let mut seg_round: Vec<usize> = Vec::new();
    let mut order: Vec<Slot> = Vec::new();
    let ensure = |seg: usize,
                  round: usize,
                  seg_items: &mut Vec<Vec<Block>>,
                  seg_calls: &mut Vec<Vec<(u32, Activity)>>,
                  seg_round: &mut Vec<usize>,
                  order: &mut Vec<Slot>| {
        while seg_items.len() <= seg {
            seg_items.push(Vec::new());
            seg_calls.push(Vec::new());
            seg_round.push(round);
            order.push(Slot::Seg(seg_items.len() - 1));
        }
    };
    for (i, item) in items.iter().enumerate() {
        match item {
            Item::Call(c) => {
                let step = steps.remove(&c.seq).expect("step built");
                if let Some(&(s, r, a)) = place.get(&c.seq) {
                    ensure(s, r, &mut seg_items, &mut seg_calls, &mut seg_round, &mut order);
                    seg_items[s].push(Block::Step(step));
                    seg_calls[s].push((c.seq, a));
                } else {
                    // Bookkeeping: inside the segment around it, else at top level.
                    match (prev[i], next[i]) {
                        (Some((s, _)), _) if s + 1 == seg_items.len() => seg_items[s].push(Block::Step(step)),
                        (_, Some((s, r))) => {
                            ensure(s, r, &mut seg_items, &mut seg_calls, &mut seg_round, &mut order);
                            seg_items[s].push(Block::Step(step));
                        }
                        _ => order.push(Slot::Top(Block::Step(step))),
                    }
                }
            }
            Item::Other(block) => match (prev[i], next[i]) {
                (Some((a, _)), Some((b, _))) if a == b => seg_items[a].push(block.clone()),
                _ => order.push(Slot::Top(block.clone())),
            },
        }
    }

    // Build segments.
    let mut segments: Vec<Option<SegmentVm>> = Vec::new();
    for (s, items) in seg_items.into_iter().enumerate() {
        let calls: Vec<&ToolCall> = seg_calls[s].iter().filter_map(|(seq, _)| t.tool_call(*seq)).collect();
        let activity = seg_calls[s].first().map(|(_, a)| *a).unwrap_or(Activity::Look);
        let id = format!("t{turn}.s{}", s + 1);
        let failed = items.iter().any(|b| matches!(b, Block::Step(st) if st.status == StepStatus::Failed));
        let has_selected = items.iter().any(|b| matches!(b, Block::Step(st) if st.selected));
        let expanded = opts.expand.get(&id).copied().unwrap_or(failed || has_selected);
        let (activity_name, title, summary) = describe_segment(activity, &calls, &items, t, rules, cwd);
        let n_steps = items.iter().filter(|b| matches!(b, Block::Step(_))).count();
        segments.push(Some(SegmentVm {
            id,
            activity: activity_name,
            title,
            summary,
            failed,
            expanded,
            n_steps,
            items,
        }));
    }
    if !rounds_shown {
        return order
            .into_iter()
            .map(|slot| match slot {
                Slot::Seg(s) => Block::Segment(segments[s].take().unwrap()),
                Slot::Top(b) => b,
            })
            .collect();
    }

    // Rounds: segments of the same round, plus the top-level items between them.
    let n_rounds = seg_round.last().map_or(0, |r| r + 1);
    let mut out = Vec::new();
    let mut round_blocks: Vec<Vec<Block>> = vec![Vec::new(); n_rounds];
    let mut emitted = vec![false; n_rounds];
    let mut current: Option<usize> = None;
    let mut pending_top: Vec<Block> = Vec::new();
    for slot in order {
        match slot {
            Slot::Seg(s) => {
                let r = seg_round[s];
                if current == Some(r) {
                    round_blocks[r].append(&mut pending_top);
                } else {
                    out.append(&mut pending_top);
                    current = Some(r);
                    if !emitted[r] {
                        emitted[r] = true;
                        out.push(Block::Round(RoundVm {
                            id: format!("t{turn}.r{}", r + 1),
                            index: r + 1,
                            title: String::new(),
                            failed: false,
                            expanded: false,
                            n_steps: 0,
                            blocks: Vec::new(),
                        }));
                    }
                }
                round_blocks[r].push(Block::Segment(segments[s].take().unwrap()));
            }
            Slot::Top(b) => pending_top.push(b),
        }
    }
    out.append(&mut pending_top);
    for block in &mut out {
        if let Block::Round(rv) = block {
            let r = rv.index - 1;
            rv.blocks = std::mem::take(&mut round_blocks[r]);
            let segs: Vec<&SegmentVm> = rv
                .blocks
                .iter()
                .filter_map(|b| match b {
                    Block::Segment(s) => Some(s),
                    _ => None,
                })
                .collect();
            rv.n_steps = segs.iter().map(|s| s.n_steps).sum();
            let (title, failed) = describe_round(&segs, t);
            rv.title = title;
            rv.failed = failed;
            let has_selected = segs.iter().any(|s| s.items.iter().any(|b| matches!(b, Block::Step(st) if st.selected)));
            rv.expanded = opts.expand.get(&rv.id).copied().unwrap_or(r + 1 == n_rounds || has_selected);
        }
    }
    out
}

/// 乙: one row per call; consecutive reads merged.
fn flat_blocks(items: &[Item<'_>], steps: &mut HashMap<u32, StepVm>, rules: &Rules) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut reads: Vec<StepVm> = Vec::new();
    let flush = |reads: &mut Vec<StepVm>, out: &mut Vec<Block>| match reads.len() {
        0 => {}
        1 => out.push(Block::Step(reads.pop().unwrap())),
        n => {
            let names: Vec<String> = reads.iter().map(|s| s.title.trim_start_matches("读 ").to_string()).collect();
            out.push(Block::Reads {
                title: format!("读 {n} 个文件：{}", list_names(&names, 3)),
                steps: std::mem::take(reads),
            });
        }
    };
    for item in items {
        match item {
            Item::Call(c) => {
                let step = steps.remove(&c.seq).expect("step built");
                if c.call.kind == ToolKind::Read && !rules.is_shell(c.call) {
                    reads.push(step);
                } else {
                    flush(&mut reads, &mut out);
                    out.push(Block::Step(step));
                }
            }
            Item::Other(b) => {
                flush(&mut reads, &mut out);
                out.push(b.clone());
            }
        }
    }
    flush(&mut reads, &mut out);
    out
}

fn step_vm(c: &Call<'_>, t: &Trajectory, rules: &Rules, cwd: Option<&str>, selected: Option<usize>) -> StepVm {
    let call = c.call;
    let path = call.path.as_deref().map(|p| rel(p, cwd));
    let shell = rules.is_shell(call);
    let (tag, title) = match c.base {
        Base::Verify(ShellClass::Test) => ("测试", shell_title(call)),
        Base::Verify(ShellClass::Lint) => ("检查", shell_title(call)),
        Base::Verify(_) => ("构建", shell_title(call)),
        Base::Subagent => ("子代理", call.description.clone().unwrap_or_else(|| "子代理".into())),
        Base::Bookkeeping => ("记账", call.name.clone()),
        Base::Edit => match call.kind {
            ToolKind::Write => ("改", format!("新建 {}", path.clone().unwrap_or_default())),
            _ => ("改", format!("改 {}", path.clone().unwrap_or_default())),
        },
        Base::Look | Base::Command if shell => ("命令", shell_title(call)),
        // By kind, so other harnesses' tools (pi `read`, `grep`, `ls`) read the same.
        _ => match (call.kind, &call.pattern) {
            (ToolKind::Read, _) => ("读", format!("读 {}", path.clone().unwrap_or_default())),
            (ToolKind::Search, Some(p)) => ("搜索", format!("搜索 {p}")),
            (ToolKind::Search, None) => ("搜索", format!("列出 {}", path.clone().unwrap_or_default())),
            (ToolKind::Web, Some(p)) => ("网页", format!("搜索网页 {p}")),
            (ToolKind::Web, None) => ("网页", format!("打开 {}", call.path.clone().unwrap_or_default())),
            _ => {
                let name = &call.name;
                let arg = call
                    .description
                    .clone()
                    .or_else(|| path.clone())
                    .or_else(|| call.pattern.clone())
                    .or_else(|| call.command.as_deref().map(|c| first_line(c, 80)));
                (
                    "其他",
                    match arg {
                        Some(a) => format!("{name} · {a}"),
                        None => name.to_string(),
                    },
                )
            }
        },
    };
    let detail = if shell {
        call.command.as_deref().map(|c| first_line(c, 160)).filter(|d| Some(d.as_str()) != Some(title.as_str()))
    } else {
        None
    };
    let (status, outcome) = match &call.result {
        None => (StepStatus::NoResult, None),
        Some(r) if r.interrupted => (StepStatus::Interrupted, Some("被中断".to_string())),
        Some(r) if r.is_error => {
            let text = format!("{}\n{}", r.head, r.tail);
            let minor = c.base == Base::Look && r.len < 200;
            let outcome = failure_label(&text, r.exit_code);
            (if minor { StepStatus::Minor } else { StepStatus::Failed }, Some(outcome))
        }
        Some(_) if matches!(c.base, Base::Verify(_)) => (StepStatus::Ok, Some("通过".to_string())),
        Some(_) => (StepStatus::Ok, None),
    };
    let duration_ms = match (c.ts, call.result.as_ref().and_then(|r| r.ts)) {
        (Some(a), Some(b)) if b >= a => Some(b - a),
        _ => None,
    };
    let subagent = call.result.as_ref().and_then(|r| r.agent_id.clone()).filter(|id| t.subagent(id).is_some());
    StepVm {
        n: c.n,
        seq: c.seq,
        tag,
        title,
        detail,
        status,
        outcome,
        duration_ms,
        subagent,
        selected: selected == Some(c.n),
    }
}

fn shell_title(call: &ToolCall) -> String {
    call.description
        .clone()
        .filter(|d| !d.trim().is_empty())
        .unwrap_or_else(|| first_line(call.command.as_deref().unwrap_or(""), 120))
}

pub(crate) fn failure_label(text: &str, exit_code: Option<i32>) -> String {
    if let Some(c) = CARGO_FAILED.captures(text) {
        return format!("✗ {} 项失败", &c[1]);
    }
    if let Some(c) = COMPILE_ERRORS.captures(text) {
        return format!("✗ {} 个编译错误", &c[1]);
    }
    if let Some(c) = PYTEST_FAILED.captures(text) {
        return format!("✗ {} 项失败", &c[1]);
    }
    match exit_code {
        Some(code) => format!("✗ 退出码 {code}"),
        None => "✗ 失败".to_string(),
    }
}

fn describe_segment(
    activity: Activity,
    calls: &[&ToolCall],
    items: &[Block],
    t: &Trajectory,
    rules: &Rules,
    cwd: Option<&str>,
) -> (&'static str, String, String) {
    let shells = calls.iter().filter(|c| rules.is_shell(c)).count();
    let read_paths: BTreeSet<String> = calls
        .iter()
        .filter(|c| c.kind == ToolKind::Read)
        .filter_map(|c| c.path.as_deref().map(|p| rel(p, cwd)))
        .collect();
    let searches = calls.iter().filter(|c| matches!(c.kind, ToolKind::Search | ToolKind::Web)).count();
    let last_step = items.iter().rev().find_map(|b| match b {
        Block::Step(s) => Some(s),
        _ => None,
    });
    match activity {
        Activity::Look | Activity::Debug => {
            let mut parts = Vec::new();
            if !read_paths.is_empty() {
                let names: Vec<String> = read_paths.iter().cloned().collect();
                if shells == 0 && searches == 0 {
                    parts.push(format!("读了 {} 个文件：{}", names.len(), list_names(&names, 3)));
                } else {
                    parts.push(format!("读了 {} 个文件", names.len()));
                }
            }
            if searches > 0 {
                parts.push(format!("搜索 {searches} 次"));
            }
            if shells > 0 {
                parts.push(format!("运行 {shells} 条命令"));
            }
            let (name, title) = if activity == Activity::Debug {
                ("排查", "排查".to_string())
            } else if shells == 0 {
                ("查看", "查看代码".to_string())
            } else {
                ("查看", "查看和运行命令".to_string())
            };
            let summary = parts.join(" · ");
            (name, title, summary)
        }
        Activity::Edit => {
            let edits: Vec<&&ToolCall> = calls.iter().filter(|c| rules.base(c) == Base::Edit).collect();
            let files: BTreeSet<String> = edits.iter().filter_map(|c| c.path.as_deref().map(|p| rel(p, cwd))).collect();
            let added: u32 = edits.iter().filter_map(|c| c.lines_added).sum();
            let removed: u32 = edits.iter().filter_map(|c| c.lines_removed).sum();
            let title = if files.len() == 1 {
                format!("修改 {}", files.iter().next().unwrap())
            } else {
                format!("修改 {} 个文件", files.len())
            };
            ("修改", title, format!("+{added} −{removed} · 编辑 {} 次", edits.len()))
        }
        Activity::Verify => {
            let classes: Vec<ShellClass> =
                calls.iter().map(|c| rules.shell_class(c.command.as_deref().unwrap_or(""))).collect();
            let title = if classes.contains(&ShellClass::Lint) {
                "运行检查"
            } else if classes.contains(&ShellClass::Test) {
                "运行测试"
            } else {
                "构建"
            };
            let result = last_step.and_then(|s| s.outcome.clone()).unwrap_or_else(|| "没有结果".into());
            ("验证", title.to_string(), result)
        }
        Activity::Subagent => {
            let call = calls.first();
            let desc = call.and_then(|c| c.description.clone()).unwrap_or_else(|| "子代理".into());
            let summary = last_step
                .and_then(|s| s.subagent.as_ref())
                .and_then(|id| t.subagent(id))
                .map(|sub| {
                    let calls = sub.events.iter().filter(|e| matches!(e.kind, EventKind::ToolCall(_))).count();
                    let errors = sub
                        .events
                        .iter()
                        .filter(|e| matches!(&e.kind, EventKind::ToolCall(c) if c.result.as_ref().is_some_and(|r| r.is_error)))
                        .count();
                    if errors > 0 { format!("它做了 {calls} 步，报错 {errors} 次") } else { format!("它做了 {calls} 步") }
                })
                .unwrap_or_default();
            ("子代理", format!("子代理 · {desc}"), summary)
        }
        Activity::Bookkeeping => ("记账", "记账".into(), String::new()),
    }
}

/// "查看 16 个文件，改 4 个文件 → 构建 ✗ 3 个编译错误".
fn describe_round(segs: &[&SegmentVm], _t: &Trajectory) -> (String, bool) {
    let mut looked = BTreeSet::new();
    let mut edited = BTreeSet::new();
    for s in segs {
        for b in &s.items {
            if let Block::Step(st) = b {
                match st.tag {
                    "读" => {
                        looked.insert(st.title.clone());
                    }
                    "改" => {
                        edited.insert(st.title.split_once(' ').map_or(st.title.clone(), |(_, p)| p.to_string()));
                    }
                    _ => {}
                }
            }
        }
    }
    let mut left = Vec::new();
    if !looked.is_empty() {
        left.push(format!("查看 {} 个文件", looked.len()));
    }
    if !edited.is_empty() {
        left.push(format!("改 {} 个文件", edited.len()));
    }
    let end = segs.iter().rev().find(|s| s.activity == "验证" || s.activity == "子代理");
    let failed = end.is_some_and(|s| s.failed);
    let right = end.map(|s| if s.activity == "验证" { format!("{} {}", s.title, s.summary) } else { s.title.clone() });
    let left =
        if left.is_empty() { segs.first().map(|s| s.title.clone()).unwrap_or_default() } else { left.join("，") };
    let title = match right {
        Some(r) => format!("{left} → {r}"),
        None => left,
    };
    (title, failed)
}

// ---------------------------------------------------------------------------------------------

pub fn rel(path: &str, cwd: Option<&str>) -> String {
    if let Some(cwd) = cwd {
        let cwd = cwd.trim_end_matches('/');
        if let Some(rest) = path.strip_prefix(cwd).and_then(|r| r.strip_prefix('/')) {
            return rest.to_string();
        }
    }
    path.to_string()
}

fn list_names(names: &[String], max: usize) -> String {
    let shown: Vec<&str> = names.iter().take(max).map(|n| n.rsplit('/').next().unwrap_or(n)).collect();
    if names.len() > max { format!("{} 等", shown.join("、")) } else { shown.join("、") }
}

fn tag<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&format!("</{name}>"))?;
    Some(text[start..start + end].trim())
}

/// A background task's notification: (task id, status, summary).
pub fn notification(prompt: &str) -> Option<(Option<&str>, &str, Option<&str>)> {
    let body = tag(prompt, "task-notification")?;
    Some((tag(body, "task-id"), tag(body, "status")?, tag(body, "summary")))
}

/// One line describing a turn's prompt.
pub fn headline(prompt: &str) -> String {
    if let Some((id, status, summary)) = notification(prompt) {
        let status = match status {
            "completed" => "完成",
            "failed" => "失败",
            "killed" => "被停止",
            other => other,
        };
        let id = id.map_or(String::new(), |i| format!(" {i} "));
        let summary = summary.map_or(String::new(), |m| format!("：{}", first_line(m, 120)));
        return format!("后台任务{id}{status}{summary}");
    }
    first_line(prompt, 200)
}

/// A slash command or a command's output as Claude Code wrapped it, in plain words:
/// `<command-name>/model</command-name>…` is "/model 换了模型（会话中途）", other wrappers lose
/// their tags.
fn command_text(text: &str) -> String {
    let inner = |tag: &str| {
        let open = format!("<{tag}>");
        let a = text.find(&open)? + open.len();
        let b = text[a..].find(&format!("</{tag}>"))? + a;
        Some(text[a..b].trim().to_string())
    };
    if let Some(name) = inner("command-name") {
        let args = inner("command-args").unwrap_or_default();
        let what = match name.as_str() {
            "/model" => " 换了模型（会话中途）",
            "/clear" => " 清空了上下文",
            "/compact" => " 手动压缩上下文",
            _ => "",
        };
        let args = if args.is_empty() { String::new() } else { format!(" {args}") };
        return first_line(&format!("{name}{args}{what}"), 120);
    }
    let mut plain = String::new();
    let mut in_tag = false;
    for ch in text.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                plain.push(' ');
            }
            _ if !in_tag => plain.push(ch),
            _ => {}
        }
    }
    let plain = first_line(&plain, 120);
    if plain.is_empty() { first_line(text, 120) } else { plain }
}

pub fn first_line(s: &str, max_chars: usize) -> String {
    let line = s.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    match line.char_indices().nth(max_chars) {
        Some((i, _)) => format!("{}…", &line[..i]),
        None => line.to_string(),
    }
}

/// "1,240".
pub(crate) fn group_digits(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// "10:14" in the given offset.
pub fn clock(ts: Millis, tz_offset_min: i32) -> String {
    let secs = ts.div_euclid(1000) + tz_offset_min as i64 * 60;
    let day = secs.rem_euclid(86_400);
    format!("{:02}:{:02}", day / 3600, (day % 3600) / 60)
}

pub fn duration_text(ms: i64) -> String {
    let s = ms / 1000;
    if s < 60 {
        format!("{s} 秒")
    } else if s < 3600 {
        format!("{} 分钟", (s + 30) / 60)
    } else {
        format!("{} 小时 {} 分", s / 3600, (s % 3600) / 60)
    }
}

/// Markdown past this size is shown as plain text (01 RDR-8).
pub const MARKDOWN_MAX: usize = 2 * 1024 * 1024;

/// A reply's text made safe to draw as Markdown (01 RDR-3, RDR-8): each image becomes a note
/// with its alt text (nothing is loaded), and HTML is shown as its source (every `<` outside
/// code is written as `&lt;`). Code blocks and code spans are left as they are. None when the
/// text is too big to draw as Markdown.
pub fn markdown_safe(text: &str) -> Option<String> {
    if text.len() > MARKDOWN_MAX {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    // The fence that opened the code block we are in: its character and length.
    let mut fence: Option<(char, usize)> = None;
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        let run = |c: char| t.chars().take_while(|x| *x == c).count();
        let opens = ['`', '~'].into_iter().map(|c| (c, run(c))).find(|(_, n)| *n >= 3);
        match (fence, opens) {
            (Some((c, n)), Some((c2, n2))) if c == c2 && n2 >= n && t[n2..].trim().is_empty() => {
                fence = None;
                out.push_str(line);
            }
            (Some(_), _) => out.push_str(line),
            (None, Some(f)) => {
                fence = Some(f);
                out.push_str(line);
            }
            (None, None) => out.push_str(&outside_code(line)),
        }
    }
    Some(out)
}

/// One line outside code blocks: code spans kept, the rest made safe.
fn outside_code(line: &str) -> String {
    static IMAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"!\[([^\]]*)\](\([^)]*\)|\[[^\]]*\])?").unwrap());
    let safe = |part: &str| {
        let t = IMAGE.replace_all(part, |c: &regex::Captures| {
            let alt = c[1].trim();
            if alt.is_empty() { "〔图片〕".to_string() } else { format!("〔图片：{alt}〕") }
        });
        t.replace('<', "&lt;")
    };
    let mut out = String::new();
    let mut rest = line;
    while let Some(i) = rest.find('`') {
        let ticks = rest[i..].chars().take_while(|c| *c == '`').count();
        let after = &rest[i + ticks..];
        let close = "`".repeat(ticks);
        // A span closes on a run of exactly as many backticks.
        let end = after
            .match_indices(&close)
            .find(|(j, _)| !after[j + ticks..].starts_with('`') && (*j == 0 || !after[..*j].ends_with('`')));
        match end {
            Some((j, _)) => {
                out.push_str(&safe(&rest[..i]));
                out.push_str(&rest[i..i + ticks + j + ticks]);
                rest = &after[j + ticks..];
            }
            None => {
                out.push_str(&safe(&rest[..i + ticks]));
                rest = after;
            }
        }
    }
    out.push_str(&safe(rest));
    out
}
