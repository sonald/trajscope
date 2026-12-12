//! The index (02 §5): a SQLite catalog and immutable Parquet segments, one pair per source
//! file.
//!
//! ```text
//! <root>/catalog.db                                   files, segments, trajectories (WAL)
//! <root>/index.lock                                   held by the one process that writes
//! <root>/segments/<source>/<file_id>/g<generation>/traj.parquet
//! <root>/segments/<source>/<file_id>/g<generation>/steps.parquet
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
//! whose tail changed, or that is a different inode, is read again from the start. For now an
//! append is read from the start too; delta segments are M2-2. `resume` is kept for that.

pub mod rows;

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
pub const SCHEMA_VERSION: i64 = 1;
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
    checkpoint: u64,
    tail_hash: Vec<u8>,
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
    resume TEXT,
    indexed_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS segments (
    file_id INTEGER NOT NULL,
    gen INTEGER NOT NULL,
    kind TEXT NOT NULL,
    path TEXT NOT NULL,
    rows INTEGER NOT NULL,
    PRIMARY KEY (file_id, kind)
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

impl Store {
    /// Open for writing. Fails with [`Locked`] when another process writes.
    pub fn open_writer(root: &Path) -> Result<Store> {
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
        let version: Option<i64> = conn
            .query_row("SELECT value FROM meta WHERE key = 'schema'", [], |r| r.get::<_, String>(0))
            .optional()
            .unwrap_or(None)
            .and_then(|v| v.parse().ok());
        if version.is_some_and(|v| v != SCHEMA_VERSION) {
            // A cache of another shape: start over.
            drop(conn);
            for f in ["catalog.db", "catalog.db-wal", "catalog.db-shm"] {
                let _ = fs::remove_file(root.join(f));
            }
            let _ = fs::remove_dir_all(root.join("segments"));
            conn = Connection::open(root.join("catalog.db"))?;
            conn.pragma_update(None, "journal_mode", "WAL")?;
            conn.pragma_update(None, "synchronous", "NORMAL")?;
        }
        conn.execute_batch(SCHEMA)?;
        conn.execute(
            "INSERT OR REPLACE INTO meta (key, value) VALUES ('schema', ?1)",
            params![SCHEMA_VERSION.to_string()],
        )?;
        let store = Store { root: root.to_path_buf(), conn, _lock: Some(lock) };
        store.collect_garbage()?;
        Ok(store)
    }

    /// Open read-only, next to a writer in another process.
    pub fn open_reader(root: &Path) -> Result<Store> {
        let conn = Connection::open_with_flags(root.join("catalog.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let version: i64 =
            conn.query_row("SELECT value FROM meta WHERE key = 'schema'", [], |r| r.get::<_, String>(0))?.parse()?;
        if version != SCHEMA_VERSION {
            bail!("the index was written by another version; it is rebuilt when a writer opens it");
        }
        Ok(Store { root: root.to_path_buf(), conn, _lock: None })
    }

    pub fn root(&self) -> &Path {
        &self.root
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
                "SELECT file_id, dev, ino, size, mtime_ns, gen, checkpoint, tail_hash FROM files WHERE path = ?1",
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
                        checkpoint: r.get::<_, i64>(6)? as u64,
                        tail_hash: r.get(7)?,
                    })
                },
            )
            .optional()?)
    }

    /// Bring one file's segments up to date. `parse` gets the file's complete lines and
    /// returns its trajectories (with their reader numbering); it is not called when nothing
    /// changed.
    pub fn sync(&mut self, path: &Path, source: &str, parse: impl FnOnce(&[u8]) -> Vec<Doc>) -> Result<Change> {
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
        let bytes = fs::read(path)?;
        let checkpoint = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        let done = &bytes[..checkpoint];
        let change = match &prev {
            None => Change::New,
            Some(p) if (p.stat.dev, p.stat.ino) != (st.dev, st.ino) => Change::Rotated,
            Some(p) if (bytes.len() as u64) < p.checkpoint => Change::Truncated,
            Some(p) if tail_hash(&bytes[..p.checkpoint as usize]) != p.tail_hash => Change::Replaced,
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
        let file_id = match &prev {
            Some(p) => p.file_id,
            None => self.conn.query_row("SELECT coalesce(max(file_id), 0) + 1 FROM files", [], |r| r.get(0))?,
        };
        let generation = prev.as_ref().map_or(1, |p| p.generation + 1);
        let lines = done.iter().filter(|&&b| b == b'\n').count() as u64;
        let docs = parse(done);
        self.commit(file_id, source, &key, st, generation, checkpoint as u64, lines, tail_hash(done), &docs)?;
        if let Some(p) = prev {
            let _ = fs::remove_dir_all(self.gen_dir(source, file_id, p.generation));
        }
        Ok(change)
    }

    fn gen_dir(&self, source: &str, file_id: i64, generation: i64) -> PathBuf {
        self.root.join("segments").join(source).join(file_id.to_string()).join(format!("g{generation}"))
    }

    #[allow(clippy::too_many_arguments)]
    fn commit(
        &mut self,
        file_id: i64,
        source: &str,
        path: &str,
        st: Stat,
        generation: i64,
        checkpoint: u64,
        lines: u64,
        hash: Vec<u8>,
        docs: &[Doc],
    ) -> Result<()> {
        let dir = self.gen_dir(source, file_id, generation);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        let steps: Vec<StepRow> = docs.iter().flat_map(rows::step_rows).collect();
        let trajs: Vec<TrajRow> = docs.iter().map(rows::traj_row).collect();
        write_parquet(&dir.join("steps.parquet"), &StepRow::to_batch(&steps))?;
        write_parquet(&dir.join("traj.parquet"), &TrajRow::to_batch(&trajs))?;
        File::open(&dir)?.sync_all()?;
        let rel = |name: &str| {
            dir.join(name).strip_prefix(&self.root).unwrap_or(Path::new(name)).to_string_lossy().into_owned()
        };
        let (steps_path, traj_path) = (rel("steps.parquet"), rel("traj.parquet"));
        let now =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO files (file_id, source, path, dev, ino, size, mtime_ns, checkpoint, lines, tail_hash, gen, resume, indexed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, NULL, ?12)
             ON CONFLICT(file_id) DO UPDATE SET source = ?2, path = ?3, dev = ?4, ino = ?5, size = ?6, mtime_ns = ?7,
               checkpoint = ?8, lines = ?9, tail_hash = ?10, gen = ?11, resume = NULL, indexed_at = ?12",
            params![
                file_id,
                source,
                path,
                st.dev as i64,
                st.ino as i64,
                st.size as i64,
                st.mtime_ns,
                checkpoint as i64,
                lines as i64,
                hash,
                generation,
                now
            ],
        )?;
        tx.execute("DELETE FROM segments WHERE file_id = ?1", params![file_id])?;
        tx.execute(
            "INSERT INTO segments (file_id, gen, kind, path, rows) VALUES (?1, ?2, 'steps', ?3, ?4), (?1, ?2, 'traj', ?5, ?6)",
            params![file_id, generation, steps_path, steps.len() as i64, traj_path, trajs.len() as i64],
        )?;
        tx.execute("DELETE FROM trajectories WHERE file_id = ?1", params![file_id])?;
        for t in &trajs {
            tx.execute(
                "INSERT OR REPLACE INTO trajectories (traj_id, file_id, native_id, parent_traj_id, harness, title, cwd, started, ended, n_turns, n_tool_calls)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    t.traj_id as i64,
                    file_id,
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
        let live: HashSet<PathBuf> = self
            .conn
            .prepare("SELECT path FROM segments")?
            .query_map([], |r| r.get::<_, String>(0))?
            .filter_map(|p| p.ok())
            .filter_map(|p| self.root.join(p).parent().map(Path::to_path_buf))
            .collect();
        let mut removed = 0;
        let seg = self.root.join("segments");
        for source in read_dirs(&seg) {
            for file in read_dirs(&source) {
                for generation in read_dirs(&file) {
                    if !live.contains(&generation) {
                        fs::remove_dir_all(&generation)?;
                        removed += 1;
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

    fn segment(&self, path: &Path, kind: &str) -> Result<Option<PathBuf>> {
        let key = path.to_string_lossy().into_owned();
        let p: Option<String> = self
            .conn
            .query_row(
                "SELECT s.path FROM segments s JOIN files f USING (file_id) WHERE f.path = ?1 AND s.kind = ?2",
                params![key, kind],
                |r| r.get(0),
            )
            .optional()?;
        Ok(p.map(|p| self.root.join(p)))
    }

    /// The stored step rows of one source file (empty if it is not indexed).
    pub fn steps(&self, path: &Path) -> Result<Vec<StepRow>> {
        match self.segment(path, "steps")? {
            Some(p) => read_parquet(&p, StepRow::from_batch),
            None => Ok(Vec::new()),
        }
    }

    /// The stored trajectory rows of one source file.
    pub fn trajectories(&self, path: &Path) -> Result<Vec<TrajRow>> {
        match self.segment(path, "traj")? {
            Some(p) => read_parquet(&p, TrajRow::from_batch),
            None => Ok(Vec::new()),
        }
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

fn read_dirs(p: &Path) -> Vec<PathBuf> {
    fs::read_dir(p).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default()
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
