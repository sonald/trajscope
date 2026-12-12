//! `cargo bench -p tscope-payload --bench step_payload` (05 M1-5): reading one record back
//! from the file and flattening it must take at most 1 ms at p95. Synthetic sessions only.

use std::path::{Path, PathBuf};
use std::time::Instant;

use fixtures_gen::{Rng, Session, START};

/// With `TSCOPE_BENCH_ROOT=<dir>`, time real records under that directory instead. Prints only
/// sizes and times, never content.
fn real(root: &Path) {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "jsonl") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(root, &mut files);
    let mut spans = Vec::new();
    for f in &files {
        let bytes = std::fs::read(f).unwrap();
        let mut off = 0u64;
        for line in bytes.split_inclusive(|&b| b == b'\n') {
            let len = line.strip_suffix(b"\n").unwrap_or(line).len() as u32;
            if len > 0 {
                spans.push((f.clone(), off, len));
            }
            off += line.len() as u64;
        }
    }
    let mut rng = Rng::new(7);
    let mut sample: Vec<(f64, u32)> = Vec::new();
    for i in 0..5200 {
        let (p, off, len) = &spans[rng.below(spans.len() as u64) as usize];
        let t0 = Instant::now();
        tscope_payload::record::step_payload(p, *off, *len).unwrap();
        if i >= 200 {
            sample.push((t0.elapsed().as_secs_f64() * 1e6, *len));
        }
    }
    let pct = |v: &[f64], q: f64| v[((v.len() as f64 * q) as usize).min(v.len() - 1)];
    let mut t: Vec<f64> = sample.iter().map(|s| s.0).collect();
    let mut sizes: Vec<f64> = spans.iter().map(|s| s.2 as f64).collect();
    t.sort_by(f64::total_cmp);
    sizes.sort_by(f64::total_cmp);
    println!(
        "真实记录 {} 条（{} 个文件），大小 p50 {:.0} B，p95 {:.0} B，p99 {:.0} B，最大 {:.0} B",
        spans.len(),
        files.len(),
        pct(&sizes, 0.5),
        pct(&sizes, 0.95),
        pct(&sizes, 0.99),
        sizes[sizes.len() - 1]
    );
    println!(
        "随机 5000 条：p50 {:.1} µs，p95 {:.1} µs，p99 {:.1} µs，最慢 {:.1} µs",
        pct(&t, 0.5),
        pct(&t, 0.95),
        pct(&t, 0.99),
        t[t.len() - 1]
    );
    // Large records on their own: every line of at least 100 KB, timed once each.
    let mut large: Vec<(f64, u32)> = Vec::new();
    for (p, off, len) in spans.iter().filter(|s| s.2 >= 100_000) {
        let t0 = Instant::now();
        tscope_payload::record::step_payload(p, *off, *len).unwrap();
        large.push((t0.elapsed().as_secs_f64() * 1e6, *len));
    }
    if !large.is_empty() {
        let mut lt: Vec<f64> = large.iter().map(|s| s.0).collect();
        lt.sort_by(f64::total_cmp);
        let over = lt.iter().filter(|&&x| x > 1000.0).count();
        println!(
            "100 KB 以上的记录 {} 条：p50 {:.0} µs，p95 {:.0} µs，最慢 {:.0} µs，超过 1 ms 的 {} 条",
            large.len(),
            pct(&lt, 0.5),
            pct(&lt, 0.95),
            lt[lt.len() - 1],
            over
        );
    }
    let p95 = pct(&t, 0.95);
    println!("{}", if p95 <= 1000.0 { "合格：p95 不超过 1 ms" } else { "不合格：p95 超过 1 ms" });
    if p95 > 1000.0 {
        std::process::exit(1);
    }
}

fn main() {
    if let Some(root) = std::env::var_os("TSCOPE_BENCH_ROOT") {
        return real(Path::new(&root));
    }
    let dir = tempfile::tempdir().unwrap();
    // The 6000-step session, plus a few records with large outputs (up to 256 KiB).
    let mut fixtures = fixtures_gen::big(1);
    let mut s = Session::new("large", "/w", START);
    s.prompt("跑一下");
    for kib in [1usize, 8, 32, 64, 128, 256] {
        let line = "x".repeat(99) + "\n";
        s.bash("./run.sh", "Run", &line.repeat(kib * 1024 / 100), 0);
    }
    fixtures.push(fixtures_gen::Fixture { path: "large.jsonl".into(), body: s.finish() });
    fixtures_gen::write_all(dir.path(), &fixtures).unwrap();

    let mut spans = Vec::new();
    for f in &fixtures {
        let path = dir.path().join(&f.path);
        let mut off = 0u64;
        for line in f.body.split_inclusive('\n') {
            spans.push((path.clone(), off, line.trim_end_matches('\n').len() as u32));
            off += line.len() as u64;
        }
    }
    let mut rng = Rng::new(7);
    let n = 5000;
    let mut times = Vec::with_capacity(n);
    let mut rows = 0usize;
    for i in 0..n + 200 {
        let (p, off, len) = &spans[rng.below(spans.len() as u64) as usize];
        let t0 = Instant::now();
        let (_, r, _) = tscope_payload::record::step_payload(p, *off, *len).unwrap();
        let dt = t0.elapsed();
        rows += r.len();
        if i >= 200 {
            times.push(dt.as_secs_f64() * 1e6);
        }
    }
    // The largest record on its own.
    let (p, off, len) = spans.iter().max_by_key(|s| s.2).unwrap();
    let mut big = Vec::new();
    for _ in 0..50 {
        let t0 = Instant::now();
        tscope_payload::record::step_payload(p, *off, *len).unwrap();
        big.push(t0.elapsed().as_secs_f64() * 1e6);
    }
    times.sort_by(f64::total_cmp);
    big.sort_by(f64::total_cmp);
    let pct = |v: &[f64], q: f64| v[((v.len() as f64 * q) as usize).min(v.len() - 1)];
    println!(
        "step_payload: {} 次随机记录，p50 {:.1} µs，p95 {:.1} µs，p99 {:.1} µs，最慢 {:.1} µs（平均 {} 行）",
        n,
        pct(&times, 0.5),
        pct(&times, 0.95),
        pct(&times, 0.99),
        times[times.len() - 1],
        rows / (n + 200)
    );
    println!("最大的一条（{} 字节）：p50 {:.1} µs，p95 {:.1} µs", len, pct(&big, 0.5), pct(&big, 0.95));
    let p95 = pct(&times, 0.95);
    if p95 > 1000.0 {
        eprintln!("不合格：p95 {p95:.1} µs 超过 1 ms");
        std::process::exit(1);
    }
    println!("合格：p95 不超过 1 ms");
}
