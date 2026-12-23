//! File changes in a session (03 §3.1 改了哪些文件, §3.3 改动): every call that edited or
//! wrote a file, where it is in the reader, and the lines it added and removed as the record
//! says. 05 M2-8 uses the per-file sums; M2-9 reads each change's hunks back from the file.
//!
//! The sums are of what each call changed, not the final diff: a line changed twice counts
//! twice, and a change undone later still counts. Only edit and write calls are seen: a file a
//! shell command wrote is not here.
//!
//! Where the hunks come from (read on demand, never stored):
//! - Claude Code: the result's `toolUseResult.structuredPatch` (line numbers as of that edit);
//!   a new file's `content`; without either, the call's `old_string` / `new_string`.
//! - Codex: the `unified_diff` of each path in the `FileChange` items between the call and its
//!   output.
//! - pi: the call's `oldText` / `newText` (or `edits`) and `content`; no line numbers.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::Path;

use serde::Serialize;
use serde_json::Value;
use tscope_model::{EventKind, Harness, Millis, ToolCall, ToolKind, Trajectory};
use tscope_payload::record::read_at;

use crate::reader::{ReaderModel, StepStatus, StepVm, rel, step_text, steps_in};

/// A change a subagent made: shown at the step that started it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct By {
    /// The subagent whose file holds the call (for a nested one, the inner subagent).
    pub agent_id: String,
    /// The subagent's task (the call's description).
    pub task: String,
    /// The call in the subagent's file.
    pub seq: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    /// Relative to the session's working folder when inside it.
    pub path: String,
    pub turn: usize,
    pub step: usize,
    /// The step in the reader (for a subagent's change, the call that started the subagent).
    pub seq: u32,
    pub added: u32,
    pub removed: u32,
    /// The call made the file (Claude Code says so in Write's result).
    pub created: bool,
    /// Which of the call's files: 0 is its `path`, then its `more_files`.
    pub nth: usize,
    pub by: Option<By>,
}

impl FileChange {
    /// "第 2 回合 · 第 3 步", and the subagent when one made it.
    pub fn place(&self) -> String {
        let at = if self.turn == 0 {
            format!("开始之前 · 第 {} 步", self.step)
        } else {
            format!("第 {} 回合 · 第 {} 步", self.turn, self.step)
        };
        match &self.by {
            Some(b) if !b.task.is_empty() => format!("{at} · 子代理 {}", b.task),
            Some(_) => format!("{at} · 子代理"),
            None => at,
        }
    }
}

fn ok(c: &ToolCall) -> bool {
    matches!(c.kind, ToolKind::Edit | ToolKind::Write)
        && c.path.is_some()
        && !c.result.as_ref().is_some_and(|r| r.is_error || r.interrupted)
}

fn created(c: &ToolCall) -> bool {
    c.kind == ToolKind::Write && c.result.as_ref().is_some_and(|r| r.head.starts_with("File created successfully"))
}

/// The files one call changed: (nth, path, added, removed).
fn files_of(c: &ToolCall) -> Vec<(usize, &str, u32, u32)> {
    let mut v = Vec::new();
    if let Some(p) = &c.path {
        v.push((0, p.as_str(), c.lines_added.unwrap_or(0), c.lines_removed.unwrap_or(0)));
    }
    for (i, f) in c.more_files.iter().enumerate() {
        v.push((i + 1, f.path.as_str(), f.added, f.removed));
    }
    v
}

/// Every edit and write that did not fail, in order; a subagent's at the step that started it.
pub fn file_changes(m: &ReaderModel, t: &Trajectory) -> Vec<FileChange> {
    let cwd = t.cwd.as_deref();
    let mut out = Vec::new();
    for turn in &m.turns {
        for s in steps_in(turn) {
            let Some(EventKind::ToolCall(c)) = t.event(s.seq).map(|e| &e.kind) else { continue };
            let at = |path: &str, nth, added, removed, created, by| FileChange {
                path: rel(path, cwd),
                turn: turn.index,
                step: s.n,
                seq: s.seq,
                added,
                removed,
                created,
                nth,
                by,
            };
            if ok(c) {
                for (nth, path, added, removed) in files_of(c) {
                    out.push(at(path, nth, added, removed, nth == 0 && created(c), None));
                }
            }
            if let Some(agent_id) = c.result.as_ref().and_then(|r| r.agent_id.as_deref())
                && c.kind == ToolKind::Subagent
            {
                let mut seen = Vec::new();
                for (holder, sub_seq, sc) in subagent_calls(t, agent_id, &mut seen) {
                    for (nth, path, added, removed) in files_of(sc) {
                        let by = By {
                            agent_id: holder.clone(),
                            task: c.description.clone().unwrap_or_default(),
                            seq: sub_seq,
                        };
                        out.push(at(path, nth, added, removed, nth == 0 && created(sc), Some(by)));
                    }
                }
            }
        }
    }
    out
}

/// A subagent's edit calls, including those of subagents it started: (the subagent whose file
/// holds the call, its seq there, the call).
fn subagent_calls<'a>(t: &'a Trajectory, agent_id: &str, seen: &mut Vec<String>) -> Vec<(String, u32, &'a ToolCall)> {
    if seen.iter().any(|s| s == agent_id) {
        return Vec::new();
    }
    seen.push(agent_id.to_string());
    let Some(sub) = t.subagents.iter().find(|s| s.agent_id == agent_id) else { return Vec::new() };
    let mut out = Vec::new();
    for e in &sub.trajectory.events {
        let EventKind::ToolCall(c) = &e.kind else { continue };
        if ok(c) {
            out.push((agent_id.to_string(), e.seq, c));
        }
        if c.kind == ToolKind::Subagent
            && let Some(id) = c.result.as_ref().and_then(|r| r.agent_id.as_deref())
        {
            out.extend(subagent_calls(t, id, seen));
        }
    }
    out
}

/// One file's changes summed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileSum {
    pub path: String,
    pub added: u32,
    pub removed: u32,
    pub created: bool,
    /// Turns it was changed in, in order.
    pub turns: Vec<usize>,
    /// The first change.
    pub seq: u32,
    pub calls: usize,
}

/// Per file, the most changed lines first.
pub fn by_file(changes: &[FileChange]) -> Vec<FileSum> {
    let mut m: BTreeMap<&str, FileSum> = BTreeMap::new();
    for c in changes {
        let f = m.entry(&c.path).or_insert_with(|| FileSum {
            path: c.path.clone(),
            added: 0,
            removed: 0,
            created: c.created,
            turns: Vec::new(),
            seq: c.seq,
            calls: 0,
        });
        f.added += c.added;
        f.removed += c.removed;
        f.calls += 1;
        if f.turns.last() != Some(&c.turn) {
            f.turns.push(c.turn);
        }
    }
    let mut v: Vec<FileSum> = m.into_values().collect();
    v.sort_by_key(|f| (std::cmp::Reverse(f.added + f.removed), f.seq));
    v
}

/// A hunk's line: kept, added or removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Same,
    Added,
    Removed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    /// Line numbers of the hunk's first line as of that change (before and after it); none
    /// when the record does not say (pi, or an edit without its patch).
    pub old_start: Option<u32>,
    pub new_start: Option<u32>,
    pub lines: Vec<(Mark, String)>,
    /// Lines left out at the end (a long new file shows its head).
    pub hidden: usize,
}

/// Lines shown per change; a new file of thousands of lines shows its head.
pub const MAX_HUNK_LINES: usize = 400;

/// One change with its hunks.
#[derive(Clone, Debug)]
pub struct ChangeView {
    pub change: FileChange,
    pub hunks: Vec<Hunk>,
    /// When the call was made.
    pub ts: Option<Millis>,
    /// What came right after it (design/v4 B1 "之后"); None: not checked right away.
    pub after: Option<After>,
    /// Where in the file it changed lines: fractions of the file's length after it, one per
    /// hunk; empty when the record has no line numbers.
    pub places: Vec<(f32, f32)>,
}

/// The first check after a change: the next test, or a build or check that failed, before the
/// same file is changed again in that turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct After {
    pub seq: u32,
    /// The command ("cargo test -p config").
    pub what: String,
    /// "通过", "1 项失败", "编译不过".
    pub result: String,
    pub failed: bool,
}

/// A diff drawn side by side or one above the other: the same blocks either way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DiffBlock {
    /// Lines on both sides, from these line numbers (None: the record has none).
    Same { old: Option<u32>, new: Option<u32>, lines: Vec<String> },
    /// Lines removed, and lines added in their place.
    Change { old: Option<u32>, new: Option<u32>, removed: Vec<String>, added: Vec<String> },
    /// Unchanged lines left out ("没变的 34 行"); 0: not known how many.
    Fold { n: u32 },
    /// Lines the record has that are not shown (a long new file's tail).
    Cut { n: u32 },
}

/// The file as the session left it against the file before its first change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Net {
    pub added: u32,
    pub removed: u32,
    pub blocks: Vec<DiffBlock>,
}

/// One file on the 改动 page.
#[derive(Clone, Debug)]
pub struct FileView {
    pub sum: FileSum,
    /// "src/config/" and "mod.rs"; a file in the working folder itself is in "./".
    pub dir: String,
    pub name: String,
    pub changes: Vec<ChangeView>,
    /// The file is back as it was before the first change, provably: the records hold the
    /// file before the first change and after the last (Claude Code only).
    pub undone: bool,
    /// The changes taken together (合起来看): only when every change's "before" is the one
    /// before's "after" in the record, so nothing else wrote the file between them (Claude
    /// Code; Codex and pi record each change's diff only).
    pub net: Option<Net>,
}

impl FileView {
    /// +/− as the page shows them: taken together when known, else summed over the changes.
    pub fn counts(&self) -> (u32, u32) {
        match &self.net {
            Some(n) => (n.added, n.removed),
            None => (self.sum.added, self.sum.removed),
        }
    }
}

/// "src/config/" and "mod.rs" of "src/config/mod.rs"; "./" for a file without a folder.
pub fn split_path(path: &str) -> (String, String) {
    match path.rsplit_once('/') {
        Some((d, n)) => (format!("{d}/"), n.to_string()),
        None => ("./".to_string(), path.to_string()),
    }
}

/// The 改动 page's order: folders in the order their most changed file comes, and in each
/// folder the most changed first.
pub fn page_order(sums: Vec<FileSum>) -> Vec<FileSum> {
    let mut dirs: Vec<String> = Vec::new();
    for f in &sums {
        let d = split_path(&f.path).0;
        if !dirs.contains(&d) {
            dirs.push(d);
        }
    }
    dirs.iter().flat_map(|d| sums.iter().filter(|f| split_path(&f.path).0 == *d).cloned()).collect::<Vec<_>>()
}

/// The 改动 page (03 §3.3): files most changed first, each with its changes in order.
#[derive(Clone, Debug)]
pub struct Changes {
    pub files: Vec<FileView>,
    pub added: u32,
    pub removed: u32,
    /// Changes whose hunks could not be read back (the file changed since, or the record has
    /// none).
    pub unread: usize,
    /// Patches applied to the file before them as the record holds it (Claude Code's
    /// `originalFile`), and those whose kept or removed lines did not match it.
    pub patches_applied: usize,
    pub patches_not_matching: usize,
}

/// What the record says about one change, beyond its hunks.
struct ReadBack {
    hunks: Vec<Hunk>,
    /// The file before the change and after it, when the record has them.
    before: Option<String>,
    after: Option<String>,
    /// Whether the patch applied to `before` (None: nothing to apply it to).
    applied: Option<bool>,
}

/// Read every change's hunks back from the files.
pub fn changes(m: &ReaderModel, t: &Trajectory) -> Changes {
    let all = file_changes(m, t);
    let sums = page_order(by_file(&all));
    let steps: HashMap<usize, Vec<&StepVm>> = m.turns.iter().map(|turn| (turn.index, steps_in(turn))).collect();
    let mut unread = 0;
    let (mut patches_applied, mut patches_not_matching) = (0, 0);
    let mut files = Vec::new();
    for sum in sums {
        let mut views = Vec::new();
        let mut first_before: Option<Option<String>> = None;
        let mut last_after: Option<String> = None;
        let mut chained = true;
        let mut lengths = Vec::new();
        let mine: Vec<&FileChange> = all.iter().filter(|c| c.path == sum.path).collect();
        let seqs: HashSet<u32> = mine.iter().map(|c| c.seq).collect();
        for (i, c) in mine.iter().enumerate() {
            let rb = read_back(t, c).unwrap_or_else(|_| ReadBack {
                hunks: Vec::new(),
                before: None,
                after: None,
                applied: None,
            });
            if rb.hunks.is_empty() && c.added + c.removed > 0 {
                unread += 1;
            }
            match rb.applied {
                Some(true) => patches_applied += 1,
                Some(false) => patches_not_matching += 1,
                None => {}
            }
            let before = if c.created && i == 0 { Some(String::new()) } else { rb.before.clone() };
            if i == 0 {
                first_before = Some(before);
            } else if !matches!((&last_after, &before), (Some(a), Some(b)) if a.lines().eq(b.lines())) {
                chained = false;
            }
            lengths.push(rb.after.as_ref().map(|a| a.lines().count()));
            last_after = rb.after;
            let after = steps.get(&c.turn).and_then(|s| after_change(s, c.seq, &seqs));
            let ts = t.event(c.seq).and_then(|e| e.ts);
            views.push(ChangeView { change: (*c).clone(), hunks: rb.hunks, ts, after, places: Vec::new() });
        }
        // Where each change is in the file: against its length after the change when the
        // record has the file, else against the furthest line any change reached.
        let furthest = views.iter().flat_map(|v| spots(&v.hunks)).map(|(_, b)| b).max().unwrap_or(0) as usize;
        for (v, len) in views.iter_mut().zip(lengths) {
            let len = len.unwrap_or(furthest).max(1) as f32;
            v.places = spots(&v.hunks)
                .into_iter()
                .map(|(a, b)| (((a - 1) as f32 / len).clamp(0., 1.), (b as f32 / len).clamp(0., 1.)))
                .collect();
        }
        let undone = views.len() > 1
            && matches!((&first_before, &last_after), (Some(Some(a)), Some(b)) if a.lines().eq(b.lines()));
        let net = match (chained, first_before, &last_after) {
            (true, Some(Some(b)), Some(a)) => Some(net(&b, a)),
            _ => None,
        };
        let (dir, name) = split_path(&sum.path);
        files.push(FileView { sum, dir, name, changes: views, undone, net });
    }
    let added = files.iter().map(|f| f.sum.added).sum();
    let removed = files.iter().map(|f| f.sum.removed).sum();
    Changes { files, added, removed, unread, patches_applied, patches_not_matching }
}

/// The first check after the change at `seq` in its turn's steps: the next test, or a build
/// or check that failed; None when the file is changed again first, or nothing checks it.
fn after_change(steps: &[&StepVm], seq: u32, same_file: &HashSet<u32>) -> Option<After> {
    let i = steps.iter().position(|s| s.seq == seq)?;
    for s in &steps[i + 1..] {
        if same_file.contains(&s.seq) {
            return None;
        }
        if !matches!(s.tag, "测试" | "构建" | "检查") {
            continue;
        }
        let failed = s.status == StepStatus::Failed;
        if s.tag != "测试" && !failed {
            continue;
        }
        let result = match (&s.status, s.outcome.as_deref()) {
            (StepStatus::Ok | StepStatus::Minor, _) => "通过".to_string(),
            (_, Some(o)) if o.contains("编译错误") => "编译不过".to_string(),
            (_, Some(o)) => o.trim_start_matches('✗').trim().to_string(),
            (_, None) => "没有结果".to_string(),
        };
        return Some(After { seq: s.seq, what: step_text(s).1, result, failed });
    }
    None
}

/// The changed lines of each hunk with line numbers, as (first, last) in the file after it.
fn spots(hunks: &[Hunk]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for h in hunks {
        let Some(mut n) = h.new_start else { continue };
        let mut span: Option<(u32, u32)> = None;
        for (mark, _) in &h.lines {
            match mark {
                Mark::Same => n += 1,
                Mark::Added => {
                    span = Some(span.map_or((n, n), |(a, _)| (a, n)));
                    n += 1;
                }
                Mark::Removed => span = Some(span.map_or((n.max(1), n.max(1)), |(a, _)| (a, n.max(1)))),
            }
        }
        out.extend(span);
    }
    out
}

/// Context kept around each change when the unchanged lines are folded.
const CONTEXT: usize = 3;
/// Lines drawn of a net diff; a huge new file shows its head.
const MAX_NET_LINES: usize = 3000;

/// The whole file before against after: changes with three lines around them, the rest folded.
pub fn net(before: &str, after: &str) -> Net {
    use ::similar::{DiffTag, TextDiff};
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = after.lines().collect();
    let diff = TextDiff::from_slices(&old, &new);
    let (mut added, mut removed) = (0u32, 0u32);
    let mut blocks: Vec<DiffBlock> = Vec::new();
    let mut shown = 0usize;
    let mut at = 0usize;
    let groups = diff.grouped_ops(CONTEXT);
    let own = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    for g in &groups {
        let Some(first) = g.first() else { continue };
        if first.old_range().start > at {
            blocks.push(DiffBlock::Fold { n: (first.old_range().start - at) as u32 });
        }
        for op in g {
            let (o, n) = (op.old_range(), op.new_range());
            at = o.end;
            if op.tag() != DiffTag::Equal {
                added += n.len() as u32;
                removed += o.len() as u32;
            }
            if shown >= MAX_NET_LINES {
                continue;
            }
            shown += o.len().max(n.len());
            let (on, nn) = (Some(o.start as u32 + 1), Some(n.start as u32 + 1));
            match op.tag() {
                DiffTag::Equal => blocks.push(DiffBlock::Same { old: on, new: nn, lines: own(&old[o]) }),
                _ => match blocks.last_mut() {
                    // A delete then an insert at the same place is one change.
                    Some(DiffBlock::Change { removed: r, added: a, .. })
                        if r.len() + a.len() > 0 && op.tag() == DiffTag::Insert && a.is_empty() =>
                    {
                        a.extend(own(&new[n]));
                    }
                    _ => {
                        blocks.push(DiffBlock::Change { old: on, new: nn, removed: own(&old[o]), added: own(&new[n]) })
                    }
                },
            }
        }
    }
    if !groups.is_empty() && at < old.len() {
        blocks.push(DiffBlock::Fold { n: (old.len() - at) as u32 });
    }
    if shown >= MAX_NET_LINES {
        blocks.push(DiffBlock::Cut {
            n: (old.len().max(new.len()) - MAX_NET_LINES.min(old.len().max(new.len()))) as u32,
        });
    }
    Net { added, removed, blocks }
}

/// One change's hunks as diff blocks: unchanged runs, changes, and folds between hunks.
pub fn hunk_blocks(hunks: &[Hunk]) -> Vec<DiffBlock> {
    let mut out = Vec::new();
    let mut prev_end: Option<u32> = None;
    for (i, h) in hunks.iter().enumerate() {
        if i > 0 {
            let n = match (prev_end, h.old_start) {
                (Some(e), Some(s)) if s > e => s - e,
                _ => 0,
            };
            out.push(DiffBlock::Fold { n });
        }
        let (mut o, mut n) = (h.old_start.filter(|&x| x > 0), h.new_start);
        let mut j = 0;
        while j < h.lines.len() {
            let (so, sn) = (o, n);
            if h.lines[j].0 == Mark::Same {
                let mut v = Vec::new();
                while j < h.lines.len() && h.lines[j].0 == Mark::Same {
                    v.push(h.lines[j].1.clone());
                    j += 1;
                }
                let k = v.len() as u32;
                (o, n) = (o.map(|x| x + k), n.map(|x| x + k));
                out.push(DiffBlock::Same { old: so, new: sn, lines: v });
            } else {
                let (mut rm, mut ad) = (Vec::new(), Vec::new());
                while j < h.lines.len() && h.lines[j].0 != Mark::Same {
                    match h.lines[j].0 {
                        Mark::Removed => rm.push(h.lines[j].1.clone()),
                        _ => ad.push(h.lines[j].1.clone()),
                    }
                    j += 1;
                }
                (o, n) = (o.map(|x| x + rm.len() as u32), n.map(|x| x + ad.len() as u32));
                out.push(DiffBlock::Change { old: so, new: sn, removed: rm, added: ad });
            }
        }
        prev_end = o;
        if h.hidden > 0 {
            out.push(DiffBlock::Cut { n: h.hidden as u32 });
        }
    }
    out
}

/// A diff as unified text (what `c` copies on the 改动 page).
pub fn unified_text(path: &str, blocks: &[DiffBlock]) -> String {
    let mut s = format!("--- a/{path}\n+++ b/{path}\n");
    for b in blocks {
        match b {
            DiffBlock::Same { lines, .. } => lines.iter().for_each(|l| s.push_str(&format!(" {l}\n"))),
            DiffBlock::Change { removed, added, .. } => {
                removed.iter().for_each(|l| s.push_str(&format!("-{l}\n")));
                added.iter().for_each(|l| s.push_str(&format!("+{l}\n")));
            }
            DiffBlock::Fold { n } if *n > 0 => s.push_str(&format!("@@ 没变的 {n} 行 @@\n")),
            DiffBlock::Fold { .. } => s.push_str("@@ … @@\n"),
            DiffBlock::Cut { n } => s.push_str(&format!("@@ 还有 {n} 行没显示 @@\n")),
        }
    }
    s
}

/// The trajectory and the call a change was made by (the subagent's own for its changes).
fn source<'a>(t: &'a Trajectory, c: &FileChange) -> Option<(&'a Trajectory, u32)> {
    match &c.by {
        None => Some((t, c.seq)),
        Some(b) => t.subagents.iter().find(|s| s.agent_id == b.agent_id).map(|s| (&s.trajectory, b.seq)),
    }
}

fn read_back(t: &Trajectory, c: &FileChange) -> io::Result<ReadBack> {
    let (src, seq) = source(t, c).ok_or_else(|| io::Error::other("no subagent"))?;
    let ev = src.event(seq).ok_or_else(|| io::Error::other("no event"))?;
    let EventKind::ToolCall(call) = &ev.kind else { return Err(io::Error::other("not a call")) };
    let path = Path::new(&src.path);
    match src.harness {
        Harness::Codex => {
            let r = call.result.as_ref().ok_or_else(|| io::Error::other("no output"))?;
            let (from, to) = if r.span.offset > ev.span.offset {
                (ev.span.offset, r.span.offset)
            } else {
                (ev.span.offset, ev.span.offset + ev.span.len as u64)
            };
            let bytes = read_at(path, from, (to - from) as u32)?;
            let diff = codex_diff(&bytes, &call.id, &c.path, src.cwd.as_deref());
            Ok(ReadBack { hunks: cap(unified(&diff.unwrap_or_default())), before: None, after: None, applied: None })
        }
        // A dataset's call is a record of its own: OpenHands' editor (`file_text`, `old_str` /
        // `new_str`), or Claude Code style `old_string` / `new_string`, or `content`.
        Harness::Dataset => {
            let rec: Value = serde_json::from_slice(&read_at(path, ev.span.offset, ev.span.len)?)?;
            let input = rec.get("input").cloned().unwrap_or(Value::Null);
            let s = |k: &str| input.get(k).and_then(Value::as_str);
            let hunks = match (s("command"), s("file_text"), s("old_str"), s("new_str")) {
                (Some("create"), Some(text), _, _) => vec![whole(text)],
                (_, _, Some(o), Some(n)) => vec![replaced(o, n)],
                (Some("insert"), _, None, Some(n)) => vec![replaced("", n)],
                _ => from_args(&input, "old_string", "new_string", "edits"),
            };
            Ok(ReadBack { hunks: cap(hunks), before: None, after: None, applied: None })
        }
        Harness::Pi => {
            let rec: Value = serde_json::from_slice(&read_at(path, ev.span.offset, ev.span.len)?)?;
            let args = rec
                .pointer("/message/content")
                .and_then(Value::as_array)
                .and_then(|a| a.iter().find(|b| b.get("id").and_then(Value::as_str) == Some(&call.id)))
                .and_then(|b| b.get("arguments"))
                .cloned()
                .unwrap_or(Value::Null);
            Ok(ReadBack {
                hunks: cap(from_args(&args, "oldText", "newText", "edits")),
                before: None,
                after: None,
                applied: None,
            })
        }
        _ => {
            let input = claude_input(path, ev.span, &call.id)?;
            let result = match &call.result {
                Some(r) => serde_json::from_slice::<Value>(&read_at(path, r.span.offset, r.span.len)?)?,
                None => Value::Null,
            };
            let tr = result.get("toolUseResult").filter(|v| v.is_object());
            let s = |k: &str| tr.and_then(|v| v.get(k)).and_then(Value::as_str);
            let before = s("originalFile").map(str::to_string);
            let patch = tr.and_then(|v| v.get("structuredPatch")).and_then(Value::as_array);
            let mut hunks: Vec<Hunk> = patch.map(|p| p.iter().filter_map(structured).collect()).unwrap_or_default();
            let content = s("content").or_else(|| input.get("content").and_then(Value::as_str));
            if hunks.is_empty() {
                hunks = match (call.kind, content) {
                    (ToolKind::Write, Some(text)) => vec![whole(text)],
                    _ => from_args(&input, "old_string", "new_string", "edits"),
                };
            }
            let patched = before.as_deref().zip(patch.filter(|p| !p.is_empty())).map(|(b, p)| apply(b, p));
            let applied = patched.as_ref().map(Option::is_some);
            let after = match (call.kind, content) {
                (ToolKind::Write, Some(text)) => Some(text.to_string()),
                _ => patched.flatten(),
            };
            Ok(ReadBack { hunks: cap(hunks), before, after, applied })
        }
    }
}

/// A Claude Code call's `input`, found by its id in the assistant record.
fn claude_input(path: &Path, span: tscope_model::Span, id: &str) -> io::Result<Value> {
    let rec: Value = serde_json::from_slice(&read_at(path, span.offset, span.len)?)?;
    Ok(rec
        .pointer("/message/content")
        .and_then(Value::as_array)
        .and_then(|a| a.iter().find(|b| b.get("id").and_then(Value::as_str) == Some(id)))
        .and_then(|b| b.get("input"))
        .cloned()
        .unwrap_or(Value::Null))
}

/// One hunk of Claude Code's `structuredPatch`.
fn structured(h: &Value) -> Option<Hunk> {
    let n = |k: &str| h.get(k).and_then(Value::as_u64).map(|v| v as u32);
    let lines = h.get("lines")?.as_array()?.iter().filter_map(Value::as_str).filter_map(diff_line).collect();
    Some(Hunk { old_start: n("oldStart"), new_start: n("newStart"), lines, hidden: 0 })
}

fn diff_line(l: &str) -> Option<(Mark, String)> {
    let mut cs = l.chars();
    match cs.next() {
        Some('+') => Some((Mark::Added, cs.as_str().to_string())),
        Some('-') => Some((Mark::Removed, cs.as_str().to_string())),
        Some(' ') => Some((Mark::Same, cs.as_str().to_string())),
        Some('\\') => None, // "\ No newline at end of file"
        None => Some((Mark::Same, String::new())),
        Some(_) => Some((Mark::Same, l.to_string())),
    }
}

/// A unified diff's hunks; text before the first `@@` (or a diff without any) is one hunk
/// without line numbers.
pub fn unified(diff: &str) -> Vec<Hunk> {
    let mut out: Vec<Hunk> = Vec::new();
    for l in diff.lines() {
        if l.starts_with("---") || l.starts_with("+++") {
            continue;
        }
        if let Some(rest) = l.strip_prefix("@@") {
            let num = |sign: char| {
                rest.split_whitespace()
                    .find_map(|w| w.strip_prefix(sign))
                    .and_then(|w| w.split(',').next())
                    .and_then(|n| n.parse().ok())
            };
            out.push(Hunk { old_start: num('-'), new_start: num('+'), lines: Vec::new(), hidden: 0 });
            continue;
        }
        if l.is_empty() {
            continue;
        }
        if out.is_empty() {
            out.push(Hunk { old_start: None, new_start: None, lines: Vec::new(), hidden: 0 });
        }
        if let Some(line) = diff_line(l) {
            out.last_mut().expect("pushed above").lines.push(line);
        }
    }
    out.retain(|h| !h.lines.is_empty());
    out
}

/// The `unified_diff` for `path` in the FileChange items that belong to call `id`, among the
/// records in `bytes` (from the call to its output; items go to the last call still open, as
/// the adapter counts them).
fn codex_diff(bytes: &[u8], id: &str, path: &str, cwd: Option<&str>) -> Option<String> {
    let mut open: Vec<String> = Vec::new();
    let mut out: Option<String> = None;
    for line in bytes.split(|b| *b == b'\n') {
        let Ok(r) = serde_json::from_slice::<Value>(line) else { continue };
        let p = r.get("payload").unwrap_or(&Value::Null);
        let call_id = p.get("call_id").and_then(Value::as_str);
        match p.get("type").and_then(Value::as_str) {
            Some("custom_tool_call" | "function_call") => open.extend(call_id.map(str::to_string)),
            Some("custom_tool_call_output" | "function_call_output") => open.retain(|c| Some(c.as_str()) != call_id),
            Some("item_completed") => {
                let item = p.get("item").unwrap_or(&Value::Null);
                if item.get("type").and_then(Value::as_str) != Some("FileChange") {
                    continue;
                }
                // An item outside any call is its own step (its id is the call's).
                let mine = open.last().map_or(item.get("id").and_then(Value::as_str) == Some(id), |o| o == id);
                if !mine {
                    continue;
                }
                for (k, ch) in item.get("changes").and_then(Value::as_object).into_iter().flatten() {
                    if rel(k, cwd) == path
                        && let Some(d) = ch.get("unified_diff").and_then(Value::as_str)
                    {
                        let o = out.get_or_insert_with(String::new);
                        o.push_str(d);
                        o.push('\n');
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Hunks from a call's own arguments: the replaced text and its replacement (or a list of
/// them), or a whole new file. No line numbers: the call does not say where.
fn from_args(args: &Value, old: &str, new: &str, list: &str) -> Vec<Hunk> {
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    let pairs: Vec<(String, String)> = match args.get(list).and_then(Value::as_array) {
        Some(edits) => edits.iter().map(|e| (s(e, old).unwrap_or_default(), s(e, new).unwrap_or_default())).collect(),
        None => match (s(args, old), s(args, new)) {
            (Some(o), Some(n)) => vec![(o, n)],
            _ => match s(args, "content") {
                Some(c) => return vec![whole(&c)],
                None => Vec::new(),
            },
        },
    };
    pairs.into_iter().map(|(o, n)| replaced(&o, &n)).filter(|h| !h.lines.is_empty()).collect()
}

/// `old` replaced by `new`: lines the two share at the start and end are kept, the rest is
/// removed and added.
fn replaced(old: &str, new: &str) -> Hunk {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
    let mut lines: Vec<(Mark, String)> = a[..head].iter().map(|l| (Mark::Same, l.to_string())).collect();
    lines.extend(a[head..a.len() - tail].iter().map(|l| (Mark::Removed, l.to_string())));
    lines.extend(b[head..b.len() - tail].iter().map(|l| (Mark::Added, l.to_string())));
    lines.extend(a[a.len() - tail..].iter().map(|l| (Mark::Same, l.to_string())));
    Hunk { old_start: None, new_start: None, lines, hidden: 0 }
}

/// A whole new file: every line added, from line 1.
fn whole(text: &str) -> Hunk {
    Hunk {
        old_start: Some(0),
        new_start: Some(1),
        lines: text.lines().map(|l| (Mark::Added, l.to_string())).collect(),
        hidden: 0,
    }
}

/// At most [`MAX_HUNK_LINES`] lines over all of a change's hunks.
fn cap(mut hunks: Vec<Hunk>) -> Vec<Hunk> {
    let mut left = MAX_HUNK_LINES;
    for h in &mut hunks {
        if h.lines.len() > left {
            h.hidden += h.lines.len() - left;
            h.lines.truncate(left);
        }
        left -= h.lines.len();
    }
    hunks.retain(|h| !h.lines.is_empty() || h.hidden > 0);
    hunks
}

/// `before` with Claude Code's `structuredPatch` applied; None when a hunk does not match.
pub fn apply(before: &str, patch: &[Value]) -> Option<String> {
    let a: Vec<&str> = before.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut at = 0usize; // next line of `a` not yet copied
    for h in patch.iter().filter_map(structured) {
        let start = (h.old_start? as usize).saturating_sub(1);
        if start < at || start > a.len() {
            return None;
        }
        out.extend(a[at..start].iter().map(|l| l.to_string()));
        at = start;
        for (mark, text) in h.lines {
            match mark {
                Mark::Same | Mark::Removed => {
                    if a.get(at) != Some(&text.as_str()) {
                        return None;
                    }
                    if mark == Mark::Same {
                        out.push(text);
                    }
                    at += 1;
                }
                Mark::Added => out.push(text),
            }
        }
    }
    out.extend(a[at..].iter().map(|l| l.to_string()));
    let mut s = out.join("\n");
    if before.ends_with('\n') {
        s.push('\n');
    }
    Some(s)
}

/// Text for `tscope read --tab changes`.
pub fn dump(c: &Changes) -> String {
    let mut s = format!("改了 {} 个文件 · +{} −{}\n", c.files.len(), c.added, c.removed);
    if c.unread > 0 {
        s.push_str(&format!("{} 处改动读不回来\n", c.unread));
    }
    for f in &c.files {
        s.push_str(&format!("\n{}  {}", f.sum.path, sum_text(&f.sum)));
        if f.undone {
            s.push_str("  已撤销");
        }
        s.push('\n');
        for v in &f.changes {
            s.push_str(&format!("  {}\n", v.change.place()));
            for h in &v.hunks {
                let mut new = h.new_start;
                for (mark, text) in &h.lines {
                    let (sign, num) = match mark {
                        Mark::Added | Mark::Same => {
                            let n = new.map(|n| n.to_string()).unwrap_or_default();
                            new = new.map(|n| n + 1);
                            (if *mark == Mark::Added { '+' } else { ' ' }, n)
                        }
                        Mark::Removed => ('-', String::new()),
                    };
                    s.push_str(&format!("  {num:>4} {sign} {text}\n"));
                }
                if h.hidden > 0 {
                    s.push_str(&format!("       … 还有 {} 行\n", h.hidden));
                }
            }
        }
    }
    s
}

/// "+12 −3", or "新文件 +12".
pub fn sum_text(f: &FileSum) -> String {
    if f.created && f.removed == 0 {
        format!("新文件 +{}", f.added)
    } else if f.removed == 0 {
        format!("+{}", f.added)
    } else {
        format!("+{} −{}", f.added, f.removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unified_diffs() {
        let h = unified("--- a/x\n+++ b/x\n@@ -3,2 +3,3 @@ fn f\n a\n-b\n+c\n+d\n");
        assert_eq!(h.len(), 1);
        assert_eq!((h[0].old_start, h[0].new_start), (Some(3), Some(3)));
        assert_eq!(h[0].lines[1], (Mark::Removed, "b".into()));
        // No @@: one hunk without line numbers.
        let h = unified("--- a\n+++ b\n-x\n+y\n");
        assert_eq!((h.len(), h[0].old_start, h[0].lines.len()), (1, None, 2));
    }

    #[test]
    fn apply_checks_every_line() {
        let p: Vec<Value> = serde_json::from_str(r#"[{"oldStart":2,"newStart":2,"lines":[" b","-c","+C"]}]"#).unwrap();
        assert_eq!(apply("a\nb\nc\nd\n", &p).as_deref(), Some("a\nb\nC\nd\n"));
        assert_eq!(apply("a\nx\nc\nd\n", &p), None);
    }

    #[test]
    fn replaced_keeps_shared_lines() {
        let h = replaced("a\nb\nc", "a\nB\nc");
        assert_eq!(
            h.lines.iter().map(|(m, _)| *m).collect::<Vec<_>>(),
            [Mark::Same, Mark::Removed, Mark::Added, Mark::Same]
        );
    }
}
