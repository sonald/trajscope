//! SQL over the index (05 M2-11, 02 §6): an in-memory DuckDB with views over the live Parquet
//! segments the catalog lists. Nothing is copied; each query reads the segments.
//!
//! Views:
//! - `trajectories`: one row per session file (`traj.parquet`);
//! - `steps`: one row per event (`steps.parquet`); a tool result's status is on its own row,
//!   which points at its call with `pair_seq`;
//! - `tool_calls`: each call with its result's status beside it;
//! - `turns`: per turn of each file (turn 0, before the first prompt, is left out);
//! - `labels`: what people marked (05 M5-4), from the index's `labels.parquet`: `traj_id`, `path`, `seq`
//!   (NULL: the whole trajectory), `code`, `note`, `at`.
//! - `outcomes` (06 M6-15): per trajectory, what the evaluation said (`raw_outcome`: pass,
//!   fail or NULL) and what counts (`outcome`: pass, fail, infra or NULL), `outcome_by` (human,
//!   mapping or eval), `overridden` (a person's verdict differs from the evaluation's), and
//!   `reason` (the person's note on the whole trajectory, or the ending the mapping counts as
//!   the environment's). A person's latest pass / fail / infra label on the whole trajectory
//!   stands; else an ending the mapping lists, unless the sample passed; else the evaluation.
//!
//! DuckDB never reaches the network: parquet is built in and extensions are not installed or
//! loaded on demand.

pub mod tql;

pub use duckdb;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context, Result};
use arrow::datatypes::{DataType, Schema};
use duckdb::Connection;
use duckdb::types::ValueRef;
use tscope_store::{StepRow, Store, TrajRow};

pub struct Query {
    db: Connection,
    results: AtomicUsize,
}

/// A query's result kept in DuckDB (02 §6.1): read it a window at a time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handle {
    table: String,
    pub rows: usize,
    pub columns: Vec<String>,
}

/// A query's result as text, for printing.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub columns: Vec<String>,
    /// None for SQL NULL.
    pub rows: Vec<Vec<Option<String>>>,
}

const TOOL_CALLS: &str = "CREATE VIEW tool_calls AS
SELECT c.traj_id, c.seq, c.turn, c.step, c.ts, c.tool_name, c.tool_cat, c.call_id, c.path,
       r.seq AS result_seq, r.is_error, r.exit_code, r.interrupted, r.dur_ms,
       r.lines_added, r.lines_removed, r.result_len, r.agent_id
FROM steps c
LEFT JOIN steps r ON r.traj_id = c.traj_id AND r.kind = 'tool_result' AND r.pair_seq = c.seq
WHERE c.kind = 'tool_call'";

const TURNS: &str = "CREATE VIEW turns AS
SELECT traj_id, turn,
       arg_min(kind, seq) AS opened_by,
       min(ts) AS started, max(ts) AS ended,
       count(*) FILTER (WHERE kind = 'tool_call') AS n_tool_calls,
       count(*) FILTER (WHERE kind = 'tool_result' AND is_error) AS n_tool_errors,
       count(*) FILTER (WHERE kind = 'interrupt') AS n_interrupts,
       coalesce(sum(tok_in), 0) AS tok_in, coalesce(sum(tok_out), 0) AS tok_out,
       coalesce(sum(tok_cache_read), 0) AS tok_cache_read, coalesce(sum(tok_cache_write), 0) AS tok_cache_write
FROM steps WHERE turn > 0 GROUP BY traj_id, turn";

/// 06 M6-15. `passed` is `Eval::raw_passed` in SQL.
const OUTCOMES: &str = "CREATE VIEW outcomes AS
WITH r AS (
  SELECT traj_id, path, exit_status, coalesce(infra, false) AS infra,
         CASE WHEN resolved IS NOT NULL THEN resolved
              WHEN reward IS NOT NULL AND pass_at IS NOT NULL THEN reward >= pass_at - 1e-9
              WHEN reward IS NOT NULL THEN reward > 0 END AS passed
  FROM trajectories),
h AS (
  SELECT traj_id, arg_max(code, \"at\") AS code FROM labels
  WHERE seq IS NULL AND code IN ('pass', 'fail', 'infra') GROUP BY traj_id),
n AS (
  SELECT traj_id, arg_max(note, \"at\") AS note FROM labels WHERE seq IS NULL AND code = 'note' GROUP BY traj_id),
o AS (
  SELECT r.traj_id, r.path, r.exit_status, h.code AS human, n.note,
         r.infra AND r.passed IS DISTINCT FROM true AS by_mapping,
         CASE WHEN r.passed THEN 'pass' WHEN NOT r.passed THEN 'fail' END AS raw_outcome
  FROM r LEFT JOIN h ON h.traj_id = r.traj_id LEFT JOIN n ON n.traj_id = r.traj_id)
SELECT traj_id, path, raw_outcome,
       CASE WHEN human IS NOT NULL THEN human WHEN by_mapping THEN 'infra' ELSE raw_outcome END AS outcome,
       CASE WHEN human IS NOT NULL THEN 'human' WHEN by_mapping THEN 'mapping'
            WHEN raw_outcome IS NOT NULL THEN 'eval' END AS outcome_by,
       human IS NOT NULL AND human IS DISTINCT FROM raw_outcome AS overridden,
       CASE WHEN human IS NOT NULL THEN note WHEN by_mapping THEN exit_status END AS reason
FROM o";

impl Query {
    /// Views over the store's live segments.
    pub fn open(store: &Store) -> Result<Query> {
        let q = Query::over(&store.segment_paths("traj")?, &store.segment_paths("steps")?)?;
        q.load_labels(store.root())?;
        q.load_judged(store.root())?;
        Ok(q)
    }

    /// Like [`Query::open`], but the segments are read once into tables in memory: for many
    /// queries in a row (every query on the views reads every segment file again).
    pub fn open_loaded(store: &Store) -> Result<Query> {
        let q = Query::build(&store.segment_paths("traj")?, &store.segment_paths("steps")?, true)?;
        q.load_labels(store.root())?;
        q.load_judged(store.root())?;
        Ok(q)
    }

    /// The `labels` view over the snapshot in the index folder `dir`, when there is one (the
    /// view is empty until then).
    pub fn load_labels(&self, dir: &std::path::Path) -> Result<()> {
        let file = tscope_store::labels::Labels::snapshot_path(dir);
        if file.is_file() {
            self.replace("labels", &source("labels", &[file], &tscope_store::labels::label_schema(), false))?;
        }
        Ok(())
    }

    /// The `judged` view over the snapshot in `dir`: answers of judge columns that a passed
    /// calibration vouches for (05 M5-7). Empty until there are some; a column that has not
    /// passed is never in it.
    pub fn load_judged(&self, dir: &std::path::Path) -> Result<()> {
        use tscope_store::judges::{Judges, judged_schema};
        let file = Judges::snapshot_path(dir);
        let sql = if file.is_file() {
            source("judged", &[file], &judged_schema(), false)
        } else {
            source("judged", &[], &judged_schema(), false)
        };
        self.replace("judged", &sql)
    }

    /// Drop `name`, a table or a view, and run `create`.
    fn replace(&self, name: &str, create: &str) -> Result<()> {
        let kind: Option<String> = self
            .db
            .query_row("SELECT table_type FROM information_schema.tables WHERE table_name = ?", [name], |r| r.get(0))
            .ok();
        let drop = match kind.as_deref() {
            Some("VIEW") => format!("DROP VIEW {name};"),
            Some(_) => format!("DROP TABLE {name};"),
            None => String::new(),
        };
        self.db.execute_batch(&format!("{drop} {create}"))?;
        Ok(())
    }

    /// Like [`Query::over`], read into memory once.
    pub fn over_loaded(traj: &[PathBuf], steps: &[PathBuf]) -> Result<Query> {
        Query::build(traj, steps, true)
    }

    /// Views over these segment files.
    pub fn over(traj: &[PathBuf], steps: &[PathBuf]) -> Result<Query> {
        Query::build(traj, steps, false)
    }

    fn build(traj: &[PathBuf], steps: &[PathBuf], load: bool) -> Result<Query> {
        let db = Connection::open_in_memory()?;
        db.execute_batch("SET autoinstall_known_extensions = false; SET autoload_known_extensions = false;")?;
        db.execute_batch(&source("trajectories", traj, &TrajRow::schema(), load))?;
        db.execute_batch(&source("steps", steps, &StepRow::schema(), load))?;
        db.execute_batch(TOOL_CALLS)?;
        db.execute_batch(TURNS)?;
        db.execute_batch(&source("labels", &[], &tscope_store::labels::label_schema(), false))?;
        db.execute_batch(&source("judged", &[], &tscope_store::judges::judged_schema(), false))?;
        db.execute_batch(OUTCOMES)?;
        Ok(Query { db, results: AtomicUsize::new(0) })
    }

    /// Run one statement and return its rows as text.
    pub fn table(&self, sql: &str) -> Result<Table> {
        let mut st = self.db.prepare(sql)?;
        let mut rows = st.query([])?;
        let mut out = Vec::new();
        let mut columns: Vec<String> = Vec::new();
        while let Some(r) = rows.next()? {
            if columns.is_empty() {
                columns = r.as_ref().column_names();
            }
            let mut row = Vec::with_capacity(columns.len());
            for i in 0..columns.len() {
                row.push(text(r.get_ref(i)?));
            }
            out.push(row);
        }
        drop(rows);
        if columns.is_empty() {
            columns = st.column_names();
        }
        Ok(Table { columns, rows: out })
    }

    /// Run a statement and keep its result in a temporary table.
    pub fn run(&self, sql: &str) -> Result<Handle> {
        let table = format!("result_{}", self.results.fetch_add(1, Ordering::Relaxed));
        self.db.execute_batch(&format!("CREATE TEMP TABLE {table} AS {sql}"))?;
        let rows = self.number(&format!("SELECT count(*) FROM {table}"))? as usize;
        let columns = self.table(&format!("SELECT * FROM {table} LIMIT 0"))?.columns;
        Ok(Handle { table, rows, columns })
    }

    /// Rows `offset..offset + limit` of a result, in its order.
    pub fn window(&self, h: &Handle, offset: usize, limit: usize) -> Result<Table> {
        self.table(&format!("SELECT * FROM {} LIMIT {limit} OFFSET {offset}", h.table))
    }

    /// Forget a result.
    pub fn drop_result(&self, h: Handle) -> Result<()> {
        self.db.execute_batch(&format!("DROP TABLE IF EXISTS {}", h.table))?;
        Ok(())
    }

    /// A TQL query's rows, times relative to `now` (milliseconds since the epoch).
    pub fn tql(&self, src: &str, now: i64) -> Result<Table> {
        self.table(&tql::compile(src, now)?)
    }

    /// One number (`select count(*) …`).
    pub fn number(&self, sql: &str) -> Result<i64> {
        self.db.query_row(sql, [], |r| r.get::<_, Option<i64>>(0)).map(|v| v.unwrap_or(0)).context("query")
    }

    pub fn connection(&self) -> &Connection {
        &self.db
    }

    /// Like [`Query::open_loaded`], labels and judged answers too, and then no file is read
    /// or written again, nothing is fetched from the network, and the settings cannot be
    /// changed back (06 M6-5: queries from an agent that has read untrusted text). Open it
    /// again to see later labels.
    pub fn open_sealed(store: &Store) -> Result<Query> {
        Query::over_sealed(&store.segment_paths("traj")?, &store.segment_paths("steps")?, store.root())
    }

    /// [`Query::open_sealed`] over these segments, with the label and judge snapshots in `dir`.
    pub fn over_sealed(traj: &[PathBuf], steps: &[PathBuf], dir: &std::path::Path) -> Result<Query> {
        let q = Query::build(traj, steps, true)?;
        let labels = tscope_store::labels::Labels::snapshot_path(dir);
        if labels.is_file() {
            q.replace("labels", &source("labels", &[labels], &tscope_store::labels::label_schema(), true))?;
        }
        let judged = tscope_store::judges::Judges::snapshot_path(dir);
        if judged.is_file() {
            q.replace("judged", &source("judged", &[judged], &tscope_store::judges::judged_schema(), true))?;
        }
        q.db.execute_batch("SET enable_external_access = false; SET lock_configuration = true;")?;
        Ok(q)
    }

    /// Like [`Query::table`], but stopped after `limit` (DuckDB's interrupt) with an error
    /// saying so.
    pub fn table_within(&self, sql: &str, limit: std::time::Duration) -> Result<Table> {
        let handle = self.db.interrupt_handle();
        let (done, wait) = std::sync::mpsc::channel::<()>();
        let timer = std::thread::spawn(move || {
            if wait.recv_timeout(limit) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                handle.interrupt();
                true
            } else {
                false
            }
        });
        let out = self.table(sql);
        let _ = done.send(());
        let stopped = timer.join().unwrap_or(false);
        match out {
            Err(_) if stopped => anyhow::bail!("查询超过 {} 秒，停下了", limit.as_secs()),
            other => other,
        }
    }
}

/// A view over the files, or an empty table of the same columns when there are none
/// (`read_parquet` needs at least one file).
fn source(name: &str, files: &[PathBuf], schema: &Schema, load: bool) -> String {
    if files.is_empty() {
        let cols: Vec<String> =
            schema.fields().iter().map(|f| format!("\"{}\" {}", f.name(), sql_type(f.data_type()))).collect();
        return format!("CREATE TABLE {name} ({});", cols.join(", "));
    }
    let list: Vec<String> =
        files.iter().map(|p| format!("'{}'", p.display().to_string().replace('\'', "''"))).collect();
    let what = if load { "TABLE" } else { "VIEW" };
    format!("CREATE {what} {name} AS SELECT * FROM read_parquet([{}], union_by_name = true);", list.join(", "))
}

fn sql_type(t: &DataType) -> &'static str {
    match t {
        DataType::UInt64 => "UBIGINT",
        DataType::UInt32 => "UINTEGER",
        DataType::Int64 => "BIGINT",
        DataType::Int32 => "INTEGER",
        DataType::Boolean => "BOOLEAN",
        DataType::Float64 => "DOUBLE",
        _ => "VARCHAR",
    }
}

fn text(v: ValueRef) -> Option<String> {
    Some(match v {
        ValueRef::Null => return None,
        ValueRef::Boolean(b) => b.to_string(),
        ValueRef::TinyInt(n) => n.to_string(),
        ValueRef::SmallInt(n) => n.to_string(),
        ValueRef::Int(n) => n.to_string(),
        ValueRef::BigInt(n) => n.to_string(),
        ValueRef::HugeInt(n) => n.to_string(),
        ValueRef::UTinyInt(n) => n.to_string(),
        ValueRef::USmallInt(n) => n.to_string(),
        ValueRef::UInt(n) => n.to_string(),
        ValueRef::UBigInt(n) => n.to_string(),
        ValueRef::Float(n) => n.to_string(),
        ValueRef::Double(n) => n.to_string(),
        ValueRef::Text(b) => String::from_utf8_lossy(b).into_owned(),
        other => format!("{other:?}"),
    })
}
