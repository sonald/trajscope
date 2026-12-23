//! Building the index (02 §5) from the sources on this machine. One call walks a source,
//! brings each file's segments up to date and drops files that are gone.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use tscope_adapters::claude_code;
use tscope_model::{Harness, Trajectory};
use tscope_payload::record::read_source;
use tscope_store::fts::FtsDoc;
use tscope_store::{Change, Doc, Input, Parsed, Store};

use crate::is_subagent_path;
use crate::reader::{Numbering, numbering};
use crate::search::fts_docs;
use crate::sources::Source;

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

/// The id the index gives a trajectory read from its file (02 §3.2 `traj_id`): the same
/// as in `trajectories.traj_id`, and the same on any machine.
pub fn traj_id_of(t: &Trajectory) -> u64 {
    let native = if t.harness == Harness::ClaudeCode { claude_native_id(Path::new(&t.path)) } else { t.id.clone() };
    tscope_store::traj_id(t.harness.id(), &native)
}

fn claude_native_id(path: &Path) -> String {
    let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if is_subagent_path(path) {
        let session = path.parent().and_then(Path::parent).map(stem).unwrap_or_default();
        format!("{session}/{}", stem(path))
    } else {
        stem(path)
    }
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
            native_id: claude_native_id(path),
            parent_native_id: Some(session),
            agent_id: Some(agent),
            numbering,
        }
    } else {
        Doc { traj, native_id: claude_native_id(path), parent_native_id: None, agent_id: None, numbering }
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
pub const CODEX: &str = "codex";
pub const PI: &str = "pi";
pub const DATASET: &str = "dataset";

/// Bumped whenever an adapter, the numbering or `tscope_store::rows` changes what is stored
/// for the same file: an index of another version is rebuilt (unchanged files are never read
/// again otherwise).
pub const PARSER_VERSION: u32 = 3;

/// Open the index for writing, as this version of the parsers writes it.
pub fn open_store(root: &Path) -> Result<Store> {
    Store::open_writer_for(root, PARSER_VERSION)
}

/// Open the index read-only (while another process writes it).
pub fn open_store_reader(root: &Path) -> Result<Store> {
    Store::open_reader_for(root, PARSER_VERSION)
}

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

/// Read a pi session into the document the store keeps. Always whole: a new entry can move
/// the route shown to another branch, so earlier rows are not final.
pub fn pi_parse(path: &Path, bytes: &[u8]) -> Parsed {
    let traj = tscope_adapters::pi::parse(path, bytes);
    let numbers = numbering(&traj, false, &mut Numbering::default());
    let native_id = traj.id.clone();
    let parent_native_id = traj.parent_id.clone();
    Parsed { docs: vec![Doc { traj, native_id, parent_native_id, agent_id: None, numbering: numbers }], resume: None }
}

/// Read a dataset trajectory file (written whole, never appended to).
pub fn dataset_parse(path: &Path, bytes: &[u8]) -> Parsed {
    let traj = tscope_adapters::dataset::parse(path, bytes);
    let numbers = numbering(&traj, false, &mut Numbering::default());
    let native_id = traj.id.clone();
    Parsed {
        docs: vec![Doc { traj, native_id, parent_native_id: None, agent_id: None, numbering: numbers }],
        resume: None,
    }
}

/// A source's files, listed before any is read, so progress has a total from the start.
#[derive(Clone, Debug)]
pub struct Scan {
    pub source: Source,
    /// The folder is there.
    pub exists: bool,
    pub files: Vec<PathBuf>,
    /// Sessions among `files` (a Claude Code subagent file is part of its session).
    pub sessions: usize,
    pub bytes: u64,
    /// The sessions by the month they were last written (see [`month_of`]), oldest first.
    pub months: Vec<(i64, usize)>,
}

pub fn scan(source: &Source) -> Scan {
    let exists = source.root.is_dir();
    let files = if exists { source.files() } else { Vec::new() };
    let sessions = files.iter().filter(|f| !is_subagent_path(f)).count();
    let mut bytes = 0;
    let mut months = std::collections::BTreeMap::<i64, usize>::new();
    for f in &files {
        let Ok(m) = std::fs::metadata(f) else { continue };
        bytes += m.len();
        let written = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        if let Some(d) = written.filter(|_| !is_subagent_path(f)) {
            *months.entry(month_of(d.as_millis() as i64)).or_default() += 1;
        }
    }
    Scan { source: source.clone(), exists, files, sessions, bytes, months: months.into_iter().collect() }
}

/// A month as one number: year × 12 + the month from 0 (UTC; the 第一次打开 page's bars).
pub fn month_of(ms: i64) -> i64 {
    let (y, m, _) = crate::home::civil(ms, 0);
    y * 12 + m - 1
}

/// Bring one file's rows up to date, read the way its harness needs, and its full-text
/// documents with them (seen by searches after [`Store::fts_commit`]).
pub fn sync_one(store: &mut Store, harness: Harness, path: &Path) -> Result<Change> {
    // Documents of a file read whole are made from what was just parsed.
    let mut fts: Option<Vec<FtsDoc>> = None;
    let change = match harness {
        Harness::ClaudeCode => store.sync(path, CLAUDE, |input| {
            let whole = match input {
                Input::Whole(b) => Some(b),
                Input::Tail { .. } => None,
            };
            let p = claude_parse(path, input)?;
            if let (Some(bytes), Some(d)) = (whole, p.docs.first()) {
                fts = Some(fts_docs(&d.traj, &d.numbering, bytes));
            }
            Ok(p)
        }),
        // Compressed or not, a rollout is read whole on any change.
        Harness::Codex => store.sync_file(path, CODEX, || {
            let p = codex_parse(path)?;
            if let Some(d) = p.docs.first() {
                let source = read_source(path)?;
                fts = Some(fts_docs(&d.traj, &d.numbering, &source));
            }
            Ok(p)
        }),
        // Whole: a new entry can move the route shown to another branch.
        Harness::Pi => store.sync(path, PI, |input| match input {
            Input::Whole(bytes) => {
                let p = pi_parse(path, bytes);
                if let Some(d) = p.docs.first() {
                    fts = Some(fts_docs(&d.traj, &d.numbering, bytes));
                }
                Ok(p)
            }
            Input::Tail { .. } => anyhow::bail!("pi sessions are read whole"),
        }),
        // A file no adapter knows is opened, never indexed (06 M6-10).
        Harness::Other => anyhow::bail!("{} 认不出是哪种会话，不进索引", path.display()),
        // A dataset is one entry (its dataset.toml); its trajectories are its row files, each
        // with its own full-text documents.
        Harness::Dataset => {
            let before: Vec<String> = store.trajectories(path)?.into_iter().map(|t| t.path).collect();
            let mut docs_of: Vec<(PathBuf, Vec<FtsDoc>)> = Vec::new();
            let change = store.sync_file(path, DATASET, || {
                let mut all = Vec::new();
                for f in crate::datasets::row_files(path) {
                    let bytes = std::fs::read(&f)?;
                    let p = dataset_parse(&f, &bytes);
                    for d in &p.docs {
                        docs_of.push((f.clone(), fts_docs(&d.traj, &d.numbering, &bytes)));
                    }
                    all.extend(p.docs);
                }
                Ok(Parsed { docs: all, resume: None })
            })?;
            if docs_of.is_empty() && change != Change::Removed && !store.fts_done(path)? {
                // Unchanged, but its documents never committed (or the full-text index is new).
                for f in crate::datasets::row_files(path) {
                    let bytes = std::fs::read(&f)?;
                    for d in &dataset_parse(&f, &bytes).docs {
                        docs_of.push((f.clone(), fts_docs(&d.traj, &d.numbering, &bytes)));
                    }
                }
            }
            if !docs_of.is_empty() || change == Change::Removed {
                let now: HashSet<&Path> = docs_of.iter().map(|(p, _)| p.as_path()).collect();
                for gone in before.iter().map(Path::new).filter(|p| !now.contains(p)) {
                    store.fts_remove(gone)?;
                }
                for (f, docs) in &docs_of {
                    store.fts_replace(f, docs)?;
                }
                // The entry itself: marks its documents done.
                store.fts_replace(path, &[])?;
            }
            return Ok(change);
        }
    }?;
    if fts.is_none() && change != Change::Removed && !store.fts_done(path)? {
        // Read on from the checkpoint (an output that came now can belong to a call indexed
        // before), or unchanged but its documents never committed (indexing stopped before the
        // commit, or the full-text index was made new): make them from the whole file.
        let source = read_source(path)?;
        let p = match harness {
            Harness::ClaudeCode => {
                let end = source.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
                claude_parse(path, Input::Whole(&source[..end]))?
            }
            Harness::Codex => codex_parse(path)?,
            Harness::Pi => {
                let end = source.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
                pi_parse(path, &source[..end])
            }
            // Never reached: a dataset returns above, and no folder holds other files.
            Harness::Dataset | Harness::Other => return Ok(change),
        };
        if let Some(d) = p.docs.first() {
            fts = Some(fts_docs(&d.traj, &d.numbering, &source));
        }
    }
    if let Some(docs) = fts {
        store.fts_replace(path, &docs)?;
    }
    Ok(change)
}

/// Files whose full-text documents are committed together while indexing.
pub const FTS_COMMIT_EVERY: usize = 64;

/// Index a scanned source: every file, then drop the files under its folder that are gone.
/// `progress(done)` is called after each file. Searches see the source's documents when it
/// is done.
pub fn index_scan(store: &mut Store, scan: &Scan, progress: &mut dyn FnMut(usize)) -> Result<Report> {
    let start = Instant::now();
    let mut r = Report { files: scan.files.len(), ..Report::default() };
    for (i, f) in scan.files.iter().enumerate() {
        match sync_one(store, scan.source.harness, f) {
            Ok(c) => r.add(c),
            Err(_) => r.failed += 1,
        }
        // Now and then, so a long first index that gets stopped keeps what it did.
        if store.fts_uncommitted() >= FTS_COMMIT_EVERY {
            store.fts_commit()?;
        }
        progress(i + 1);
    }
    r.removed = forget_missing(store, scan.source.tag(), &scan.source.root, &scan.files)?;
    store.fts_commit()?;
    r.ms = start.elapsed().as_millis();
    Ok(r)
}

/// Take a folder's sessions out of the index (设置 › 来源 › 移除); the files are not touched.
/// How many files were dropped.
pub fn forget_source(data: &Path, source: &Source) -> Result<usize> {
    let mut store = open_store(data)?;
    let n = forget_missing(&mut store, source.tag(), &source.root, &[])?;
    store.fts_commit()?;
    Ok(n)
}

/// Drop files of one source under `root` that are no longer there.
fn forget_missing(store: &mut Store, source: &str, root: &Path, files: &[PathBuf]) -> Result<usize> {
    let keep: HashSet<&PathBuf> = files.iter().collect();
    let gone: Vec<PathBuf> = store
        .files()?
        .into_iter()
        .filter(|f| f.source == source)
        .map(|f| PathBuf::from(f.path))
        .filter(|p| p.starts_with(root) && !keep.contains(p))
        .collect();
    for p in &gone {
        if source == DATASET {
            // Its trajectories' documents are under their own paths.
            for t in store.trajectories(p)? {
                store.fts_remove(Path::new(&t.path))?;
            }
        }
        store.remove(p)?;
    }
    Ok(gone.len())
}

fn index_root(store: &mut Store, harness: Harness, root: &Path) -> Result<Report> {
    let s = scan(&Source { harness, root: root.to_path_buf(), added: false });
    index_scan(store, &s, &mut |_| {})
}

/// Bring the index up to date with a Claude Code projects root.
pub fn index_claude(store: &mut Store, root: &Path) -> Result<Report> {
    index_root(store, Harness::ClaudeCode, root)
}

/// Bring the index up to date with a Codex home (`~/.codex`) or its sessions directory.
pub fn index_codex(store: &mut Store, root: &Path) -> Result<Report> {
    index_root(store, Harness::Codex, root)
}

/// Bring the index up to date with a pi home (`~/.pi`) or its sessions directory.
pub fn index_pi(store: &mut Store, root: &Path) -> Result<Report> {
    index_root(store, Harness::Pi, root)
}

/// One source as the index job sees it (board Home-first: a row with its progress).
#[derive(Clone, Debug)]
pub struct SourceState {
    pub source: Source,
    /// Its folder was listed: `exists`, `sessions` and `bytes` are known, `total` too.
    pub scanned: bool,
    pub exists: bool,
    pub sessions: usize,
    pub bytes: u64,
    /// Sessions by month, as [`Scan::months`].
    pub months: Vec<(i64, usize)>,
    /// Files to read and files read so far.
    pub total: usize,
    pub done: usize,
    pub failed: usize,
    pub finished: bool,
}

#[derive(Clone, Debug, Default)]
pub struct JobState {
    pub sources: Vec<SourceState>,
    /// Every source is done (or the job could not start: see `error`).
    pub finished: bool,
    pub error: Option<String>,
}

/// Indexes sources on a thread of its own, owning the index writer; the window reads
/// [`Job::state`] as it goes. Sources added while it runs join the queue.
pub struct Job {
    state: std::sync::Arc<std::sync::Mutex<JobState>>,
    data: PathBuf,
    hold_at: Option<usize>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Job {
    /// Start indexing `sources` into the index at `data`. `hold_at`: stop after that many
    /// files and wait (for a screenshot of the progress; never in normal use).
    pub fn start(data: PathBuf, mut sources: Vec<Source>, hold_at: Option<usize>) -> Job {
        // Datasets imported into this index are read like one more folder.
        let datasets = crate::datasets::source(&data);
        if datasets.root.is_dir() && !sources.iter().any(|s| s.root == datasets.root) {
            sources.push(datasets);
        }
        let state = JobState { sources: sources.into_iter().map(SourceState::new).collect(), ..Default::default() };
        let mut j = Job { state: std::sync::Arc::new(std::sync::Mutex::new(state)), data, hold_at, thread: None };
        j.spawn(0);
        j
    }

    pub fn state(&self) -> JobState {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Index another source too: after the ones queued, or now if the job had finished.
    pub fn add(&mut self, source: Source) {
        let restart = {
            let Ok(mut s) = self.state.lock() else { return };
            if s.sources.iter().any(|x| x.source.root == source.root) {
                return;
            }
            s.sources.push(SourceState::new(source));
            let restart = s.finished && s.error.is_none();
            s.finished = false;
            restart.then_some(s.sources.len() - 1)
        };
        if let Some(from) = restart {
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
            self.spawn(from);
        }
    }

    /// Stop reading a folder (移除): only once the job has finished. True when it was dropped.
    pub fn remove(&mut self, root: &Path) -> bool {
        let Ok(mut s) = self.state.lock() else { return false };
        if !s.finished {
            return false;
        }
        let before = s.sources.len();
        s.sources.retain(|x| x.source.root != root);
        s.sources.len() != before
    }

    /// Index every source again, if the job has finished (sessions started since, files that
    /// grew). Returns whether it started.
    pub fn again(&mut self) -> bool {
        {
            let Ok(mut s) = self.state.lock() else { return false };
            if !s.finished {
                return false;
            }
            for x in s.sources.iter_mut() {
                *x = SourceState::new(x.source.clone());
            }
            s.finished = false;
            s.error = None;
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.spawn(0);
        true
    }

    /// Wait for the job to finish (tests and the command line).
    pub fn wait(mut self) -> JobState {
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.state()
    }

    fn spawn(&mut self, from: usize) {
        let (state, data, hold) = (self.state.clone(), self.data.clone(), self.hold_at);
        self.thread = Some(std::thread::spawn(move || run_job(&state, &data, from, hold)));
    }
}

impl SourceState {
    /// `source` as listed now (设置 › 来源 in the terminal app, which does not index): its
    /// folder walked, nothing read.
    pub fn scanned_now(source: Source) -> Self {
        let sc = scan(&source);
        SourceState {
            scanned: true,
            exists: sc.exists,
            sessions: sc.sessions,
            bytes: sc.bytes,
            months: sc.months,
            total: sc.files.len(),
            done: sc.files.len(),
            finished: true,
            ..SourceState::new(source)
        }
    }

    fn new(source: Source) -> Self {
        SourceState {
            source,
            scanned: false,
            exists: false,
            sessions: 0,
            bytes: 0,
            months: Vec::new(),
            total: 0,
            done: 0,
            failed: 0,
            finished: false,
        }
    }
}

fn run_job(state: &std::sync::Mutex<JobState>, data: &Path, from: usize, hold: Option<usize>) {
    let set = |f: &mut dyn FnMut(&mut JobState)| {
        if let Ok(mut s) = state.lock() {
            f(&mut s);
        }
    };
    let mut store = match open_store(data) {
        Ok(s) => s,
        Err(e) => {
            let msg = if e.downcast_ref::<tscope_store::Locked>().is_some() {
                "另一个程序正在建索引，这次只读已有的索引".to_string()
            } else {
                format!("打不开索引：{e}")
            };
            set(&mut |s| {
                s.error = Some(msg.clone());
                s.finished = true;
            });
            return;
        }
    };
    let mut i = from;
    let mut read = 0usize;
    loop {
        // List every queued folder first, so each row has its total before reading starts.
        let queued: Vec<(usize, Source)> = state
            .lock()
            .map(|s| {
                s.sources
                    .iter()
                    .enumerate()
                    .skip(i)
                    .filter(|(_, x)| !x.scanned)
                    .map(|(k, x)| (k, x.source.clone()))
                    .collect()
            })
            .unwrap_or_default();
        for (k, src) in queued {
            let sc = scan(&src);
            set(&mut |s| {
                let r = &mut s.sources[k];
                r.scanned = true;
                r.exists = sc.exists;
                r.sessions = sc.sessions;
                r.bytes = sc.bytes;
                r.months = sc.months.clone();
                r.total = sc.files.len();
            });
        }
        let Some(src) = state.lock().ok().and_then(|s| s.sources.get(i).map(|x| x.source.clone())) else {
            set(&mut |s| s.finished = true);
            // Another source may have been queued between the look and the flag: go on.
            if state.lock().is_ok_and(|s| s.sources.len() > i) {
                set(&mut |s| s.finished = false);
                continue;
            }
            return;
        };
        let sc = scan(&src);
        let result = index_scan(&mut store, &sc, &mut |done| {
            set(&mut |s| s.sources[i].done = done);
            read += 1;
            if hold.is_some_and(|h| read >= h) {
                loop {
                    std::thread::park();
                }
            }
        });
        set(&mut |s| {
            let r = &mut s.sources[i];
            r.total = sc.files.len();
            r.done = sc.files.len();
            r.failed = result.as_ref().map_or(r.total, |rep| rep.failed);
            r.finished = true;
        });
        i += 1;
    }
}
