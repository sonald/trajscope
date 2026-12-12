//! Building the index (02 §5) from the sources on this machine. One call walks a source,
//! brings each file's segments up to date and drops files that are gone.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use tscope_adapters::claude_code;
use tscope_model::Trajectory;
use tscope_store::{Change, Doc, Input, Parsed, Store};

use crate::is_subagent_path;
use crate::reader::{Numbering, numbering};

/// Where the index lives: `$TSCOPE_DATA_DIR`, else `$XDG_DATA_HOME/trajscope`, else
/// `~/.local/share/trajscope` (macOS: `~/Library/Application Support/trajscope`).
pub fn default_root() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("TSCOPE_DATA_DIR") {
        return Some(PathBuf::from(d));
    }
    if let Some(d) = std::env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d).join("trajscope"));
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    if cfg!(target_os = "macos") {
        Some(home.join("Library/Application Support/trajscope"))
    } else {
        Some(home.join(".local/share/trajscope"))
    }
}

/// Counts from one pass over a source.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub files: usize,
    pub new: usize,
    pub appended: usize,
    /// Truncated, replaced or rotated: read again from the start.
    pub rebuilt: usize,
    pub unchanged: usize,
    pub removed: usize,
    pub failed: usize,
    pub ms: u128,
}

impl Report {
    fn add(&mut self, c: Change) {
        match c {
            Change::New => self.new += 1,
            Change::Appended => self.appended += 1,
            Change::Truncated | Change::Replaced | Change::Rotated => self.rebuilt += 1,
            Change::Unchanged => self.unchanged += 1,
            Change::Removed => self.removed += 1,
        }
    }
}

/// What is kept at a Claude Code file's checkpoint to read on from there.
#[derive(Serialize, Deserialize)]
struct ClaudeResume {
    adapter: claude_code::Resume,
    numbering: Numbering,
}

/// Read a Claude Code file (a main session or one of its subagents), whole or from its
/// checkpoint, into the document the store keeps.
pub fn claude_parse(path: &Path, input: Input<'_>) -> Result<Parsed> {
    let subagent = is_subagent_path(path);
    let (traj, adapter, mut n) = match input {
        Input::Whole(bytes) => {
            let (t, r) = claude_code::parse_from(path, bytes, subagent, None);
            (t, r, Numbering::default())
        }
        Input::Tail { bytes, resume } => {
            let from: ClaudeResume = serde_json::from_str(resume)?;
            let (t, r) = claude_code::parse_from(path, bytes, subagent, Some(&from.adapter));
            (t, r, from.numbering)
        }
    };
    let numbers = numbering(&traj, subagent, &mut n);
    let resume = serde_json::to_string(&ClaudeResume { adapter, numbering: n })?;
    Ok(Parsed { docs: vec![claude_doc(path, traj, numbers)], resume: Some(resume) })
}

/// The document for one Claude Code file, with its reader numbering.
pub fn claude_doc(path: &Path, traj: Trajectory, numbering: Vec<(u32, u32)>) -> Doc {
    let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if is_subagent_path(path) {
        // <session>/subagents/agent-<id>.jsonl
        let session = path.parent().and_then(Path::parent).map(stem).unwrap_or_default();
        let file = stem(path);
        let agent = file.strip_prefix("agent-").unwrap_or(&file).to_string();
        Doc {
            traj,
            native_id: format!("{session}/{file}"),
            parent_native_id: Some(session),
            agent_id: Some(agent),
            numbering,
        }
    } else {
        Doc { traj, native_id: stem(path), parent_native_id: None, agent_id: None, numbering }
    }
}

/// Every Claude Code file under a projects root: sessions and their subagents.
pub fn claude_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for f in claude_code::discover(root) {
        out.extend(claude_code::subagent_files(&f));
        out.push(f);
    }
    out
}

pub const CLAUDE: &str = "claude_code";

/// Bring the index up to date with a Claude Code projects root.
pub fn index_claude(store: &mut Store, root: &Path) -> Result<Report> {
    let start = Instant::now();
    let files = claude_files(root);
    let mut r = Report { files: files.len(), ..Report::default() };
    for f in &files {
        match store.sync(f, CLAUDE, |input| claude_parse(f, input)) {
            Ok(c) => r.add(c),
            Err(_) => r.failed += 1,
        }
    }
    // Only files under this root are pruned; another root's files stay.
    let keep: HashSet<PathBuf> = files.into_iter().collect();
    let gone: Vec<PathBuf> = store
        .files()?
        .into_iter()
        .filter(|f| f.source == CLAUDE)
        .map(|f| PathBuf::from(f.path))
        .filter(|p| p.starts_with(root) && !keep.contains(p))
        .collect();
    for p in gone {
        store.remove(&p)?;
        r.removed += 1;
    }
    r.ms = start.elapsed().as_millis();
    Ok(r)
}

pub const CODEX: &str = "codex";

/// Read a Codex rollout into the document the store keeps. Compressed, so always whole.
pub fn codex_parse(path: &Path) -> Result<Parsed> {
    let traj = tscope_adapters::codex::read_file(path)?;
    let numbers = numbering(&traj, false, &mut Numbering::default());
    let native_id = traj.id.clone();
    let parent_native_id = traj.parent_id.clone();
    Ok(Parsed {
        docs: vec![Doc { traj, native_id, parent_native_id, agent_id: None, numbering: numbers }],
        resume: None,
    })
}

/// Bring the index up to date with a Codex home (`~/.codex`) or its sessions directory.
pub fn index_codex(store: &mut Store, root: &Path) -> Result<Report> {
    let start = Instant::now();
    let files = tscope_adapters::codex::discover(root);
    let mut r = Report { files: files.len(), ..Report::default() };
    for f in &files {
        match store.sync_file(f, CODEX, || codex_parse(f)) {
            Ok(c) => r.add(c),
            Err(_) => r.failed += 1,
        }
    }
    r.removed = forget_missing(store, CODEX, root, files)?;
    r.ms = start.elapsed().as_millis();
    Ok(r)
}

/// Drop files of one source under `root` that are no longer there.
fn forget_missing(store: &mut Store, source: &str, root: &Path, files: Vec<PathBuf>) -> Result<usize> {
    let keep: HashSet<PathBuf> = files.into_iter().collect();
    let gone: Vec<PathBuf> = store
        .files()?
        .into_iter()
        .filter(|f| f.source == source)
        .map(|f| PathBuf::from(f.path))
        .filter(|p| p.starts_with(root) && !keep.contains(p))
        .collect();
    for p in &gone {
        store.remove(p)?;
    }
    Ok(gone.len())
}

pub const PI: &str = "pi";

/// Read a pi session into the document the store keeps. Always whole: a new entry can move
/// the route shown to another branch, so earlier rows are not final.
pub fn pi_parse(path: &Path, bytes: &[u8]) -> Parsed {
    let traj = tscope_adapters::pi::parse(path, bytes);
    let numbers = numbering(&traj, false, &mut Numbering::default());
    let native_id = traj.id.clone();
    let parent_native_id = traj.parent_id.clone();
    Parsed { docs: vec![Doc { traj, native_id, parent_native_id, agent_id: None, numbering: numbers }], resume: None }
}

/// Bring the index up to date with a pi home (`~/.pi`) or its sessions directory.
pub fn index_pi(store: &mut Store, root: &Path) -> Result<Report> {
    let start = Instant::now();
    let files: Vec<PathBuf> =
        tscope_adapters::pi::discover(root).into_iter().filter(|f| tscope_adapters::pi::is_session(f)).collect();
    let mut r = Report { files: files.len(), ..Report::default() };
    for f in &files {
        let parse = |input: Input<'_>| match input {
            Input::Whole(bytes) => Ok(pi_parse(f, bytes)),
            Input::Tail { .. } => anyhow::bail!("pi sessions are read whole"),
        };
        match store.sync(f, PI, parse) {
            Ok(c) => r.add(c),
            Err(_) => r.failed += 1,
        }
    }
    r.removed = forget_missing(store, PI, root, files)?;
    r.ms = start.elapsed().as_millis();
    Ok(r)
}
