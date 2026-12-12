//! 05 M2-2: after 1 MB is appended to a session, how long until the index has it (02 §9:
//! under 50 ms). The base is the synthetic 10 MB session less its last 1 MB; the append is
//! that last 1 MB, so the records continue where the base stops. Five runs, each in a fresh
//! index; median and worst. Also a small append (one record), the usual case when following.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::Instant;

use tscope_adapters::claude_code::{Resume, parse_from};
use tscope_store::{Change, Doc, Input, Parsed, Store};

fn parse(path: &Path, input: Input<'_>) -> anyhow::Result<Parsed> {
    let (traj, resume) = match input {
        Input::Whole(b) => parse_from(path, b, false, None),
        Input::Tail { bytes, resume } => {
            let r: Resume = serde_json::from_str(resume)?;
            parse_from(path, bytes, false, Some(&r))
        }
    };
    // Numbering is the service's (a counter per event); its cost is not what is measured.
    let numbering = traj.events.iter().map(|e| (1, e.seq)).collect();
    let doc = Doc { traj, native_id: "bench".into(), parent_native_id: None, agent_id: None, numbering };
    Ok(Parsed { docs: vec![doc], resume: Some(serde_json::to_string(&resume)?) })
}

fn cut_before(bytes: &[u8], at: usize) -> usize {
    bytes[..at].iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1)
}

fn main() {
    let src = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(src.path(), &fixtures_gen::big(1)).unwrap();
    let all = fs::read(src.path().join("big.jsonl")).unwrap();
    for (label, tail) in [("1 MB", 1 << 20), ("一条记录", 0)] {
        let base = if tail > 0 { cut_before(&all, all.len() - tail) } else { cut_before(&all, all.len() - 1) };
        let mut ms = Vec::new();
        for _ in 0..5 {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("s.jsonl");
            fs::write(&path, &all[..base]).unwrap();
            let mut store = Store::open_writer(&dir.path().join("index")).unwrap();
            assert_eq!(store.sync(&path, "claude_code", |i| parse(&path, i)).unwrap(), Change::New);
            fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(&all[base..]).unwrap();
            let t0 = Instant::now();
            assert_eq!(store.sync(&path, "claude_code", |i| parse(&path, i)).unwrap(), Change::Appended);
            ms.push(t0.elapsed().as_secs_f64() * 1e3);
        }
        ms.sort_by(f64::total_cmp);
        println!(
            "tail_append {label}（{} 字节，接在 {:.1} MB 之后）：到索引里可见 中位 {:.1} ms，最慢 {:.1} ms（门槛 50 ms）",
            all.len() - base,
            base as f64 / (1 << 20) as f64,
            ms[2],
            ms[4]
        );
    }
}
