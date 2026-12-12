//! File changes in a session (03 §3.1 改了哪些文件, §3.3 改动): every call that edited or
//! wrote a file, where it is in the reader, and the lines it added and removed as the record
//! says. 05 M2-8 uses the per-file sums; M2-9 rebuilds each file's diff from these calls.
//!
//! The sums are of what each call changed, not the final diff: a line changed twice counts
//! twice, and a change undone later still counts.

use std::collections::BTreeMap;

use tscope_model::{EventKind, ToolKind, Trajectory};

use crate::reader::{ReaderModel, rel, steps_in};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    /// Relative to the session's working folder when inside it.
    pub path: String,
    pub turn: usize,
    pub step: usize,
    pub seq: u32,
    pub added: u32,
    pub removed: u32,
    /// The call made the file (Claude Code says so in Write's result).
    pub created: bool,
}

/// Every edit and write that did not fail, in order.
pub fn file_changes(m: &ReaderModel, t: &Trajectory) -> Vec<FileChange> {
    let cwd = t.cwd.as_deref();
    let mut out = Vec::new();
    for turn in &m.turns {
        for s in steps_in(turn) {
            let Some(EventKind::ToolCall(c)) = t.event(s.seq).map(|e| &e.kind) else { continue };
            if !matches!(c.kind, ToolKind::Edit | ToolKind::Write) {
                continue;
            }
            let Some(path) = &c.path else { continue };
            if c.result.as_ref().is_some_and(|r| r.is_error || r.interrupted) {
                continue;
            }
            let created = c.kind == ToolKind::Write
                && c.result.as_ref().is_some_and(|r| r.head.starts_with("File created successfully"));
            out.push(FileChange {
                path: rel(path, cwd),
                turn: turn.index,
                step: s.n,
                seq: s.seq,
                added: c.lines_added.unwrap_or(0),
                removed: c.lines_removed.unwrap_or(0),
                created,
            });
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
