//! Labels (05 M5-4, 02 §3.6, 01 L-1–L-4): what a person marked on a trajectory, a turn or a
//! step, with the codebook that names the marks. Kept in `labels.db` beside the index, not in
//! the catalog: the index is a cache that a schema change rebuilds, labels are work that must
//! survive it. A snapshot in `labels.parquet` lets DuckDB join them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use arrow::array::{ArrayRef, Int64Array, StringArray, UInt32Array};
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
    /// The trajectory's file.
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
CREATE TABLE IF NOT EXISTS labels (path TEXT NOT NULL, seq INTEGER NOT NULL, code TEXT NOT NULL, note TEXT NOT NULL DEFAULT '', at INTEGER NOT NULL,
  UNIQUE (path, seq, code));
CREATE INDEX IF NOT EXISTS labels_path ON labels(path);
";

/// The codebook a new labels file starts with (01 L-1): pass / fail, and the step where it
/// first went wrong upstream.
pub fn default_codebook() -> Vec<Code> {
    [("pass", "通过", "g"), ("fail", "失败", "b"), ("first_fail", "首个失败", "u")]
        .into_iter()
        .map(|(c, n, k)| Code { code: c.into(), name: n.into(), key: k.into() })
        .collect()
}

impl Labels {
    /// Open (or make) `labels.db` in the index folder `dir`.
    pub fn open(dir: &Path) -> Result<Labels> {
        std::fs::create_dir_all(dir)?;
        let conn = Connection::open(dir.join("labels.db"))?;
        conn.pragma_update(None, "journal_mode", "wal")?;
        conn.execute_batch(SCHEMA)?;
        let l = Labels { conn, dir: dir.to_path_buf() };
        if l.codebook()?.is_empty() {
            l.set_codebook(&default_codebook())?;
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
    pub fn toggle(&self, path: &str, seq: Option<u32>, code: &str, at: i64) -> Result<bool> {
        let there: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM labels WHERE path = ?1 AND seq = ?2 AND code = ?3",
                params![path, key(seq), code],
                |r| r.get(0),
            )
            .optional()?;
        if there.is_some() {
            self.conn.execute(
                "DELETE FROM labels WHERE path = ?1 AND seq = ?2 AND code = ?3",
                params![path, key(seq), code],
            )?;
        } else {
            self.add(&Label { path: path.into(), seq, code: code.into(), note: String::new(), at })?;
        }
        self.snapshot()?;
        Ok(there.is_none())
    }

    pub fn add(&self, l: &Label) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO labels (path, seq, code, note, at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![l.path, key(l.seq), l.code, l.note, l.at],
        )?;
        Ok(())
    }

    /// Labels of one trajectory, or of all when `path` is None, oldest first.
    pub fn list(&self, path: Option<&str>) -> Result<Vec<Label>> {
        let sql = "SELECT path, seq, code, note, at FROM labels WHERE ?1 IS NULL OR path = ?1 ORDER BY at, path, seq";
        let mut st = self.conn.prepare(sql)?;
        let rows = st.query_map(params![path], |r| {
            Ok(Label {
                path: r.get(0)?,
                seq: Some(r.get::<_, i64>(1)?).filter(|s| *s >= 0).map(|s| s as u32),
                code: r.get(2)?,
                note: r.get(3)?,
                at: r.get(4)?,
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
        assert!(l.toggle("/s/a.jsonl", Some(7), "fail", 1).unwrap());
        assert!(l.toggle("/s/a.jsonl", None, "pass", 2).unwrap());
        assert!(l.toggle("/s/b.jsonl", Some(3), "first_fail", 3).unwrap());
        // Toggling again takes it off.
        assert!(l.toggle("/s/b.jsonl", Some(4), "fail", 4).unwrap());
        assert!(!l.toggle("/s/b.jsonl", Some(4), "fail", 5).unwrap());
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
