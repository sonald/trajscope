//! 05 M6-1: `tscope redact` over a JSONL file: what the preview lists is what the file written
//! has changed; lines stay lines, JSON stays JSON, and nothing is left to find.

use fixtures_gen::{START, Session};
use tscope_service::redact::{counts, dump, file};

#[test]
fn a_file_redacted_as_previewed() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("s.jsonl");
    let tok = format!("{}{}", "ghp_", "aB3dE5gH7jK9mN2pQ4sT6vW8yZ0cF1hLqq");
    let lines = [
        format!(r#"{{"type":"user","cwd":"/home/alice/w","message":{{"content":"push with {tok}"}}}}"#),
        "not json: /home/alice/notes".to_string(),
        format!(
            r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"done, {tok}"}}]}},"accountUuid":"0b0e0000-0000-4000-8000-00000000abcd"}}"#
        ),
    ];
    std::fs::write(&p, lines.join("\n") + "\n").unwrap();
    let (body, changes) = file(&p, &[]).unwrap();
    let out: Vec<&str> = body.lines().collect();
    assert_eq!(out.len(), 3);
    assert!(body.ends_with('\n'));
    assert!(
        serde_json::from_str::<serde_json::Value>(out[0]).is_ok()
            && serde_json::from_str::<serde_json::Value>(out[2]).is_ok()
    );
    let all = body.clone();
    assert!(!all.contains(&tok) && !all.contains("alice") && !all.contains("abcd"), "{all}");
    assert_eq!(out[1], "not json: /home/user1/notes");
    // Each change's placeholder appears as often as it was counted.
    for c in &changes {
        assert_eq!(all.matches(&c.placeholder).count(), c.count, "{c:?}");
    }
    let text = dump(&changes);
    assert!(text.starts_with("脱敏规则第 1 版：找到 3 处要改的"), "{text}");
    assert!(!text.contains(&tok) && !text.contains("alice"), "{text}");
    assert!(text.contains("不会找出"), "{text}");
    assert!(!counts(&changes).contains("ghp_"));
    // Skipped: left as it was, and said so.
    let id = changes.iter().find(|c| c.rule == "github_token").unwrap().id.clone();
    let (out2, changes2) = file(&p, std::slice::from_ref(&id)).unwrap();
    assert!(out2.contains(&tok));
    assert!(dump(&changes2).contains("跳过"));
    // Written, nothing left to find.
    let red = dir.path().join("r.jsonl");
    std::fs::write(&red, &body).unwrap();
    assert!(file(&red, &[]).unwrap().1.is_empty());
}

/// Only strings change: keys keep their order and the bytes around them stay, so the adapter
/// reads the redacted file as the same events, on the same lines, with the same seq (labels and
/// cites point at seq). The last, unfinished line stays unfinished.
#[test]
fn the_adapter_reads_the_same_events() {
    let tok = format!("{}{}", "ghp_", "aB3dE5gH7jK9mN2pQ4sT6vW8yZ0cF1hLqq");
    let mut s = Session::new("0b0e0000-0000-4000-8000-0000000000ee", "/home/alice/proj", START);
    s.chain().title("t").prompt(&format!("用 {tok} 推送，邮件发 dave.k@corp-mail.co.uk"));
    s.thinking(40).text("先看看。");
    s.read("/home/alice/proj/src/a.rs", 30).edit("/home/alice/proj/src/a.rs", 3, 1);
    s.bash("git push", "Push", "remote: https://bot:pa55W0rdX9@git.corp-mail.co.uk/r.git\n", 0);
    s.compact("auto", 120_000).prompt("继续").cargo_test(3, 1).away(30, "离开");
    s.unknown("weird").broken().text("好了").half_line();
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("s.jsonl");
    std::fs::write(&p, s.finish()).unwrap();
    let (body, changes) = file(&p, &[]).unwrap();
    assert!(
        !body.contains(&tok) && !body.contains("alice") && !body.contains("dave.k") && !body.contains("pa55W0rd"),
        "{body}"
    );
    assert!(changes.len() >= 4, "{changes:?}");
    let original = std::fs::read_to_string(&p).unwrap();
    assert_eq!(body.lines().count(), original.lines().count());
    assert!(!body.ends_with('\n') && !original.ends_with('\n'));
    // A line nothing was found in is byte for byte the same.
    let same = original.lines().zip(body.lines()).filter(|(a, b)| a == b).count();
    assert!(same > 0);
    for (a, b) in original.lines().zip(body.lines()) {
        if !a.contains("alice") && !a.contains(&tok) && !a.contains("dave.k") && !a.contains("pa55") {
            assert_eq!(a, b);
        }
    }
    let red = dir.path().join("r.jsonl");
    std::fs::write(&red, &body).unwrap();
    let shape = |path: &std::path::Path| {
        let t = tscope_adapters::claude_code::read_file(path, false).unwrap();
        t.events.iter().map(|e| (e.seq, std::mem::discriminant(&e.kind), e.span.line)).collect::<Vec<_>>()
    };
    let (a, b) = (shape(&p), shape(&red));
    assert!(a.len() > 10, "{}", a.len());
    assert_eq!(a, b);
}
