//! `cargo run -p fixtures-gen -- --seed 1 [--out fixtures/claude_code]`
//! Writes the synthetic sessions and prints their SHA-256 (also written to SHA256SUMS).

use std::path::PathBuf;

fn main() -> std::io::Result<()> {
    let mut seed = 1u64;
    let mut out = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../claude_code"));
    let mut long_turn: Option<usize> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--seed" => seed = args.next().and_then(|s| s.parse().ok()).expect("--seed N"),
            "--out" => out = args.next().map(PathBuf::from).expect("--out DIR"),
            // Only write long-turn.jsonl: one turn with N calls (for benchmarks).
            "--long-turn" => long_turn = args.next().and_then(|s| s.parse().ok()),
            _ => {
                eprintln!("usage: fixtures-gen [--seed N] [--out DIR] [--long-turn STEPS]");
                std::process::exit(2);
            }
        }
    }
    if let Some(steps) = long_turn {
        print!("{}", fixtures_gen::write_all(&out, &fixtures_gen::long_turn(seed, steps))?);
        return Ok(());
    }
    let sums = fixtures_gen::write_all(&out, &fixtures_gen::all(seed))?;
    std::fs::write(out.join("SHA256SUMS"), &sums)?;
    print!("{sums}");
    Ok(())
}
