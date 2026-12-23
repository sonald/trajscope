//! Judge columns (05 M5-7, 01 LLM-6): a yes-or-no question put to many trajectories by a model,
//! and its answers. Kept in `judges.db` beside the index, like labels, and keyed by `traj_id`:
//! answers cost money, a rebuilt index must not lose them.
//!
//! Queries see the answers through `judged.parquet`, and only those a passed calibration vouches
//! for: same judge, same model, same prompt version. A column that has not passed, or answers by
//! another model, are not in the snapshot, so no statistic can be made from them. Nor is 没判定
//! (no answer): it is not "否".

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Result, bail};
use arrow::array::{ArrayRef, Int64Array, StringArray, UInt64Array};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::record_batch::RecordBatch;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Judge {
    /// Short, for queries: `改测试`.
    pub name: String,
    pub question: String,
    /// The whole-trajectory label codes that mean "是" and "否" to people: the calibration set.
    pub yes_code: String,
    pub no_code: String,
    pub at: i64,
    /// The last calibration, when there is one.
    #[serde(default)]
    pub calibration: Option<Calibrated>,
}

/// What a calibration was for and how it went; `detail` is its whole result (JSON).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Calibrated {
    pub model: String,
    pub prompt_version: String,
    pub passed: bool,
    pub detail: String,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    pub judge: String,
    pub traj: u64,
    pub path: String,
    /// `yes`, `no`, `unsure`, `undecided`.
    pub verdict: String,
    /// The events it rests on.
    #[serde(default)]
    pub seqs: Vec<u32>,
    #[serde(default)]
    pub why: String,
    pub model: String,
    pub prompt_version: String,
    #[serde(default)]
    pub cost: Option<f64>,
    pub at: i64,
}

pub struct Judges {
    conn: Connection,
    dir: PathBuf,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS judges (name TEXT PRIMARY KEY, question TEXT NOT NULL, yes_code TEXT NOT NULL,
  no_code TEXT NOT NULL, at INTEGER NOT NULL, cal_model TEXT, cal_version TEXT, cal_passed INTEGER, cal_detail TEXT, cal_at INTEGER);
CREATE TABLE IF NOT EXISTS verdicts (judge TEXT NOT NULL, traj INTEGER NOT NULL, path TEXT NOT NULL, verdict TEXT NOT NULL,
  seqs TEXT NOT NULL, why TEXT NOT NULL, model TEXT NOT NULL, version TEXT NOT NULL, cost REAL, at INTEGER NOT NULL,
  UNIQUE (judge, traj, model, version));
";

fn seqs_text(s: &[u32]) -> String {
    s.iter().map(u32::to_string).collect::<Vec<_>>().join(",")
}

fn seqs_of(s: &str) -> Vec<u32> {
    s.split(',').filter_map(|x| x.parse().ok()).collect()
}

impl Judges {
    pub fn exists(dir: &Path) -> bool {
        dir.join("judges.db").is_file()
    }

    /// Open `judges.db` in `dir` to read; when there is none, an empty one in memory.
    pub fn read(dir: &Path) -> Result<Judges> {
        if Judges::exists(dir) {
            return Judges::open(dir);
        }
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Judges { conn, dir: dir.to_path_buf() })
    }

    /// Open (or make) `judges.db` in the index folder `dir`.
    pub fn open(dir: &Path) -> Result<Judges> {
        std::fs::create_dir_all(dir)?;
        let conn = Connection::open(dir.join("judges.db"))?;
        conn.pragma_update(None, "journal_mode", "wal")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Judges { conn, dir: dir.to_path_buf() })
    }

    /// A new judge. Its question cannot change afterwards: answers to another question are
    /// another judge's.
    pub fn add(&self, j: &Judge) -> Result<()> {
        if self.get(&j.name)?.is_some() {
            bail!("已经有叫 {} 的判定列", j.name);
        }
        self.conn.execute(
            "INSERT INTO judges (name, question, yes_code, no_code, at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![j.name, j.question, j.yes_code, j.no_code, j.at],
        )?;
        Ok(())
    }

    pub fn get(&self, name: &str) -> Result<Option<Judge>> {
        Ok(self.list()?.into_iter().find(|j| j.name == name))
    }

    /// Oldest first.
    pub fn list(&self) -> Result<Vec<Judge>> {
        let mut st = self.conn.prepare(
            "SELECT name, question, yes_code, no_code, at, cal_model, cal_version, cal_passed, cal_detail, cal_at FROM judges ORDER BY at, name",
        )?;
        let rows = st.query_map([], |r| {
            let cal = match r.get::<_, Option<String>>(5)? {
                Some(model) => Some(Calibrated {
                    model,
                    prompt_version: r.get(6)?,
                    passed: r.get::<_, i64>(7)? != 0,
                    detail: r.get(8)?,
                    at: r.get(9)?,
                }),
                None => None,
            };
            Ok(Judge {
                name: r.get(0)?,
                question: r.get(1)?,
                yes_code: r.get(2)?,
                no_code: r.get(3)?,
                at: r.get(4)?,
                calibration: cal,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The judge and all its answers.
    pub fn remove(&self, name: &str) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        let n = tx.execute("DELETE FROM judges WHERE name = ?1", [name])?;
        tx.execute("DELETE FROM verdicts WHERE judge = ?1", [name])?;
        tx.commit()?;
        self.snapshot()?;
        Ok(n > 0)
    }

    /// A new question: the calibration and the answers were for the old one, so they go (the
    /// snapshot follows). How many answers went.
    pub fn set_question(&self, name: &str, question: &str) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let n = tx.execute(
            "UPDATE judges SET question = ?2, cal_model = NULL, cal_version = NULL, cal_passed = NULL, cal_detail = NULL,
               cal_at = NULL WHERE name = ?1",
            params![name, question],
        )?;
        if n == 0 {
            bail!("没有叫 {name} 的判定列");
        }
        let gone = tx.execute("DELETE FROM verdicts WHERE judge = ?1", [name])?;
        tx.commit()?;
        self.snapshot()?;
        Ok(gone)
    }

    /// Keep a calibration's outcome; the snapshot follows it.
    pub fn set_calibration(&self, name: &str, c: &Calibrated) -> Result<()> {
        let n = self.conn.execute(
            "UPDATE judges SET cal_model = ?2, cal_version = ?3, cal_passed = ?4, cal_detail = ?5, cal_at = ?6 WHERE name = ?1",
            params![name, c.model, c.prompt_version, c.passed as i64, c.detail, c.at],
        )?;
        if n == 0 {
            bail!("没有叫 {name} 的判定列");
        }
        self.snapshot()
    }

    /// Keep one answer (one for a trajectory, model and prompt version: the last wins). Call
    /// [`Judges::snapshot`] after a batch.
    pub fn put(&self, v: &Verdict) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO verdicts (judge, traj, path, verdict, seqs, why, model, version, cost, at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                v.judge,
                v.traj as i64,
                v.path,
                v.verdict,
                seqs_text(&v.seqs),
                v.why,
                v.model,
                v.prompt_version,
                v.cost,
                v.at
            ],
        )?;
        Ok(())
    }

    /// The answer kept for one trajectory, if any.
    pub fn verdict(&self, judge: &str, traj: u64, model: &str, version: &str) -> Result<Option<Verdict>> {
        Ok(self
            .conn
            .query_row(
                &format!("{SELECT} WHERE judge = ?1 AND traj = ?2 AND model = ?3 AND version = ?4"),
                params![judge, traj as i64, model, version],
                row,
            )
            .optional()?)
    }

    /// A judge's answers, all models, by trajectory.
    pub fn verdicts(&self, judge: &str) -> Result<Vec<Verdict>> {
        let mut st = self.conn.prepare(&format!("{SELECT} WHERE judge = ?1 ORDER BY traj, model, version"))?;
        let rows = st.query_map([judge], row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The answers queries may use: a passed calibration with the same model and prompt
    /// version vouches for them, and they are answers (not 没判定).
    pub fn vouched(&self) -> Result<Vec<Verdict>> {
        let sql = format!(
            "{SELECT} WHERE verdict != 'undecided' AND EXISTS (SELECT 1 FROM judges j WHERE j.name = verdicts.judge
               AND j.cal_passed = 1 AND j.cal_model = verdicts.model AND j.cal_version = verdicts.version)
             ORDER BY judge, traj"
        );
        let mut st = self.conn.prepare(&sql)?;
        let rows = st.query_map([], row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn snapshot_path(dir: &Path) -> PathBuf {
        dir.join("judged.parquet")
    }

    /// Write `judged.parquet` again: the vouched answers only.
    pub fn snapshot(&self) -> Result<()> {
        let all = self.vouched()?;
        let seqs: Vec<String> = all.iter().map(|v| seqs_text(&v.seqs)).collect();
        let cols: Vec<ArrayRef> = vec![
            Arc::new(UInt64Array::from(all.iter().map(|v| v.traj).collect::<Vec<_>>())),
            Arc::new(StringArray::from(all.iter().map(|v| v.judge.as_str()).collect::<Vec<_>>())),
            Arc::new(StringArray::from(all.iter().map(|v| v.verdict.as_str()).collect::<Vec<_>>())),
            Arc::new(StringArray::from(seqs.iter().map(String::as_str).collect::<Vec<_>>())),
            Arc::new(StringArray::from(all.iter().map(|v| v.why.as_str()).collect::<Vec<_>>())),
            Arc::new(StringArray::from(all.iter().map(|v| v.model.as_str()).collect::<Vec<_>>())),
            Arc::new(Int64Array::from(all.iter().map(|v| v.at).collect::<Vec<_>>())),
        ];
        crate::write_segment(&Self::snapshot_path(&self.dir), &RecordBatch::try_new(Arc::new(judged_schema()), cols)?)
    }
}

const SELECT: &str = "SELECT judge, traj, path, verdict, seqs, why, model, version, cost, at FROM verdicts";

fn row(r: &rusqlite::Row) -> rusqlite::Result<Verdict> {
    Ok(Verdict {
        judge: r.get(0)?,
        traj: r.get::<_, i64>(1)? as u64,
        path: r.get(2)?,
        verdict: r.get(3)?,
        seqs: seqs_of(&r.get::<_, String>(4)?),
        why: r.get(5)?,
        model: r.get(6)?,
        prompt_version: r.get(7)?,
        cost: r.get(8)?,
        at: r.get(9)?,
    })
}

/// The columns of `judged.parquet` (the `judged` view).
pub fn judged_schema() -> Schema {
    Schema::new(vec![
        Field::new("traj_id", DataType::UInt64, false),
        Field::new("judge", DataType::Utf8, false),
        Field::new("verdict", DataType::Utf8, false),
        Field::new("seqs", DataType::Utf8, false),
        Field::new("why", DataType::Utf8, false),
        Field::new("model", DataType::Utf8, false),
        Field::new("at", DataType::Int64, false),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(judge: &str, traj: u64, verdict: &str, model: &str) -> Verdict {
        Verdict {
            judge: judge.into(),
            traj,
            path: format!("/s/{traj}.jsonl"),
            verdict: verdict.into(),
            seqs: vec![3, 7],
            why: "第 7 步".into(),
            model: model.into(),
            prompt_version: "judge-1".into(),
            cost: Some(0.01),
            at: 1,
        }
    }

    fn cal(model: &str, passed: bool) -> Calibrated {
        Calibrated { model: model.into(), prompt_version: "judge-1".into(), passed, detail: "{}".into(), at: 2 }
    }

    #[test]
    fn only_vouched_answers_are_queryable() {
        let d = tempfile::tempdir().unwrap();
        let j = Judges::open(d.path()).unwrap();
        let judge = Judge {
            name: "改测试".into(),
            question: "改了测试吗？".into(),
            yes_code: "a".into(),
            no_code: "b".into(),
            at: 1,
            calibration: None,
        };
        j.add(&judge).unwrap();
        assert!(j.add(&judge).is_err(), "a question cannot be replaced under the same name");
        for (t, verdict) in [(1, "yes"), (2, "no"), (3, "unsure"), (4, "undecided")] {
            j.put(&v("改测试", t, verdict, "m1")).unwrap();
        }
        j.put(&v("改测试", 5, "yes", "m2")).unwrap();
        j.snapshot().unwrap();
        // Not calibrated: nothing.
        assert!(j.vouched().unwrap().is_empty());
        // Calibrated and failed: nothing.
        j.set_calibration("改测试", &cal("m1", false)).unwrap();
        assert!(j.vouched().unwrap().is_empty());
        // Passed for m1: m1's answers, not 没判定, not m2's.
        j.set_calibration("改测试", &cal("m1", true)).unwrap();
        let got: Vec<_> = j.vouched().unwrap().iter().map(|v| (v.traj, v.verdict.clone())).collect();
        assert_eq!(got, [(1, "yes".to_string()), (2, "no".into()), (3, "unsure".into())]);
        assert_eq!(j.verdict("改测试", 1, "m1", "judge-1").unwrap().unwrap().seqs, [3, 7]);
        assert_eq!(j.get("改测试").unwrap().unwrap().calibration, Some(cal("m1", true)));
        assert!(Judges::snapshot_path(d.path()).is_file());
        // Kept over reopening; removing takes the answers too.
        let j = Judges::open(d.path()).unwrap();
        assert_eq!(j.verdicts("改测试").unwrap().len(), 5);
        assert!(j.remove("改测试").unwrap());
        assert!(j.verdicts("改测试").unwrap().is_empty() && j.list().unwrap().is_empty());
    }
}
