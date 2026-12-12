//! `cargo bench -p tscope-payload --bench step_payload` (05 M1-5): reading one record back
//! from the file and flattening it must take at most 1 ms at p95. Synthetic sessions only.

use std::time::Instant;

use fixtures_gen::{Rng, Session, START};

fn main() {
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
