//! `cargo run -p fixtures-gen -- --seed 1 [--out fixtures/claude_code]`
//! Writes the synthetic sessions and prints their SHA-256 (also written to SHA256SUMS).

use std::path::PathBuf;

fn main() -> std::io::Result<()> {
    let mut seed = 1u64;
    let mut out = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../claude_code"));
    let mut long_turn: Option<usize> = None;
    let mut big: Option<usize> = None;
    let mut strip = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--seed" => seed = args.next().and_then(|s| s.parse().ok()).expect("--seed N"),
            "--out" => out = args.next().map(PathBuf::from).expect("--out DIR"),
            // Only write long-turn.jsonl: one turn with N calls (for benchmarks).
            "--long-turn" => long_turn = args.next().and_then(|s| s.parse().ok()),
            // Index segments for benchmarks: N trajectories (default a million), about ten steps each.
            // Only write strip.jsonl: the session in the design/v4 mocks.
            "--strip" => strip = true,
            "--big" => big = Some(args.next().and_then(|s| s.parse().ok()).unwrap_or(1_000_000)),
            _ => {
                eprintln!(
                    "usage: fixtures-gen [--seed N] [--out DIR] [--long-turn STEPS] [--big TRAJECTORIES] [--strip]"
                );
                std::process::exit(2);
            }
        }
    }
    if let Some(n) = big {
        let files = fixtures_gen::big::write(&out, n, seed).map_err(std::io::Error::other)?;
        let mut all = <sha2::Sha256 as sha2::Digest>::new();
        for f in &files {
            sha2::Digest::update(&mut all, std::fs::read(f)?);
        }
        let hex: String = sha2::Digest::finalize(all).iter().map(|b| format!("{b:02x}")).collect();
        println!("{} files, sha256 of all {hex}", files.len());
        return Ok(());
    }
    if strip {
        let mut v = fixtures_gen::strip();
        v.extend(fixtures_gen::strip_states());
        print!("{}", fixtures_gen::write_all(&out, &v)?);
        return Ok(());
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
