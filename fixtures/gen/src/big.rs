//! A large synthetic index for benchmarks (05 M3-8): `n` trajectories with about ten steps
//! each, written straight as segment files (`traj-<k>.parquet`, `steps-<k>.parquet`) the way
//! the store writes them. Deterministic for a seed.

use std::path::{Path, PathBuf};

use tscope_store::{StepRow, TrajRow, write_segment};

use crate::Rng;

const HARNESSES: [&str; 3] = ["claude_code", "codex", "pi"];
const MODELS: [&str; 5] = ["opus", "sonnet", "haiku", "gpt", "gemini"];
const TOOLS: [(&str, &str, char); 6] = [
    ("Read", "read", 'R'),
    ("Edit", "edit", 'E'),
    ("Bash", "shell", 'X'),
    ("Grep", "search", 'S'),
    ("Write", "write", 'E'),
    ("Bash", "shell", 'T'),
];
/// Trajectories per file pair.
pub const CHUNK: usize = 50_000;
/// The newest trajectory starts here; the oldest 180 days before.
pub const BASE: i64 = 1_797_069_600_000;

/// Write the corpus; returns the files written, in order.
pub fn write(dir: &Path, n: usize, seed: u64) -> anyhow::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let mut rng = Rng::new(seed);
    let mut files = Vec::new();
    let mut id = 0u64;
    for k in 0..n.div_ceil(CHUNK) {
        let mut trajs = Vec::with_capacity(CHUNK);
        let mut steps = Vec::with_capacity(CHUNK * 10);
        for _ in 0..CHUNK.min(n - k * CHUNK) {
            id += 1;
            let calls = 1 + rng.below(9) as u32;
            let started = BASE - rng.below(180 * 86_400_000) as i64;
            let mut glyphs = String::from("U");
            let mut errors = 0;
            let mut seq = 0u32;
            steps.push(StepRow {
                traj_id: id,
                seq,
                turn: 1,
                kind: "prompt".into(),
                ts: Some(started),
                ..Default::default()
            });
            for c in 0..calls {
                let (tool, cat, g) = *rng.pick(&TOOLS);
                let err = rng.chance(12);
                seq += 1;
                steps.push(StepRow {
                    traj_id: id,
                    seq,
                    turn: 1,
                    step: c + 1,
                    kind: "tool_call".into(),
                    tool_name: Some(tool.into()),
                    tool_cat: Some(cat.into()),
                    is_test: Some(g == 'T'),
                    ts: Some(started + seq as i64 * 1000),
                    ..Default::default()
                });
                seq += 1;
                steps.push(StepRow {
                    traj_id: id,
                    seq,
                    turn: 1,
                    kind: "tool_result".into(),
                    pair_seq: Some(seq - 1),
                    is_error: Some(err),
                    ts: Some(started + seq as i64 * 1000),
                    ..Default::default()
                });
                glyphs.push(g);
                if err {
                    glyphs.push('!');
                    errors += 1;
                }
            }
            glyphs.push('A');
            let cost = (rng.below(2) == 0).then(|| rng.below(500) as f64 / 100.0);
            trajs.push(TrajRow {
                traj_id: id,
                native_id: format!("big-{id}"),
                harness: rng.pick(&HARNESSES).to_string(),
                path: format!("/big/{id}.jsonl"),
                model: Some(rng.pick(&MODELS).to_string()),
                started: Some(started),
                ended: Some(started + seq as i64 * 1000),
                n_events: seq + 1,
                n_turns: 1,
                n_tool_calls: calls,
                n_tool_errors: errors,
                cost_usd: cost,
                glyphs,
                ..Default::default()
            });
        }
        let (t, s) = (dir.join(format!("traj-{k:03}.parquet")), dir.join(format!("steps-{k:03}.parquet")));
        write_segment(&t, &TrajRow::to_batch(&trajs))?;
        write_segment(&s, &StepRow::to_batch(&steps))?;
        files.push(t);
        files.push(s);
    }
    Ok(files)
}
