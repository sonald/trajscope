//! 05 M1-8, the part that does not need a screen: open a session, build the reader and the
//! first screen of rows. Two synthetic sessions: 6000 steps over 60 turns, and one turn with
//! 6000 steps. Five runs each, median and worst. The gate (80 ms to first screen) includes
//! drawing, which `scripts/bench.sh reader_open` measures in the desktop app.

use std::time::Instant;

use tscope_service::nav::ReaderNav;

fn main() {
    let dir = tempfile::tempdir().unwrap();
    let mut fixtures = fixtures_gen::big(1);
    fixtures.extend(fixtures_gen::long_turn(1, 6000));
    fixtures_gen::write_all(dir.path(), &fixtures).unwrap();
    let mut worst_median = 0.0f64;
    for (name, flat) in [("big.jsonl", false), ("long-turn.jsonl", false), ("long-turn.jsonl", true)] {
        let path = dir.path().join(name);
        let mut open_ms = Vec::new();
        let mut total_ms = Vec::new();
        let mut rows = 0;
        for _ in 0..5 {
            let t0 = Instant::now();
            let t = tscope_service::open(&path).unwrap();
            let t1 = Instant::now();
            let mut nav = ReaderNav::new(t, false, 0);
            if flat {
                nav.key("v");
            }
            rows = nav.rows().len();
            let t2 = Instant::now();
            open_ms.push((t1 - t0).as_secs_f64() * 1e3);
            total_ms.push((t2 - t0).as_secs_f64() * 1e3);
        }
        open_ms.sort_by(f64::total_cmp);
        total_ms.sort_by(f64::total_cmp);
        worst_median = worst_median.max(total_ms[2]);
        println!(
            "reader_open {name}{}：读文件 中位 {:.1} ms；读文件 + 建阅读器 + 首屏行 中位 {:.1} ms，最慢 {:.1} ms；首屏 {rows} 行",
            if flat { "（逐条）" } else { "" },
            open_ms[2],
            total_ms[2],
            total_ms[4]
        );
    }
    println!("不含绘制的最慢中位数 {worst_median:.1} ms（门槛 80 ms 含绘制，绘制要在桌面上测）");
}
