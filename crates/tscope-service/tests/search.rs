//! In-session search reads tool input and output back from the file, for every harness:
//! text that is only in a tool's arguments or only in its output must be found.

use std::path::Path;

use tscope_model::EventKind;
use tscope_service::open;
use tscope_service::search::Corpus;

fn calls_found(path: &Path, query: &str) -> Vec<String> {
    let t = open(path).unwrap();
    let c = Corpus::build(&t);
    c.find(query)
        .into_iter()
        .filter_map(|seq| match &t.events[seq as usize].kind {
            EventKind::ToolCall(c) => Some(c.name.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn pi_tool_input_and_output() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/pi/tree.jsonl");
    // Only in the bash result, and only in the edit's `newText`.
    assert_eq!(calls_found(&path, "4 passed"), ["bash"]);
    assert_eq!(calls_found(&path, "hours_and_minutes"), ["edit"]);
}

#[test]
fn codex_tool_input_and_output() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rollout-2026-01-01T00-00-00-x.jsonl");
    let rec = |ty: &str, payload: &str| {
        format!(r#"{{"timestamp":"2026-01-01T00:00:00.000Z","type":"{ty}","payload":{payload}}}"#)
    };
    let lines = [
        rec("session_meta", r#"{"id":"th1","cwd":"/w","thread_source":"user"}"#),
        r#"{"timestamp":"2026-01-01T00:00:01.000Z","type":"response_item","metadata":{"user_input_order":0},"payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"go"}]}}"#.to_string(),
        rec("response_item", r#"{"type":"custom_tool_call","call_id":"c1","name":"exec","input":"tools.exec_command({cmd: 'make zzscript'})"}"#),
        rec("response_item", r#"{"type":"custom_tool_call_output","call_id":"c1","output":[{"type":"text","text":"zzoutput ok"}]}"#),
    ];
    std::fs::write(&path, lines.join("\n") + "\n").unwrap();
    assert_eq!(calls_found(&path, "zzscript"), ["exec"]);
    assert_eq!(calls_found(&path, "zzoutput"), ["exec"]);
}
