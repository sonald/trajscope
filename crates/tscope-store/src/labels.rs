//! Labels (05 M5-4, 02 §3.6, 01 L-1–L-4): what a person marked on a trajectory, a turn or a
//! step, with the codebook that names the marks. Kept in `labels.db` beside the index, not in
//! the catalog: the index is a cache that a schema change rebuilds, labels are work that must
//! survive it. A snapshot in `labels.parquet` lets DuckDB join them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use arrow::array::{ArrayRef, Int64Array, StringArray, UInt32Array, UInt64Array};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::record_batch::RecordBatch;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Code {
    /// What is stored: `pass`, `fail`, `first_fail`, or the person's own.
    pub code: String,
    /// What is shown: 通过, 失败, 首个失败.
    pub name: String,
    /// The one key that sets it in the reader.
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Label {
    /// The trajectory (02 §3.2 `traj_id`): from the harness and its own id, so the same on
    /// another machine or in another index folder.
    pub traj: u64,
    /// Its file where it was labelled, for people to read; joins go by `traj`.
    pub path: String,
    /// The event it is on: a step (a tool call), a turn's prompt; None for the whole trajectory.
    pub seq: Option<u32>,
    pub code: String,
    #[serde(default)]
    pub note: String,
    /// Milliseconds since the epoch.
    pub at: i64,
}

fn key(seq: Option<u32>) -> i64 {
    seq.map_or(-1, i64::from)
}

pub struct Labels {
    conn: Connection,
    dir: PathBuf,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS codebook (code TEXT PRIMARY KEY, name TEXT NOT NULL, key TEXT NOT NULL UNIQUE, pos INTEGER NOT NULL);
-- seq -1: the whole trajectory (a NULL would never be equal to itself in UNIQUE).
CREATE TABLE IF NOT EXISTS labels (traj INTEGER NOT NULL, path TEXT NOT NULL, seq INTEGER NOT NULL, code TEXT NOT NULL,
  note TEXT NOT NULL DEFAULT '', at INTEGER NOT NULL, UNIQUE (traj, seq, code));
";

/// The code a free-text note is stored under (not in the codebook: it has no key).
pub const NOTE: &str = "note";

/// The codes that, on a whole trajectory, are a person's verdict on it (06 M6-15): they stand
/// over what the evaluation said.
pub const VERDICTS: [&str; 3] = ["pass", "fail", "infra"];

/// The codebook a new labels file starts with (01 L-1): pass / fail, the step where it first
/// went wrong upstream, and 环境问题 (06 M6-15: the environment failed, not the agent).
pub fn default_codebook() -> Vec<Code> {
    [("pass", "通过", "g"), ("fail", "失败", "b"), ("first_fail", "首个失败", "u"), ("infra", "环境问题", "i")]
        .into_iter()
        .map(|(c, n, k)| Code { code: c.into(), name: n.into(), key: k.into() })
        .collect()
}

impl Labels {
    /// Whether `dir` has a labels file yet.
    pub fn exists(dir: &Path) -> bool {
        dir.join("labels.db").is_file()
    }

    /// Open `labels.db` in `dir` to read; when there is none, an empty one in memory with the
    /// default codebook (nothing is written to `dir`).
    pub fn read(dir: &Path) -> Result<Labels> {
        if Labels::exists(dir) {
            return Labels::open(dir);
        }
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        let l = Labels { conn, dir: dir.to_path_buf() };
        l.set_codebook(&default_codebook())?;
        Ok(l)
    }

    /// Open (or make) `labels.db` in the index folder `dir`.
    pub fn open(dir: &Path) -> Result<Labels> {
        std::fs::create_dir_all(dir)?;
        let conn = Connection::open(dir.join("labels.db"))?;
        conn.pragma_update(None, "journal_mode", "wal")?;
        conn.execute_batch(SCHEMA)?;
        let l = Labels { conn, dir: dir.to_path_buf() };
        if l.codebook()?.is_empty() {
            l.set_codebook(&default_codebook())?;
        } else {
            // A file from before a default code was added gets it, unless its key is taken.
            let have = l.codebook()?;
            for c in default_codebook() {
                let up = c.key.to_uppercase();
                if !have.iter().any(|h| h.code == c.code || h.key == c.key || h.key == up) {
                    l.conn.execute(
                        "INSERT OR IGNORE INTO codebook (code, name, key, pos) \
                         VALUES (?1, ?2, ?3, (SELECT coalesce(max(pos), -1) + 1 FROM codebook))",
                        params![c.code, c.name, c.key],
                    )?;
                }
            }
        }
        Ok(l)
    }

    pub fn codebook(&self) -> Result<Vec<Code>> {
        let mut st = self.conn.prepare("SELECT code, name, key FROM codebook ORDER BY pos")?;
        let rows = st.query_map([], |r| Ok(Code { code: r.get(0)?, name: r.get(1)?, key: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_codebook(&self, codes: &[Code]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM codebook", [])?;
        for (i, c) in codes.iter().enumerate() {
            tx.execute(
                "INSERT INTO codebook (code, name, key, pos) VALUES (?1, ?2, ?3, ?4)",
                params![c.code, c.name, c.key, i as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Mark, or take the mark off if it is there. True when it is now on.
    pub fn toggle(&self, traj: u64, path: &str, seq: Option<u32>, code: &str, at: i64) -> Result<bool> {
        let there: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM labels WHERE traj = ?1 AND seq = ?2 AND code = ?3",
                params![traj as i64, key(seq), code],
                |r| r.get(0),
            )
            .optional()?;
        if there.is_some() {
            self.conn.execute(
                "DELETE FROM labels WHERE traj = ?1 AND seq = ?2 AND code = ?3",
                params![traj as i64, key(seq), code],
            )?;
        } else {
            self.add(&Label { traj, path: path.into(), seq, code: code.into(), note: String::new(), at })?;
        }
        self.snapshot()?;
        Ok(there.is_none())
    }

    /// A free-text note (code [`NOTE`]) on an event or the whole trajectory; empty text takes it off.
    pub fn set_note(&self, traj: u64, path: &str, seq: Option<u32>, text: &str, at: i64) -> Result<()> {
        let text = text.trim();
        if text.is_empty() {
            self.conn.execute(
                "DELETE FROM labels WHERE traj = ?1 AND seq = ?2 AND code = ?3",
                params![traj as i64, key(seq), NOTE],
            )?;
        } else {
            self.add(&Label { traj, path: path.into(), seq, code: NOTE.into(), note: text.into(), at })?;
        }
        self.snapshot()
    }

    /// The note on an event (or on the whole trajectory), if there is one.
    pub fn note(&self, traj: u64, seq: Option<u32>) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT note FROM labels WHERE traj = ?1 AND seq = ?2 AND code = ?3",
                params![traj as i64, key(seq), NOTE],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Take these labels off (a note with them), as an undo does.
    pub fn remove(&self, labels: &[Label]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for l in labels {
            tx.execute(
                "DELETE FROM labels WHERE traj = ?1 AND seq = ?2 AND code = ?3",
                params![l.traj as i64, key(l.seq), l.code],
            )?;
        }
        tx.commit()?;
        self.snapshot()
    }

    pub fn add(&self, l: &Label) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO labels (traj, path, seq, code, note, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![l.traj as i64, l.path, key(l.seq), l.code, l.note, l.at],
        )?;
        Ok(())
    }

    /// Labels of one trajectory, or of all when `traj` is None, oldest first.
    pub fn list(&self, traj: Option<u64>) -> Result<Vec<Label>> {
        let sql = "SELECT traj, path, seq, code, note, at FROM labels WHERE ?1 IS NULL OR traj = ?1 ORDER BY at, traj, seq, code";
        let mut st = self.conn.prepare(sql)?;
        let rows = st.query_map(params![traj.map(|t| t as i64)], |r| {
            Ok(Label {
                traj: r.get::<_, i64>(0)? as u64,
                path: r.get(1)?,
                seq: Some(r.get::<_, i64>(2)?).filter(|s| *s >= 0).map(|s| s as u32),
                code: r.get(3)?,
                note: r.get(4)?,
                at: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Everything as JSON Lines: the codebook first (`{"codebook": […]}`), then one label a line.
    pub fn export(&self) -> Result<String> {
        let mut out = serde_json::json!({"codebook": self.codebook()?}).to_string() + "\n";
        for l in self.list(None)? {
            out += &(serde_json::to_string(&l)? + "\n");
        }
        Ok(out)
    }

    /// Read what [`Labels::export`] wrote: the codebook replaces this one, labels are added
    /// (one already here is kept once).
    pub fn import(&self, text: &str) -> Result<usize> {
        let mut n = 0;
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let v: serde_json::Value = serde_json::from_str(line)?;
            if let Some(cb) = v.get("codebook") {
                self.set_codebook(&serde_json::from_value::<Vec<Code>>(cb.clone())?)?;
            } else {
                self.add(&serde_json::from_value(v)?)?;
                n += 1;
            }
        }
        self.snapshot()?;
        Ok(n)
    }

    /// Where DuckDB reads them from.
    pub fn snapshot_path(dir: &Path) -> PathBuf {
        dir.join("labels.parquet")
    }

    /// Write `labels.parquet` again from the database.
    pub fn snapshot(&self) -> Result<()> {
        let all = self.list(None)?;
        let schema = Arc::new(label_schema());
        let cols: Vec<ArrayRef> = vec![
            Arc::new(UInt64Array::from(all.iter().map(|l| l.traj).collect::<Vec<_>>())),
            Arc::new(StringArray::from(all.iter().map(|l| l.path.as_str()).collect::<Vec<_>>())),
            Arc::new(UInt32Array::from(all.iter().map(|l| l.seq).collect::<Vec<_>>())),
            Arc::new(StringArray::from(all.iter().map(|l| l.code.as_str()).collect::<Vec<_>>())),
            Arc::new(StringArray::from(all.iter().map(|l| l.note.as_str()).collect::<Vec<_>>())),
            Arc::new(Int64Array::from(all.iter().map(|l| l.at).collect::<Vec<_>>())),
        ];
        crate::write_segment(&Self::snapshot_path(&self.dir), &RecordBatch::try_new(schema, cols)?)
    }
}

/// The columns of `labels.parquet`.
pub fn label_schema() -> Schema {
    Schema::new(vec![
        Field::new("traj_id", DataType::UInt64, false),
        Field::new("path", DataType::Utf8, false),
        Field::new("seq", DataType::UInt32, true),
        Field::new("code", DataType::Utf8, false),
        Field::new("note", DataType::Utf8, false),
        Field::new("at", DataType::Int64, false),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_export_import_round_trip() {
        let a = tempfile::tempdir().unwrap();
        let l = Labels::open(a.path()).unwrap();
        assert_eq!(l.codebook().unwrap(), default_codebook());
        assert!(l.toggle(1, "/s/a.jsonl", Some(7), "fail", 1).unwrap());
        assert!(l.toggle(1, "/s/a.jsonl", None, "pass", 2).unwrap());
        assert!(l.toggle(2, "/s/b.jsonl", Some(3), "first_fail", 3).unwrap());
        // Toggling again takes it off.
        assert!(l.toggle(2, "/s/b.jsonl", Some(4), "fail", 4).unwrap());
        assert!(!l.toggle(2, "/s/b.jsonl", Some(4), "fail", 5).unwrap());
        let mut own = default_codebook();
        own.push(Code { code: "flaky".into(), name: "不稳定".into(), key: "f".into() });
        l.set_codebook(&own).unwrap();
        let text = l.export().unwrap();
        // Into a new place: the same codebook and labels.
        let b = tempfile::tempdir().unwrap();
        let m = Labels::open(b.path()).unwrap();
        assert_eq!(m.import(&text).unwrap(), 3);
        assert_eq!(m.codebook().unwrap(), own);
        assert_eq!(m.list(None).unwrap(), l.list(None).unwrap());
        assert_eq!(m.export().unwrap(), text);
        // Importing twice keeps one of each.
        m.import(&text).unwrap();
        assert_eq!(m.list(None).unwrap().len(), 3);
        assert!(Labels::snapshot_path(b.path()).is_file());
    }
}
