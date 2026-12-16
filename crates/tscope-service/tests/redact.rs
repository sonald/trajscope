//! 05 M6-1: `tscope redact` over a JSONL file: what the preview lists is what the file written
//! has changed; lines stay lines, JSON stays JSON, and nothing is left to find.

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
    let (out, changes) = file(&p, &[]).unwrap();
    assert_eq!(out.len(), 3);
    assert!(
        serde_json::from_str::<serde_json::Value>(&out[0]).is_ok()
            && serde_json::from_str::<serde_json::Value>(&out[2]).is_ok()
    );
    let all = out.join("\n");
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
    assert!(out2.join("\n").contains(&tok));
    assert!(dump(&changes2).contains("跳过"));
    // Written, nothing left to find.
    let red = dir.path().join("r.jsonl");
    std::fs::write(&red, out.join("\n") + "\n").unwrap();
    assert!(file(&red, &[]).unwrap().1.is_empty());
}
