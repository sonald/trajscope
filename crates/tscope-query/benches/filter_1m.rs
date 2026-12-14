//! 05 M3-6 / M3-8 (01 Q-6): TQL filters over a million synthetic trajectories (about ten million
//! steps), p95 ≤ 150 ms. The corpus is generated once into target/bench-corpus.
//!
//! `cargo bench -p tscope-query --bench filter_1m` (or `scripts/bench.sh filter_1m`).

use std::path::PathBuf;
use std::time::Instant;

use tscope_query::{Query, tql};

const QUERIES: [&str; 5] = [
    "| where harness == codex and started_at > -30d | agg n = count()",
    "| where glyphs ~ /E!(E!){2,}/ | agg n = count()",
    "| where n_tool_errors > 2 and cost > 1 | sort -cost | take 50",
    "| where steps.any(tool == \"Bash\" and is_error) | agg n = count()",
    "| group model | agg n = count(), failed = mean(n_tool_errors > 0), p90 = quantile(cost_usd, 0.9)",
];

fn main() -> anyhow::Result<()> {
    let n: usize = std::env::var("TSCOPE_BENCH_N").ok().and_then(|s| s.parse().ok()).unwrap_or(1_000_000);
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/bench-corpus/big-{n}"));
    if !dir.join("done").exists() {
        let t = Instant::now();
        fixtures_gen::big::write(&dir, n, 1)?;
        std::fs::write(dir.join("done"), "")?;
        eprintln!("generated {n} trajectories in {:.1} s", t.elapsed().as_secs_f64());
    }
    let mut traj = Vec::new();
    let mut steps = Vec::new();
    for e in std::fs::read_dir(&dir)?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with("traj-") {
            traj.push(e.path());
        } else if name.starts_with("steps-") {
            steps.push(e.path());
        }
    }
    traj.sort();
    steps.sort();
    // As the app keeps it: loaded once into memory, then queried many times.
    let t = Instant::now();
    let q = Query::over_loaded(&traj, &steps)?;
    let load = t.elapsed().as_secs_f64() * 1000.0;
    // Times are relative to the corpus' newest trajectory, so the result does not drift.
    let now = fixtures_gen::big::BASE;
    let mut all = Vec::new();
    for src in QUERIES {
        let sql = tql::compile(src, now)?;
        let _ = q.table(&sql)?; // warm
        let mut ms = Vec::new();
        for _ in 0..20 {
            let t = Instant::now();
            let r = q.table(&sql)?;
            ms.push(t.elapsed().as_secs_f64() * 1000.0);
            std::hint::black_box(r);
        }
        ms.sort_by(f64::total_cmp);
        println!("{:>7.1} ms p95  {:>7.1} ms median  {src}", ms[18], ms[10]);
        all.extend(ms);
    }
    all.sort_by(f64::total_cmp);
    let p95 = all[all.len() * 95 / 100];
    println!("filter_1m: n={n} load_ms={load:.0} p95_ms={p95:.1} (门槛 150 ms)");
    Ok(())
}
