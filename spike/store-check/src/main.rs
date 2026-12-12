//! P0-3: write a zstd Parquet file from Rust (arrow + parquet 60), read it back with DuckDB,
//! and open a SQLite catalog in WAL mode. Synthetic data only; prints counts and timings.
use std::{fs::File, sync::Arc, time::Instant};

use arrow::array::{ArrayRef, Int64Array, StringArray, UInt32Array};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::record_batch::RecordBatch;
use parquet::arrow::ArrowWriter;
use parquet::basic::{Compression, ZstdLevel};
use parquet::file::properties::WriterProperties;

const ROWS: usize = 1_000_000;
const TOOLS: [&str; 6] = ["Bash", "Read", "Edit", "Write", "Grep", "Agent"];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("tscope-store-check-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("steps.parquet");

    // 1. write synthetic steps with arrow + parquet
    let t = Instant::now();
    let schema = Arc::new(Schema::new(vec![
        Field::new("traj", DataType::UInt32, false),
        Field::new("seq", DataType::UInt32, false),
        Field::new("tool", DataType::Utf8, false),
        Field::new("tok_in", DataType::Int64, false),
    ]));
    let props = WriterProperties::builder()
        .set_compression(Compression::ZSTD(ZstdLevel::try_new(3)?))
        .build();
    let mut w = ArrowWriter::try_new(File::create(&path)?, schema.clone(), Some(props))?;
    let mut expect_tok: i64 = 0;
    for chunk in 0..(ROWS / 100_000) {
        let base = chunk * 100_000;
        let traj: Vec<u32> = (base..base + 100_000).map(|i| (i / 50) as u32).collect();
        let seq: Vec<u32> = (base..base + 100_000).map(|i| (i % 50) as u32).collect();
        let tool: Vec<&str> = (base..base + 100_000).map(|i| TOOLS[i % TOOLS.len()]).collect();
        let tok: Vec<i64> = (base..base + 100_000).map(|i| (i % 997) as i64).collect();
        expect_tok += tok.iter().sum::<i64>();
        let cols: Vec<ArrayRef> = vec![
            Arc::new(UInt32Array::from(traj)),
            Arc::new(UInt32Array::from(seq)),
            Arc::new(StringArray::from(tool)),
            Arc::new(Int64Array::from(tok)),
        ];
        w.write(&RecordBatch::try_new(schema.clone(), cols)?)?;
    }
    w.close()?;
    let size = std::fs::metadata(&path)?.len();
    println!("parquet write: {ROWS} rows, {size} bytes, {:?}", t.elapsed());

    // 2. read back with DuckDB
    let t = Instant::now();
    let db = duckdb::Connection::open_in_memory()?;
    let p = path.display().to_string();
    let (n, tok): (i64, i64) = db.query_row(
        &format!("select count(*), sum(tok_in)::BIGINT from read_parquet('{p}')"),
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let first = t.elapsed();
    let t = Instant::now();
    let mut stmt = db.prepare(&format!(
        "select tool, count(*) from read_parquet('{p}') group by tool order by tool"
    ))?;
    let groups: Vec<(String, i64)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    println!("duckdb read: count={n} sum_tok={tok} (expect {ROWS} / {expect_tok}) first={first:?} group-by={:?}", t.elapsed());
    println!("groups: {groups:?}");
    assert_eq!(n as usize, ROWS);
    assert_eq!(tok, expect_tok);

    // 3. SQLite catalog in WAL mode
    let cat = rusqlite::Connection::open(dir.join("catalog.db"))?;
    let mode: String = cat.query_row("pragma journal_mode=wal", [], |r| r.get(0))?;
    cat.execute_batch("create table files(path text primary key, size integer, mtime integer, checkpoint blob);")?;
    cat.execute("insert into files values ('x.jsonl', 10, 1, x'00')", [])?;
    let c: i64 = cat.query_row("select count(*) from files", [], |r| r.get(0))?;
    println!("sqlite: journal_mode={mode} rows={c}");
    assert_eq!(mode, "wal");

    std::fs::remove_dir_all(&dir)?;
    println!("store-check OK");
    Ok(())
}
