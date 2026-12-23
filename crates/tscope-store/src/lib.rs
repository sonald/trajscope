//! The index (02 §5): a SQLite catalog and immutable Parquet segments, one pair per source
//! file.
//!
//! ```text
//! <root>/catalog.db                                   files, segments, trajectories (WAL)
//! <root>/index.lock                                   held by the one process that writes
//! <root>/segments/<source>/<file_id>/g<generation>/traj.parquet
//! <root>/segments/<source>/<file_id>/g<generation>/steps.parquet
//! <root>/fts/                                         full-text index (tantivy, see fts)
//! ```
//!
//! The index is a cache of the source files: a schema change rebuilds it, nothing migrates.
//! The catalog says which segments are live; readers list them from there and never glob,
//! because the two files of a generation cannot be swapped together. A generation is written
//! to its own directory, synced, and only then made live by one catalog transaction; the
//! previous generation is deleted after. Directories the catalog does not name (a crash
//! between the two) are removed when a writer opens the store.
//!
//! Each file keeps a checkpoint: the end of its last complete line, plus a hash of the 4 KiB
//! before it. Only complete lines are indexed; a half-written last line waits for its newline.
//! A file that grew with the same tail is an append. One that shrank below the checkpoint,
//! whose tail changed, or that is a different inode, is read again from the start.
//!
//! An append is read from the checkpoint on, with the parser's saved state (`resume`), and
//! written as one more part of the current generation: `steps-<n>.parquet` beside the others,
//! and a new `traj-<n>.parquet` holding the whole file's row. Rows already written are never
//! changed. After [`MAX_PARTS`] parts the rows are merged into a new generation.

pub mod fts;
pub mod judges;
pub mod labels;
pub mod rows;
pub mod track;

use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use parquet::arrow::ArrowWriter;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::basic::{Compression, ZstdLevel};
use parquet::file::properties::WriterProperties;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use sha2::{Digest, Sha256};

pub use rows::{Doc, StepRow, TrajRow, traj_id};

/// Bump when the catalog or a segment's columns change: the index is then rebuilt.
pub const SCHEMA_VERSION: i64 = 10;
/// Delta parts a generation may collect before they are merged into a new one.
pub const MAX_PARTS: i64 = 8;
/// Bytes before the checkpoint whose hash tells an append from a rewrite.
const TAIL: usize = 4096;

/// Another process holds `index.lock`; open as a reader instead.
#[derive(Debug)]
pub struct Locked;

impl std::fmt::Display for Locked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("another process is writing the index")
    }
}

impl std::error::Error for Locked {}

/// What [`Store::sync`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    New,
    Unchanged,
    /// Grew, same tail.
    Appended,
    /// Shorter than the checkpoint.
    Truncated,
    /// Same inode, the bytes before the checkpoint changed.
    Replaced,
    /// The path now names another file (log rotation, an editor writing a new file).
    Rotated,
    /// The file is gone; its segments were dropped.
    Removed,
}

/// One indexed file as the catalog has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub file_id: i64,
    pub source: String,
    pub path: String,
    pub generation: i64,
    pub size: u64,
    pub checkpoint: u64,
    pub lines: u64,
}

pub struct Store {
    root: PathBuf,
    conn: Connection,
    /// Held while this store writes. The OS releases it if the process dies.
    _lock: Option<File>,
    /// The full-text index, opened when first used.
    fts: Option<fts::Fts>,
    /// Files whose documents were replaced since the last full-text commit.
    fts_pending: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stat {
    dev: u64,
    ino: u64,
    size: u64,
    mtime_ns: i64,
}

fn stat(m: &fs::Metadata) -> Stat {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Stat { dev: m.dev(), ino: m.ino(), size: m.size(), mtime_ns: m.mtime() * 1_000_000_000 + m.mtime_nsec() }
    }
    #[cfg(not(unix))]
    {
        let mtime_ns = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos() as i64);
        Stat { dev: 0, ino: 0, size: m.len(), mtime_ns }
    }
}

struct Prev {
    file_id: i64,
    stat: Stat,
    generation: i64,
    parts: i64,
    checkpoint: u64,
    lines: u64,
    tail_hash: Vec<u8>,
    resume: Option<String>,
}

/// What [`Store::sync`] hands the parser.
pub enum Input<'a> {
    /// The file's complete lines, from the start.
    Whole(&'a [u8]),
    /// Complete lines added since the checkpoint, and the state saved there.
    Tail { bytes: &'a [u8], resume: &'a str },
}

/// What the parser gives back: the trajectories read (for a tail, the part read), and the
/// state to go on from next time (None: the next change is read from the start).
pub struct Parsed {
    pub docs: Vec<Doc>,
    pub resume: Option<String>,
}

/// One catalog update: a file's new state and its live segments.
struct Commit<'a> {
    file_id: i64,
    source: &'a str,
    path: &'a str,
    st: Stat,
    generation: i64,
    checkpoint: u64,
    lines: u64,
    hash: Vec<u8>,
    resume: Option<String>,
    /// Every live steps part: (part, path below the root, rows).
    steps: Vec<(i64, String, i64)>,
    traj: (i64, String),
    trajs: &'a [TrajRow],
}

fn tail_hash(bytes: &[u8]) -> Vec<u8> {
    Sha256::digest(&bytes[bytes.len().saturating_sub(TAIL)..]).to_vec()
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS files (
    file_id INTEGER PRIMARY KEY,
    source TEXT NOT NULL,
    path TEXT NOT NULL UNIQUE,
    dev INTEGER NOT NULL,
    ino INTEGER NOT NULL,
    size INTEGER NOT NULL,
    mtime_ns INTEGER NOT NULL,
    checkpoint INTEGER NOT NULL,
    lines INTEGER NOT NULL,
    tail_hash BLOB NOT NULL,
    gen INTEGER NOT NULL,
    parts INTEGER NOT NULL,
    resume TEXT,
    indexed_at INTEGER NOT NULL,
    -- The full-text index has this file's documents as they are now (set when they are
    -- committed there; cleared when the file's rows change).
    fts INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS segments (
    file_id INTEGER NOT NULL,
    gen INTEGER NOT NULL,
    kind TEXT NOT NULL,
    part INTEGER NOT NULL,
    path TEXT NOT NULL,
    rows INTEGER NOT NULL,
    PRIMARY KEY (file_id, kind, part)
);
CREATE TABLE IF NOT EXISTS trajectories (
    traj_id INTEGER PRIMARY KEY,
    file_id INTEGER NOT NULL,
    native_id TEXT NOT NULL,
    parent_traj_id INTEGER,
    harness TEXT NOT NULL,
    title TEXT,
    cwd TEXT,
    started INTEGER,
    ended INTEGER,
    n_turns INTEGER NOT NULL,
    n_tool_calls INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS trajectories_file ON trajectories(file_id);
";

/// What `meta.schema` holds: the schema, and the parser when there is one ("2", "2.p3").
fn version_string(parser: u32) -> String {
    if parser == 0 { SCHEMA_VERSION.to_string() } else { format!("{SCHEMA_VERSION}.p{parser}") }
}

impl Store {
    /// Open for writing. Fails with [`Locked`] when another process writes.
    pub fn open_writer(root: &Path) -> Result<Store> {
        Store::open_writer_for(root, 0)
    }

    /// Open for writing, for rows made by `parser` (a version number the caller bumps when
    /// what it stores for the same file changes). An index of another schema or parser is
    /// thrown away and rebuilt: unchanged files are never read again otherwise.
    pub fn open_writer_for(root: &Path, parser: u32) -> Result<Store> {
        let want = version_string(parser);
        fs::create_dir_all(root).with_context(|| format!("create {}", root.display()))?;
        let lock = File::options().create(true).truncate(false).write(true).open(root.join("index.lock"))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => return Err(Locked.into()),
            Err(fs::TryLockError::Error(e)) => return Err(e.into()),
        }
        let mut conn = Connection::open(root.join("catalog.db"))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let version: Option<String> = conn
            .query_row("SELECT value FROM meta WHERE key = 'schema'", [], |r| r.get::<_, String>(0))
            .optional()
            .unwrap_or(None);
        if version.is_some_and(|v| v != want) {
            // A cache of another shape: start over.
            drop(conn);
            for f in ["catalog.db", "catalog.db-wal", "catalog.db-shm"] {
                let _ = fs::remove_file(root.join(f));
            }
            let _ = fs::remove_dir_all(root.join("segments"));
            let _ = fs::remove_dir_all(root.join("fts"));
            conn = Connection::open(root.join("catalog.db"))?;
            conn.pragma_update(None, "journal_mode", "WAL")?;
            conn.pragma_update(None, "synchronous", "NORMAL")?;
        }
        conn.execute_batch(SCHEMA)?;
        conn.execute("INSERT OR REPLACE INTO meta (key, value) VALUES ('schema', ?1)", params![want])?;
        let mut store = Store { root: root.to_path_buf(), conn, _lock: Some(lock), fts: None, fts_pending: Vec::new() };
        store.fts_mut()?;
        store.collect_garbage()?;
        Ok(store)
    }

    /// Open read-only, next to a writer in another process.
    pub fn open_reader(root: &Path) -> Result<Store> {
        Store::open_reader_for(root, 0)
    }

    pub fn open_reader_for(root: &Path, parser: u32) -> Result<Store> {
        let conn = Connection::open_with_flags(root.join("catalog.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let version: String =
            conn.query_row("SELECT value FROM meta WHERE key = 'schema'", [], |r| r.get::<_, String>(0))?;
        if version != version_string(parser) {
            bail!("the index was written by another version; it is rebuilt when a writer opens it");
        }
        Ok(Store { root: root.to_path_buf(), conn, _lock: None, fts: None, fts_pending: Vec::new() })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn fts_mut(&mut self) -> Result<&mut fts::Fts> {
        if self.fts.is_none() {
            let dir = self.root.join("fts");
            let f = if self._lock.is_some() {
                let (f, fresh) = fts::Fts::open_writer(&dir)?;
                if fresh {
                    // Lost, or of another shape: every file's documents are to be made again.
                    self.conn.execute("UPDATE files SET fts = 0", [])?;
                }
                f
            } else {
                fts::Fts::open_reader(&dir)?
            };
            self.fts = Some(f);
        }
        Ok(self.fts.as_mut().unwrap())
    }

    /// Make a file's full-text documents these. Seen by searches after [`Store::fts_commit`].
    /// Drop a path's full-text documents (a dataset's trajectory that is gone).
    pub fn fts_remove(&mut self, path: &Path) -> Result<()> {
        self.writing()?;
        self.fts_mut()?.remove(&path.to_string_lossy())?;
        Ok(())
    }

    pub fn fts_replace(&mut self, path: &Path, docs: &[fts::FtsDoc]) -> Result<()> {
        self.writing()?;
        let key = path.to_string_lossy().into_owned();
        self.fts_mut()?.replace(&key, docs)?;
        self.fts_pending.push(key);
        Ok(())
    }

    /// Commit the documents replaced so far, and mark their files as done in the catalog.
    /// A file whose documents were never committed (the process stopped first) is not marked,
    /// and is read again the next time it is synced.
    pub fn fts_commit(&mut self) -> Result<()> {
        self.writing()?;
        self.fts_mut()?.commit()?;
        let tx = self.conn.transaction()?;
        for p in self.fts_pending.drain(..) {
            tx.execute("UPDATE files SET fts = 1 WHERE path = ?1", params![p])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Files replaced since the last [`Store::fts_commit`].
    pub fn fts_uncommitted(&self) -> usize {
        self.fts_pending.len()
    }

    /// Whether the full-text index has this file's documents as the file is now indexed.
    pub fn fts_done(&self, path: &Path) -> Result<bool> {
        let v: Option<i64> = self
            .conn
            .query_row("SELECT fts FROM files WHERE path = ?1", params![path.to_string_lossy()], |r| r.get(0))
            .optional()?;
        Ok(v == Some(1))
    }

    /// Events matching `query`, the best `limit` first, and how many matched in all. A reader
    /// sees what writers have committed so far.
    pub fn fts_search(&mut self, query: &str, limit: usize) -> Result<(Vec<fts::FtsHit>, usize)> {
        let reading = self._lock.is_none();
        let f = self.fts_mut()?;
        if reading {
            f.reload()?;
        }
        f.search(query, limit)
    }

    /// Full-text documents of one file.
    pub fn fts_count(&mut self, path: &Path) -> Result<usize> {
        let reading = self._lock.is_none();
        let f = self.fts_mut()?;
        if reading {
            f.reload()?;
        }
        f.count(&path.to_string_lossy())
    }

    fn writing(&self) -> Result<()> {
        if self._lock.is_none() {
            bail!("opened read-only");
        }
        Ok(())
    }

    fn prev(&self, path: &str) -> Result<Option<Prev>> {
        Ok(self
            .conn
            .query_row(
                "SELECT file_id, dev, ino, size, mtime_ns, gen, parts, checkpoint, lines, tail_hash, resume FROM files WHERE path = ?1",
                params![path],
                |r| {
                    Ok(Prev {
                        file_id: r.get(0)?,
                        stat: Stat {
                            dev: r.get::<_, i64>(1)? as u64,
                            ino: r.get::<_, i64>(2)? as u64,
                            size: r.get::<_, i64>(3)? as u64,
                            mtime_ns: r.get(4)?,
                        },
                        generation: r.get(5)?,
                        parts: r.get(6)?,
                        checkpoint: r.get::<_, i64>(7)? as u64,
                        lines: r.get::<_, i64>(8)? as u64,
                        tail_hash: r.get(9)?,
                        resume: r.get(10)?,
                    })
                },
            )
            .optional()?)
    }

    /// Bring one file's segments up to date. `parse` is not called when nothing changed.
    pub fn sync(
        &mut self,
        path: &Path,
        source: &str,
        parse: impl FnOnce(Input<'_>) -> Result<Parsed>,
    ) -> Result<Change> {
        self.writing()?;
        let key = path.to_string_lossy().into_owned();
        let meta = match fs::metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(if self.remove(path)? { Change::Removed } else { Change::Unchanged });
            }
            Err(e) => return Err(e.into()),
        };
        let st = stat(&meta);
        let prev = self.prev(&key)?;
        if prev.as_ref().is_some_and(|p| p.stat == st) {
            return Ok(Change::Unchanged);
        }
        // For a file that may only have grown, read from just before the checkpoint.
        let same_file = prev.as_ref().filter(|p| (p.stat.dev, p.stat.ino) == (st.dev, st.ino));
        let from =
            same_file.filter(|p| st.size >= p.checkpoint).map_or(0, |p| p.checkpoint.saturating_sub(TAIL as u64));
        let mut bytes = read_from(path, from)?;
        let mut from = from as usize;
        let end = |bytes: &[u8], from: usize| bytes.iter().rposition(|&b| b == b'\n').map_or(from, |i| from + i + 1);
        let mut checkpoint = end(&bytes, from);
        let change = match &prev {
            None => Change::New,
            Some(_) if same_file.is_none() => Change::Rotated,
            Some(p) if from + bytes.len() < p.checkpoint as usize => Change::Truncated,
            Some(p) if tail_hash(&bytes[..p.checkpoint as usize - from]) != p.tail_hash => Change::Replaced,
            Some(p) if checkpoint as u64 == p.checkpoint => Change::Unchanged,
            Some(_) => Change::Appended,
        };
        if change == Change::Unchanged {
            // Touched, or a half line grew: remember the new size so the next look is quick.
            self.conn.execute(
                "UPDATE files SET size = ?1, mtime_ns = ?2 WHERE path = ?3",
                params![st.size as i64, st.mtime_ns, key],
            )?;
            return Ok(change);
        }
        if let (Change::Appended, Some(p)) = (change, &prev)
            && let Some(resume) = &p.resume
        {
            let tail = &bytes[p.checkpoint as usize - from..checkpoint - from];
            let parsed = parse(Input::Tail { bytes: tail, resume })?;
            let lines = p.lines + tail.iter().filter(|&&b| b == b'\n').count() as u64;
            let hash = tail_hash(&bytes[..checkpoint - from]);
            self.append(source, &key, p, st, checkpoint as u64, lines, hash, parsed)?;
            return Ok(change);
        }
        if from > 0 {
            bytes = read_from(path, 0)?;
            from = 0;
            checkpoint = end(&bytes, 0);
        }
        let done = &bytes[..checkpoint - from];
        let parsed = parse(Input::Whole(done))?;
        let file_id = match &prev {
            Some(p) => p.file_id,
            None => self.conn.query_row("SELECT coalesce(max(file_id), 0) + 1 FROM files", [], |r| r.get(0))?,
        };
        let generation = prev.as_ref().map_or(1, |p| p.generation + 1);
        let lines = done.iter().filter(|&&b| b == b'\n').count() as u64;
        let steps: Vec<StepRow> = parsed.docs.iter().flat_map(rows::step_rows).collect();
        let trajs = with_tracks(parsed.docs.iter().map(rows::traj_row).collect(), &steps);
        let c = Commit {
            file_id,
            source,
            path: &key,
            st,
            generation,
            checkpoint: checkpoint as u64,
            lines,
            hash: tail_hash(done),
            resume: parsed.resume,
            steps: Vec::new(),
            traj: (0, String::new()),
            trajs: &trajs,
        };
        self.write_generation(c, &steps)?;
        if let Some(p) = prev {
            let _ = fs::remove_dir_all(self.gen_dir(source, file_id, p.generation));
        }
        Ok(change)
    }

    /// Bring a file that cannot be read by lines up to date (a compressed Codex rollout):
    /// any change of size, time or inode reads it again whole. `parse` reads the file itself.
    pub fn sync_file(&mut self, path: &Path, source: &str, parse: impl FnOnce() -> Result<Parsed>) -> Result<Change> {
        self.writing()?;
        let key = path.to_string_lossy().into_owned();
        let meta = match fs::metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(if self.remove(path)? { Change::Removed } else { Change::Unchanged });
            }
            Err(e) => return Err(e.into()),
        };
        let st = stat(&meta);
        let prev = self.prev(&key)?;
        let change = match &prev {
            Some(p) if p.stat == st => return Ok(Change::Unchanged),
            Some(p) if (p.stat.dev, p.stat.ino) != (st.dev, st.ino) => Change::Rotated,
            Some(_) => Change::Replaced,
            None => Change::New,
        };
        let parsed = parse()?;
        let file_id = match &prev {
            Some(p) => p.file_id,
            None => self.conn.query_row("SELECT coalesce(max(file_id), 0) + 1 FROM files", [], |r| r.get(0))?,
        };
        let generation = prev.as_ref().map_or(1, |p| p.generation + 1);
        let steps: Vec<StepRow> = parsed.docs.iter().flat_map(rows::step_rows).collect();
        let trajs = with_tracks(parsed.docs.iter().map(rows::traj_row).collect(), &steps);
        let lines = trajs.iter().map(|t| t.lines as u64).sum();
        let c = Commit {
            file_id,
            source,
            path: &key,
            st,
            generation,
            checkpoint: st.size,
            lines,
            hash: Vec::new(),
            resume: None,
            steps: Vec::new(),
            traj: (0, String::new()),
            trajs: &trajs,
        };
        self.write_generation(c, &steps)?;
        if let Some(p) = prev {
            let _ = fs::remove_dir_all(self.gen_dir(source, file_id, p.generation));
        }
        Ok(change)
    }

    /// Write `steps` as part 0 of a new generation and make it live.
    fn write_generation(&mut self, mut c: Commit<'_>, steps: &[StepRow]) -> Result<()> {
        let dir = self.gen_dir(c.source, c.file_id, c.generation);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        write_parquet(&dir.join("steps-0.parquet"), &StepRow::to_batch(steps))?;
        write_parquet(&dir.join("traj-0.parquet"), &TrajRow::to_batch(c.trajs))?;
        File::open(&dir)?.sync_all()?;
        c.steps = vec![(0, self.rel(&dir.join("steps-0.parquet")), steps.len() as i64)];
        c.traj = (0, self.rel(&dir.join("traj-0.parquet")));
        self.commit(c)
    }

    /// Add the part read from the checkpoint on.
    #[allow(clippy::too_many_arguments)]
    fn append(
        &mut self,
        source: &str,
        path: &str,
        p: &Prev,
        st: Stat,
        checkpoint: u64,
        lines: u64,
        hash: Vec<u8>,
        parsed: Parsed,
    ) -> Result<()> {
        let new_steps: Vec<StepRow> = parsed.docs.iter().flat_map(rows::step_rows).collect();
        let old = self.trajectories(Path::new(path))?;
        let mut trajs: Vec<TrajRow> = old.clone();
        for d in parsed.docs.iter().map(rows::traj_row) {
            match trajs.iter_mut().find(|t| t.traj_id == d.traj_id) {
                Some(t) => *t = rows::merge_traj(t, &d),
                None => trajs.push(d),
            }
        }
        // The small strips from every step of the file, the new part's too.
        let mut all = self.steps(Path::new(path))?;
        all.extend(new_steps.iter().cloned());
        let trajs = with_tracks(trajs, &all);
        let mut c = Commit {
            file_id: p.file_id,
            source,
            path,
            st,
            generation: p.generation,
            checkpoint,
            lines,
            hash,
            resume: parsed.resume,
            steps: Vec::new(),
            traj: (0, String::new()),
            trajs: &trajs,
        };
        if p.parts >= MAX_PARTS {
            // Merge every part into a new generation.
            c.generation = p.generation + 1;
            self.write_generation(c, &all)?;
            let _ = fs::remove_dir_all(self.gen_dir(source, p.file_id, p.generation));
            return Ok(());
        }
        let dir = self.gen_dir(source, p.file_id, p.generation);
        let part = p.parts;
        let (steps_file, traj_file) =
            (dir.join(format!("steps-{part}.parquet")), dir.join(format!("traj-{part}.parquet")));
        write_parquet(&steps_file, &StepRow::to_batch(&new_steps))?;
        write_parquet(&traj_file, &TrajRow::to_batch(&trajs))?;
        File::open(&dir)?.sync_all()?;
        let mut steps: Vec<(i64, String, i64)> = self
            .conn
            .prepare("SELECT part, path, rows FROM segments WHERE file_id = ?1 AND kind = 'steps' ORDER BY part")?
            .query_map(params![p.file_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let old_traj: Option<String> = self
            .conn
            .query_row("SELECT path FROM segments WHERE file_id = ?1 AND kind = 'traj'", params![p.file_id], |r| {
                r.get(0)
            })
            .optional()?;
        steps.push((part, self.rel(&steps_file), new_steps.len() as i64));
        c.steps = steps;
        c.traj = (part, self.rel(&traj_file));
        self.commit(c)?;
        if let Some(old) = old_traj {
            let _ = fs::remove_file(self.root.join(old));
        }
        Ok(())
    }

    fn rel(&self, p: &Path) -> String {
        p.strip_prefix(&self.root).unwrap_or(p).to_string_lossy().into_owned()
    }

    fn gen_dir(&self, source: &str, file_id: i64, generation: i64) -> PathBuf {
        self.root.join("segments").join(source).join(file_id.to_string()).join(format!("g{generation}"))
    }

    /// Make a file's new segments live in one transaction.
    fn commit(&mut self, c: Commit<'_>) -> Result<()> {
        let now =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        let parts = c.steps.iter().map(|s| s.0 + 1).max().unwrap_or(1);
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO files (file_id, source, path, dev, ino, size, mtime_ns, checkpoint, lines, tail_hash, gen, parts, resume, indexed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(file_id) DO UPDATE SET source = ?2, path = ?3, dev = ?4, ino = ?5, size = ?6, mtime_ns = ?7,
               checkpoint = ?8, lines = ?9, tail_hash = ?10, gen = ?11, parts = ?12, resume = ?13, indexed_at = ?14, fts = 0",
            params![
                c.file_id,
                c.source,
                c.path,
                c.st.dev as i64,
                c.st.ino as i64,
                c.st.size as i64,
                c.st.mtime_ns,
                c.checkpoint as i64,
                c.lines as i64,
                c.hash,
                c.generation,
                parts,
                c.resume,
                now
            ],
        )?;
        tx.execute("DELETE FROM segments WHERE file_id = ?1", params![c.file_id])?;
        for (part, path, rows) in &c.steps {
            tx.execute(
                "INSERT INTO segments (file_id, gen, kind, part, path, rows) VALUES (?1, ?2, 'steps', ?3, ?4, ?5)",
                params![c.file_id, c.generation, part, path, rows],
            )?;
        }
        tx.execute(
            "INSERT INTO segments (file_id, gen, kind, part, path, rows) VALUES (?1, ?2, 'traj', ?3, ?4, ?5)",
            params![c.file_id, c.generation, c.traj.0, c.traj.1, c.trajs.len() as i64],
        )?;
        tx.execute("DELETE FROM trajectories WHERE file_id = ?1", params![c.file_id])?;
        for t in c.trajs {
            tx.execute(
                "INSERT OR REPLACE INTO trajectories (traj_id, file_id, native_id, parent_traj_id, harness, title, cwd, started, ended, n_turns, n_tool_calls)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    t.traj_id as i64,
                    c.file_id,
                    t.native_id,
                    t.parent_traj_id.map(|p| p as i64),
                    t.harness,
                    t.title,
                    t.cwd,
                    t.started,
                    t.ended,
                    t.n_turns,
                    t.n_tool_calls
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Drop a file from the index. Returns whether it was there.
    pub fn remove(&mut self, path: &Path) -> Result<bool> {
        self.writing()?;
        let key = path.to_string_lossy().into_owned();
        let found: Option<(i64, String, i64)> = self
            .conn
            .query_row("SELECT file_id, source, gen FROM files WHERE path = ?1", params![key], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        let Some((file_id, source, generation)) = found else { return Ok(false) };
        self.fts_mut()?.remove(&key)?;
        self.fts_commit()?;
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM segments WHERE file_id = ?1", params![file_id])?;
        tx.execute("DELETE FROM trajectories WHERE file_id = ?1", params![file_id])?;
        tx.execute("DELETE FROM files WHERE file_id = ?1", params![file_id])?;
        tx.commit()?;
        let _ = fs::remove_dir_all(self.gen_dir(&source, file_id, generation).parent().unwrap());
        Ok(true)
    }

    /// Drop every file of `source` that is not in `keep` (it was not found this time).
    pub fn prune(&mut self, source: &str, keep: &HashSet<PathBuf>) -> Result<usize> {
        let gone: Vec<String> = self
            .files()?
            .into_iter()
            .filter(|f| f.source == source && !keep.contains(Path::new(&f.path)))
            .map(|f| f.path)
            .collect();
        for p in &gone {
            self.remove(Path::new(p))?;
        }
        Ok(gone.len())
    }

    /// Remove segment directories the catalog does not name (left by a crash).
    fn collect_garbage(&self) -> Result<usize> {
        let live_files: HashSet<PathBuf> = self
            .conn
            .prepare("SELECT path FROM segments")?
            .query_map([], |r| r.get::<_, String>(0))?
            .filter_map(|p| p.ok())
            .map(|p| self.root.join(p))
            .collect();
        let live: HashSet<PathBuf> = live_files.iter().filter_map(|p| p.parent().map(Path::to_path_buf)).collect();
        let mut removed = 0;
        let seg = self.root.join("segments");
        for source in read_dirs(&seg) {
            for file in read_dirs(&source) {
                for generation in read_dirs(&file) {
                    if !live.contains(&generation) {
                        fs::remove_dir_all(&generation)?;
                        removed += 1;
                        continue;
                    }
                    // A part written but not committed, or a replaced traj file not yet deleted.
                    for f in fs::read_dir(&generation)?.flatten().map(|e| e.path()) {
                        if !live_files.contains(&f) {
                            fs::remove_file(&f)?;
                            removed += 1;
                        }
                    }
                }
                let _ = fs::remove_dir(&file); // only if empty
            }
        }
        Ok(removed)
    }

    pub fn files(&self) -> Result<Vec<FileEntry>> {
        let mut st = self
            .conn
            .prepare("SELECT file_id, source, path, gen, size, checkpoint, lines FROM files ORDER BY file_id")?;
        let rows = st.query_map([], |r| {
            Ok(FileEntry {
                file_id: r.get(0)?,
                source: r.get(1)?,
                path: r.get(2)?,
                generation: r.get(3)?,
                size: r.get::<_, i64>(4)? as u64,
                checkpoint: r.get::<_, i64>(5)? as u64,
                lines: r.get::<_, i64>(6)? as u64,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Live segment files of one kind (`steps` or `traj`), as absolute paths.
    pub fn segment_paths(&self, kind: &str) -> Result<Vec<PathBuf>> {
        let mut st = self.conn.prepare("SELECT path FROM segments WHERE kind = ?1 ORDER BY file_id")?;
        let rows = st.query_map(params![kind], |r| r.get::<_, String>(0))?;
        Ok(rows.filter_map(|p| p.ok()).map(|p| self.root.join(p)).collect())
    }

    /// Live segment files of one source file and kind, in part order.
    fn segments_of(&self, path: &Path, kind: &str) -> Result<Vec<PathBuf>> {
        let key = path.to_string_lossy().into_owned();
        let mut st = self.conn.prepare(
            "SELECT s.path FROM segments s JOIN files f USING (file_id) WHERE f.path = ?1 AND s.kind = ?2 ORDER BY s.part",
        )?;
        let rows = st.query_map(params![key, kind], |r| r.get::<_, String>(0))?;
        Ok(rows.filter_map(|p| p.ok()).map(|p| self.root.join(p)).collect())
    }

    /// The stored step rows of one source file, every part in order (empty if not indexed).
    pub fn steps(&self, path: &Path) -> Result<Vec<StepRow>> {
        let mut out = Vec::new();
        for p in self.segments_of(path, "steps")? {
            out.extend(read_parquet(&p, StepRow::from_batch)?);
        }
        Ok(out)
    }

    /// The stored trajectory rows of one source file.
    pub fn trajectories(&self, path: &Path) -> Result<Vec<TrajRow>> {
        let mut out = Vec::new();
        for p in self.segments_of(path, "traj")? {
            out.extend(read_parquet(&p, TrajRow::from_batch)?);
        }
        Ok(out)
    }

    /// Every stored trajectory row.
    pub fn all_trajectories(&self) -> Result<Vec<TrajRow>> {
        let mut out = Vec::new();
        for p in self.segment_paths("traj")? {
            out.extend(read_parquet(&p, TrajRow::from_batch)?);
        }
        Ok(out)
    }

    /// Run a query on the catalog (tests, `tscope stats`).
    pub fn catalog(&self) -> &Connection {
        &self.conn
    }
}

/// Each trajectory's small strip from the file's step rows.
fn with_tracks(trajs: Vec<TrajRow>, steps: &[StepRow]) -> Vec<TrajRow> {
    trajs.into_iter().map(|t| TrajRow { track: Some(track::of(steps, t.traj_id).encode()), ..t }).collect()
}

fn read_from(path: &Path, from: u64) -> io::Result<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = File::open(path)?;
    f.seek(SeekFrom::Start(from))?;
    let mut out = Vec::new();
    f.read_to_end(&mut out)?;
    Ok(out)
}

fn read_dirs(p: &Path) -> Vec<PathBuf> {
    fs::read_dir(p).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default()
}

/// Write rows as a segment file the way the store does (zstd, synced, then renamed into place):
/// for tests and generated corpora.
pub fn write_segment(path: &Path, batch: &arrow::record_batch::RecordBatch) -> Result<()> {
    write_parquet(path, batch)
}

fn write_parquet(path: &Path, batch: &arrow::record_batch::RecordBatch) -> Result<()> {
    let tmp = path.with_extension("parquet.tmp");
    let file = File::create(&tmp)?;
    let props = WriterProperties::builder().set_compression(Compression::ZSTD(ZstdLevel::default())).build();
    let mut w = ArrowWriter::try_new(file, batch.schema(), Some(props))?;
    w.write(batch)?;
    let file = w.into_inner()?;
    file.sync_all()?;
    fs::rename(&tmp, path)?;
    Ok(())
}

fn read_parquet<T>(path: &Path, rows: impl Fn(&arrow::record_batch::RecordBatch) -> Result<Vec<T>>) -> Result<Vec<T>> {
    let reader = ParquetRecordBatchReaderBuilder::try_new(File::open(path)?)?.build()?;
    let mut out = Vec::new();
    for b in reader {
        out.extend(rows(&b?)?);
    }
    Ok(out)
}
