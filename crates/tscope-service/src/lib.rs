//! The only API front ends use (02 §7.1). For now: open one session and build the reader.

pub mod activity;
pub mod ask;
pub mod changes;
pub mod compare;
pub mod dataset_view;
pub mod datasets;
pub mod detail;
pub mod dump;
pub mod export;
pub mod filter;
pub mod find;
pub mod first;
pub mod flags;
pub mod follow;
pub mod group;
pub mod group_view;
pub mod home;
pub mod html;
pub mod hub_open;
pub mod index;
pub mod judge;
pub mod key_center;
pub mod keymap;
pub mod labels;
pub mod lanes;
pub mod llm;
pub mod mapedit;
pub mod mcp;
pub mod nav;
pub mod outcome;
pub mod overview;
pub mod raw;
pub mod reader;
pub mod redact;
pub mod remote;
pub mod sample;
pub mod search;
pub mod send_card;
pub mod sessions;
pub mod settings_page;
pub mod shell;
pub mod similar;
pub mod sniff;
pub mod sources;
pub mod spend;
pub mod stats;
pub mod strip;
pub mod task_view;
pub mod tasks;
pub mod theme;
pub mod tql_ask;
pub mod track;
pub mod train;

use std::io;
use std::path::Path;

use tscope_model::Trajectory;

pub use activity::Rules;
pub use reader::{ReaderModel, ReaderOpts, build};

/// Open a session file: a Codex rollout (`rollout-*.jsonl[.zst]`, or one whose first record is
/// the `session_meta`), a pi session (its first line is the `session` header), a dataset's
/// trajectory, Claude Code; anything else in JSON is read as its records, each one 未识别
/// (06 M6-10). A Claude Code subagent file is read on its own, with its sidechain records.
pub fn open(path: &Path) -> io::Result<Trajectory> {
    if tscope_adapters::codex::is_rollout(path) {
        tscope_adapters::codex::read_file(path)
    } else if tscope_adapters::pi::is_session(path) {
        tscope_adapters::pi::read_file(path)
    } else if is_dataset_file(path) {
        tscope_adapters::dataset::read_file(path)
    } else if is_subagent_path(path) {
        tscope_adapters::claude_code::read_file(path, true)
    } else if is_claude_code(path) {
        tscope_adapters::claude_code::read_session(path)
    } else if tscope_adapters::codex::sniff(&head(path, 64 * 1024)) {
        tscope_adapters::codex::read_file(path)
    } else if tscope_adapters::pi::sniff(&head(path, 64 * 1024)) {
        tscope_adapters::pi::read_file(path)
    } else {
        tscope_adapters::generic::read_file(path)
    }
}

fn head(path: &Path, n: u64) -> Vec<u8> {
    let mut v = Vec::new();
    if let Ok(f) = std::fs::File::open(path) {
        let _ = std::io::Read::read_to_end(&mut std::io::Read::take(f, n), &mut v);
    }
    v
}

/// Whether a file is read as a Claude Code session: it looks like one, or it is still empty
/// (a session being started).
pub fn is_claude_code(path: &Path) -> bool {
    let h = head(path, 256 * 1024);
    h.iter().all(u8::is_ascii_whitespace) || tscope_adapters::claude_code::looks_like(&h)
}

/// Whether a file is a dataset trajectory written by [`datasets::import`] (its first line is
/// the `trajectory` header).
pub fn is_dataset_file(path: &Path) -> bool {
    let mut head = vec![0u8; 4096];
    let n = std::fs::File::open(path).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).unwrap_or(0);
    tscope_adapters::dataset::sniff(&head[..n])
}

/// Whether a path is a Claude Code subagent file (`…/subagents/agent-*.jsonl`).
pub fn is_subagent_path(path: &Path) -> bool {
    path.parent().and_then(|p| p.file_name()).is_some_and(|n| n == "subagents")
}
