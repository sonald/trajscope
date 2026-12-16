//! 06 M6-5: `tscope mcp` as a child process: every line on stdout is a protocol message (the
//! note it is running goes to stderr), it ends when stdin closes, and `--guide` prints the guide.

use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn stdout_is_only_protocol_messages() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("index");
    drop(tscope_service::index::open_store(&data).unwrap());
    let mut child = Command::new(env!("CARGO_BIN_EXE_tscope"))
        .args(["mcp", "--data"])
        .arg(&data)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let lines = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"run_tql","arguments":{"query":"| agg n = count()"}}}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"label","arguments":{"traj_id":"1","code":"fail"}}}"#,
        "garbage",
    ];
    let mut stdin = child.stdin.take().unwrap();
    for l in lines {
        writeln!(stdin, "{l}").unwrap();
    }
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    let replies: Vec<serde_json::Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(replies.len(), 5, "{text}");
    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(replies[1]["result"]["tools"].as_array().unwrap().len(), 6);
    assert_eq!(replies[2]["result"]["content"][0]["text"], "共 1 行\nn\n0\n");
    assert_eq!(replies[3]["result"]["isError"], true);
    assert_eq!(replies[4]["error"]["code"], -32700);
    assert!(String::from_utf8(out.stderr).unwrap().contains("只读"));
}

#[test]
fn the_guide_is_printed() {
    let out = Command::new(env!("CARGO_BIN_EXE_tscope")).args(["mcp", "--guide"]).output().unwrap();
    let g = String::from_utf8(out.stdout).unwrap();
    assert!(g.starts_with("# TrajScope 索引：给 agent 的说明"));
    assert!(g.contains("不可信") && g.contains("- `outcomes`："));
}
