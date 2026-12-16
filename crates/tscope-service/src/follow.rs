//! Reading a session that is still being written (01 LV-2, 05 M2-2): open it, then pick up
//! what was appended, read from where the last read stopped.
//!
//! The front end calls [`Follower::poll`] a few times a second; a poll is one `stat` when
//! nothing changed. Only complete lines are read: a half-written last line waits for its
//! newline. A file that is not being written any more and ends in a half line shows it as a
//! placeholder (01 ING-8), as [`crate::open`] does.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use tscope_adapters::claude_code::{self, Resume};
use tscope_model::{Subagent, Trajectory};

use crate::is_subagent_path;

/// A file changed within this long ago counts as being written.
pub const LIVE_FOR: Duration = Duration::from_secs(120);

pub struct Follower {
    path: PathBuf,
    subagent: bool,
    resume: Resume,
    /// Size at the last look.
    size: u64,
    /// The open read a half line at the end (the file was not being written): any change
    /// means reading it again from the start.
    whole: bool,
    /// Subagent files and their sizes at the last look.
    subagents: HashMap<PathBuf, u64>,
    last_change: SystemTime,
}

/// What a poll found.
pub enum Poll {
    Nothing,
    /// New records, and subagents that are new or grew (read whole: they are small).
    Grew {
        delta: Option<Box<Trajectory>>,
        subagents: Vec<Subagent>,
    },
    /// A file read whole changed: here it is, read again (a pi session, a Codex rollout).
    Reread(Box<Trajectory>),
    /// The file got shorter or was replaced: open it again.
    Rewritten,
}

fn complete(bytes: &[u8]) -> usize {
    bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1)
}

fn mtime(m: &fs::Metadata) -> SystemTime {
    m.modified().unwrap_or(SystemTime::UNIX_EPOCH)
}

impl Follower {
    /// Read a session file and get ready to follow it.
    pub fn open(path: &Path) -> io::Result<(Trajectory, Follower)> {
        let subagent = is_subagent_path(path);
        let meta = fs::metadata(path)?;
        if tscope_adapters::codex::is_rollout(path)
            || tscope_adapters::pi::is_session(path)
            || crate::is_dataset_file(path)
            || (!subagent && !crate::is_claude_code(path))
        {
            // Read whole again on any change: a Codex rollout is compressed; in a pi session a
            // new entry can move the route shown to another branch; a dataset sample is written
            // once; a file of another kind is read as its records (06 M6-10).
            let t = crate::open(path)?;
            let f = Follower {
                path: path.to_path_buf(),
                subagent,
                resume: Resume::default(),
                size: meta.len(),
                whole: true,
                subagents: HashMap::new(),
                last_change: mtime(&meta),
            };
            return Ok((t, f));
        }
        let bytes = fs::read(path)?;
        let end = complete(&bytes);
        let live = mtime(&meta).elapsed().is_ok_and(|d| d < LIVE_FOR);
        let whole = end < bytes.len() && !live;
        let upto = if whole { bytes.len() } else { end };
        let (mut t, resume) = claude_code::parse_from(path, &bytes[..upto], subagent, None);
        let mut subagents = HashMap::new();
        if !subagent {
            for f in claude_code::subagent_files(path) {
                let size = fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
                t.subagents.push(read_subagent(&f)?);
                subagents.insert(f, size);
            }
        }
        let f = Follower {
            path: path.to_path_buf(),
            subagent,
            resume,
            size: meta.len(),
            whole,
            subagents,
            last_change: mtime(&meta),
        };
        Ok((t, f))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the file (or one of its subagents) changed within [`LIVE_FOR`].
    pub fn is_live(&self) -> bool {
        self.last_change.elapsed().is_ok_and(|d| d < LIVE_FOR)
    }

    pub fn poll(&mut self) -> io::Result<Poll> {
        let meta = fs::metadata(&self.path)?;
        let size = meta.len();
        let mut delta = None;
        if size != self.size {
            if self.whole {
                let t = crate::open(&self.path)?;
                self.size = size;
                self.last_change = mtime(&meta);
                return Ok(Poll::Reread(Box::new(t)));
            }
            if size < self.resume.offset {
                return Ok(Poll::Rewritten);
            }
            let mut f = fs::File::open(&self.path)?;
            f.seek(SeekFrom::Start(self.resume.offset))?;
            let mut bytes = Vec::new();
            f.read_to_end(&mut bytes)?;
            let end = complete(&bytes);
            self.size = self.resume.offset + bytes.len() as u64;
            self.last_change = mtime(&meta);
            if end > 0 {
                let (d, r) = claude_code::parse_from(&self.path, &bytes[..end], self.subagent, Some(&self.resume));
                self.resume = r;
                delta = Some(Box::new(d));
            }
        }
        let mut subagents = Vec::new();
        if !self.subagent {
            for f in claude_code::subagent_files(&self.path) {
                let Ok(m) = fs::metadata(&f) else { continue };
                if self.subagents.get(&f) != Some(&m.len()) {
                    self.subagents.insert(f.clone(), m.len());
                    self.last_change = self.last_change.max(mtime(&m));
                    subagents.push(read_subagent(&f)?);
                }
            }
        }
        Ok(if delta.is_none() && subagents.is_empty() { Poll::Nothing } else { Poll::Grew { delta, subagents } })
    }
}

fn read_subagent(f: &Path) -> io::Result<Subagent> {
    let trajectory = claude_code::read_file(f, true)?;
    let stem = f.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    Ok(Subagent { agent_id: stem.strip_prefix("agent-").unwrap_or(stem).to_string(), trajectory })
}
