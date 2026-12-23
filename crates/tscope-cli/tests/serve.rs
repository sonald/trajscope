//! 05 M4-1: `tscope serve --stdio` as a child process: answers line by line, and a round trip
//! is in the spike's range (02 §7.2: about 15 µs).

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::Instant;

#[test]
fn serve_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_tscope"))
        .args(["serve", "--stdio", "--data"])
        .arg(dir.path().join("index"))
        // Never your own home: an empty index starts on 第一次打开 and indexes the 来源 under it.
        .arg("--home")
        .arg(dir.path().join("home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    let mut ask = |id: usize, method: &str| {
        writeln!(input, "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"{method}\"}}").unwrap();
        input.flush().unwrap();
        line.clear();
        output.read_line(&mut line).unwrap();
        serde_json::from_str::<serde_json::Value>(&line).unwrap()
    };
    assert_eq!(ask(0, "state")["result"]["screen"], "first");
    let n = 2000;
    let t = Instant::now();
    for i in 1..=n {
        assert_eq!(ask(i, "hello")["id"], i);
    }
    let us = t.elapsed().as_secs_f64() * 1e6 / n as f64;
    eprintln!("serve --stdio: hello round trip {us:.1} µs");
    // Same order of magnitude as the spike's 15 µs (a debug build, a loaded machine: give room).
    assert!(us < 500.0, "{us} µs");
    drop(input);
    child.wait().unwrap();
}
