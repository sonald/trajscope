//! M2-2: reading a file in two parts, the second from where the first stopped, gives what
//! reading it at once gives.

use std::path::{Path, PathBuf};

use tscope_adapters::claude_code::{parse, parse_from};

fn fixtures() -> Vec<(PathBuf, bool)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/claude_code");
    let mut out: Vec<(PathBuf, bool)> = ["basic", "messy", "rounds", "0b0e0000-0000-4000-8000-000000000003"]
        .iter()
        .map(|n| (dir.join(format!("{n}.jsonl")), false))
        .collect();
    out.push((dir.join("0b0e0000-0000-4000-8000-000000000003/subagents/agent-a5f3c2e1.jsonl"), true));
    out
}

fn json(t: &tscope_model::Trajectory) -> serde_json::Value {
    serde_json::to_value(t).unwrap()
}

/// Cut after every complete line: part one is read from the start, part two from where it
/// stopped, then joined.
#[test]
fn two_parts_read_like_one() {
    for (path, sub) in fixtures() {
        let bytes = std::fs::read(&path).unwrap();
        let whole = json(&parse(&path, &bytes, sub));
        let cuts: Vec<usize> = bytes.iter().enumerate().filter(|(_, b)| **b == b'\n').map(|(i, _)| i + 1).collect();
        assert!(cuts.len() > 3, "{}", path.display());
        for &cut in std::iter::once(&0).chain(&cuts) {
            let (mut t, r) = parse_from(&path, &bytes[..cut], sub, None);
            let (d, r2) = parse_from(&path, &bytes[cut..], sub, Some(&r));
            assert_eq!(r.offset as usize, cut);
            assert_eq!(r2.offset as usize, bytes.len());
            t.extend(d);
            assert_eq!(json(&t), whole, "{} cut at byte {cut}", path.display());
        }
    }
}

/// Many small parts, as a followed file grows a line at a time.
#[test]
fn line_by_line_reads_like_one() {
    for (path, sub) in fixtures() {
        let bytes = std::fs::read(&path).unwrap();
        let whole = json(&parse(&path, &bytes, sub));
        let (mut t, mut r) = parse_from(&path, &[], sub, None);
        let mut at = 0;
        while at < bytes.len() {
            let end = bytes[at..].iter().position(|&b| b == b'\n').map_or(bytes.len(), |i| at + i + 1);
            let (d, next) = parse_from(&path, &bytes[at..end], sub, Some(&r));
            t.extend(d);
            r = next;
            at = end;
        }
        assert_eq!(json(&t), whole, "{}", path.display());
    }
}

/// Split responses with usage, an advisor's usage, results that come after other calls,
/// titles set late, a line that is not JSON: cut everywhere.
#[test]
fn split_responses_and_late_results_survive_any_cut() {
    let u = r#""usage":{"input_tokens":10,"output_tokens":40,"cache_read_input_tokens":500,"cache_creation_input_tokens":7}"#;
    let adv = r#""usage":{"input_tokens":1,"output_tokens":2,"iterations":[{"type":"message","input_tokens":1,"output_tokens":2},{"type":"advisor_message","model":"big-1","input_tokens":900,"output_tokens":30}]}"#;
    let lines = [
        r#"{"type":"user","sessionId":"s9","cwd":"/w","timestamp":"2026-01-01T00:00:00Z","message":{"content":"go"}}"#.to_string(),
        format!(r#"{{"type":"assistant","timestamp":"2026-01-01T00:00:01Z","message":{{"id":"m1","model":"x-1",{u},"content":[{{"type":"thinking","thinking":"","signature":"abc"}}]}}}}"#),
        format!(r#"{{"type":"assistant","timestamp":"2026-01-01T00:00:02Z","message":{{"id":"m1","model":"x-1",{u},"content":[{{"type":"text","text":"ok"}}]}}}}"#),
        format!(r#"{{"type":"assistant","timestamp":"2026-01-01T00:00:03Z","message":{{"id":"m1","model":"x-1",{u},"content":[{{"type":"tool_use","id":"t1","name":"Bash","input":{{"command":"ls"}}}}]}}}}"#),
        format!(r#"{{"type":"assistant","timestamp":"2026-01-01T00:00:04Z","message":{{"id":"m1","model":"x-1",{u},"content":[{{"type":"tool_use","id":"t2","name":"Agent","input":{{"description":"dig"}}}}]}}}}"#),
        r#"{"type":"ai-title","aiTitle":"first title"}"#.to_string(),
        r#"{"type":"user","timestamp":"2026-01-01T00:00:09Z","message":{"content":[{"type":"tool_result","tool_use_id":"t2","content":"done\nagentId: a77"}]}}"#.to_string(),
        r#"not json"#.to_string(),
        r#"{"type":"user","timestamp":"2026-01-01T00:00:10Z","toolUseResult":{"structuredPatch":[{"lines":["+a","-b","+c"]}]},"message":{"content":[{"type":"tool_result","tool_use_id":"t1","is_error":true,"content":"Exit code 2"}]}}"#.to_string(),
        r#"{"type":"user","timestamp":"2026-01-01T00:00:11Z","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"again"}]}}"#.to_string(),
        format!(r#"{{"type":"assistant","timestamp":"2026-01-01T00:00:12Z","message":{{"id":"m2","model":"x-1",{adv},"content":[{{"type":"text","text":"a"}}]}}}}"#),
        format!(r#"{{"type":"assistant","timestamp":"2026-01-01T00:00:13Z","message":{{"id":"m2","model":"x-1",{adv},"content":[{{"type":"text","text":"b"}}]}}}}"#),
        r#"{"type":"custom-title","customTitle":"mine"}"#.to_string(),
        r#"{"type":"assistant","timestamp":"2026-01-01T00:00:14Z","message":{"content":[{"type":"text","text":"no id"}]}}"#.to_string(),
        format!(r#"{{"type":"assistant","timestamp":"2026-01-01T00:00:15Z","message":{{"id":"m3",{u},"content":[{{"type":"tool_use","id":"t3","name":"Read","input":{{"file_path":"a.rs"}}}}]}}}}"#),
        r#"{"type":"cost-state","totalCostUSD":1.5}"#.to_string(),
        r#"{"type":"user","timestamp":"2026-01-01T00:00:16Z","message":{"content":"next"}}"#.to_string(),
    ];
    let body = lines.join("\n") + "\n";
    let bytes = body.as_bytes();
    let path = Path::new("/x/s9.jsonl");
    let whole_t = parse(path, bytes, false);
    assert_eq!(whole_t.model_calls[0].records, 4);
    assert_eq!(whole_t.title.as_deref(), Some("mine"));
    let whole = json(&whole_t);
    let cuts: Vec<usize> = bytes.iter().enumerate().filter(|(_, b)| **b == b'\n').map(|(i, _)| i + 1).collect();
    for (i, &a) in cuts.iter().enumerate() {
        for &b in &cuts[i..] {
            // Three parts: [0, a), [a, b), [b, end).
            let (mut t, r1) = parse_from(path, &bytes[..a], false, None);
            let (d1, r2) = parse_from(path, &bytes[a..b], false, Some(&r1));
            let (d2, _) = parse_from(path, &bytes[b..], false, Some(&r2));
            t.extend(d1);
            t.extend(d2);
            assert_eq!(json(&t), whole, "cut at {a} and {b}");
        }
    }
}

/// An Edit whose result has no patch and is read after the checkpoint: the line counts from the
/// call's input stand, in the part read and in the joined whole.
#[test]
fn an_edit_split_from_its_result_keeps_its_counts() {
    let lines = [
        r#"{"type":"user","uuid":"u1","sessionId":"s","timestamp":"2026-12-12T10:00:00Z","message":{"role":"user","content":"改一下"}}"#,
        r#"{"type":"assistant","uuid":"u2","sessionId":"s","timestamp":"2026-12-12T10:00:01Z","message":{"id":"m1","role":"assistant","model":"claude-synthetic-1","content":[{"type":"tool_use","id":"t1","name":"Edit","input":{"file_path":"/w/a.rs","old_string":"a\nb","new_string":"c"}}]}}"#,
        r#"{"type":"user","uuid":"u3","sessionId":"s","timestamp":"2026-12-12T10:00:02Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]}}"#,
    ];
    let body = lines.join("\n") + "\n";
    let bytes = body.as_bytes();
    let path = Path::new("/x/s.jsonl");
    let whole = parse(path, bytes, false);
    let counts = |t: &tscope_model::Trajectory| {
        t.events.iter().find_map(|e| match &e.kind {
            tscope_model::EventKind::ToolCall(c) => Some((c.lines_added, c.lines_removed)),
            _ => None,
        })
    };
    assert_eq!(counts(&whole), Some((Some(1), Some(2))));
    let cut = lines[0].len() + lines[1].len() + 2;
    let (mut t, r) = parse_from(path, &bytes[..cut], false, None);
    let (d, _) = parse_from(path, &bytes[cut..], false, Some(&r));
    let carried = &d.earlier_calls[0].call;
    assert_eq!((carried.lines_added, carried.lines_removed), (Some(1), Some(2)));
    t.extend(d);
    assert_eq!(json(&t), json(&whole));
}
