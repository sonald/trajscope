//! 05 M6-1: redaction. Every fake secret here is put together at run time (or is a vendor's
//! documented example), so no real-looking token sits in the repository.

use serde_json::json;
use tscope_analysis::redact::{Kind, Redactor, VERSION, masked};

fn rep(c: char, n: usize) -> String {
    std::iter::repeat_n(c, n).collect()
}

/// A random-looking run of `n` characters (deterministic).
fn noise(n: usize, seed: u32) -> String {
    const A: &[u8] = b"aB3dE5gH7jK9mN2pQ4sT6vW8yZ0cF1hL";
    (0..n)
        .map(|i| A[((i as u32 * 7 + seed * 13 + (i as u32 * i as u32) % 11) % A.len() as u32) as usize] as char)
        .collect()
}

fn one(s: &str) -> (String, Vec<(&'static str, Kind)>) {
    let mut r = Redactor::new([]);
    let out = r.text(s, "测试");
    (out, r.changes().iter().map(|c| (c.rule, c.kind)).collect())
}

#[test]
fn known_shapes_are_found() {
    let cases = [
        (format!("key {}{}", "sk-ant-api03-", noise(40, 1)), "anthropic_key"),
        (format!("OPENAI={}{}", "sk-proj-", noise(40, 2)), "openai_key"),
        (format!("token {}{}", "ghp_", noise(36, 3)), "github_token"),
        (format!("{}{}", "github_pat_", noise(40, 4)), "github_token"),
        // AWS's documented example key id.
        ("aws AKIAIOSFODNN7EXAMPLE here".to_string(), "aws_access_key"),
        (format!("{}{}", "hf_", noise(34, 5)), "hf_token"),
        (format!("{}{}", "xoxb-", noise(30, 6)), "slack_token"),
        (format!("{}{}", "AIza", noise(35, 7)), "google_api_key"),
        (format!("{}{}", "sk_live_", noise(24, 8)), "stripe_key"),
        (format!("eyJ{}.eyJ{}.{}", noise(20, 9), noise(30, 10), noise(30, 11)), "jwt"),
        (format!("-----BEGIN RSA PRIVATE KEY-----\n{}\n-----END RSA PRIVATE KEY-----", noise(64, 12)), "private_key"),
        (format!("postgres://app:{}@db.internal:5432/x", noise(12, 13)), "url_password"),
        (format!("GET /cb?code=1&access_token={}&x=2", noise(24, 14)), "url_token"),
        (format!("Authorization: Bearer {}", noise(32, 15)), "bearer"),
        (format!("export DB_PASSWORD={}", noise(16, 16)), "named_secret"),
        (format!(r#"{{"client_secret": "{}"}}"#, noise(20, 17)), "named_secret"),
        ("ls /home/alice/work".to_string(), "home_user"),
        (r"C:\Users\Bob\proj".to_string(), "home_user"),
        ("cat ~/.claude/projects/-home-carol-src/x.jsonl".to_string(), "home_user"),
        ("mail dave.k@corp-mail.co.uk now".to_string(), "email"),
    ];
    for (text, rule) in cases {
        let (out, found) = one(&text);
        assert_eq!(found.iter().map(|f| f.0).collect::<Vec<_>>(), [rule], "{rule}: {found:?} in {out}");
        assert_ne!(out, text, "{rule}");
    }
}

/// Things that look random but are not secrets: ids, hashes, signatures, images, counts,
/// placeholders, names of variables.
#[test]
fn not_secrets() {
    let sig = format!("EqQBCkgIBRABGAIiQ{}", noise(300, 20).replace('-', "+"));
    let image = format!("data:image/png;base64,iVBORw0KGgo{}", noise(400, 21));
    let cases = [
        "id 0b0e0000-0000-4000-8000-000000000001".to_string(),
        "commit 3261ffa9c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f6".to_string(),
        format!("sha256 {}", rep('a', 32) + &rep('f', 32)),
        format!("toolu_01{}", noise(22, 22)),
        format!("msg_01{}", noise(22, 23)),
        sig,
        image,
        r#"{"input_tokens": 1234, "max_tokens": 4096}"#.to_string(),
        "cd /home/runner/work && ls /Users/user/x".to_string(),
        "password: ${DB_PASSWORD}".to_string(),
        r#"api_key = os.environ["ANTHROPIC_API_KEY"]"#.to_string(),
        "export ANTHROPIC_API_KEY".to_string(),
        "API_KEY=<your key here>".to_string(),
        "token = getToken()".to_string(),
        "secret: changeme123".to_string(),
        "git clone git@github.com:org/repo.git; mail a@example.com".to_string(),
        "Co-Authored-By: someone@test".to_string(),
        "use the task-runner-subcommand-flag-here".to_string(),
        "see sk-learn-style-pipeline-names-here ok".to_string(),
        "Co-Authored-By: Claude <noreply@anthropic.com>".to_string(),
        "systemctl start getty@tty1.service; open icon@2x.png; README@v2.md".to_string(),
        "/home/user1/x and [REDACTED_GITHUB_TOKEN_1]".to_string(),
    ];
    for text in cases {
        let (out, found) = one(&text);
        assert!(found.is_empty(), "{found:?} in {text:?} -> {out}");
    }
}

/// One export: the same value gets the same placeholder everywhere; a skipped one stays as it
/// was everywhere; what was changed is what the changes list says.
#[test]
fn one_export_one_placeholder_per_value() {
    let tok = format!("{}{}", "ghp_", noise(36, 30));
    let other = format!("{}{}", "ghp_", noise(36, 31));
    let mut r = Redactor::new([]);
    let a = r.text(&format!("push with {tok}"), "第 1 步");
    let b = r.text(&format!("again {tok} and {other} in /home/alice/x"), "第 2 步");
    assert_eq!(a, "push with [REDACTED_GITHUB_TOKEN_1]");
    assert_eq!(b, "again [REDACTED_GITHUB_TOKEN_1] and [REDACTED_GITHUB_TOKEN_2] in /home/user1/x");
    let changes = r.changes();
    assert_eq!(changes.len(), 3);
    assert_eq!((changes[0].count, changes[0].first_at.as_str()), (2, "第 1 步"));
    // What is shown of a value never shows it all.
    assert_eq!(changes[0].masked, masked(&tok));
    assert!(!changes[0].masked.contains(&tok[4..]));
    assert_eq!(masked(&tok), "ghp_…（40 个字符）");
    // The id does not depend on where or in which run it was found; skipping it keeps it.
    // (The user name in the path was taken in before the second token.)
    let id = changes.iter().find(|c| c.placeholder == "[REDACTED_GITHUB_TOKEN_2]").unwrap().id.clone();
    let mut again = Redactor::new([id.clone()]);
    let c = again.text(&format!("{other} then {tok}"), "别处");
    // Numbers go by the order found in this run; a skipped value keeps its number, so a preview
    // and the export over the same things number them alike.
    assert_eq!(c, format!("{other} then [REDACTED_GITHUB_TOKEN_2]"));
    let skipped: Vec<_> = again.changes().iter().map(|c| (c.id.clone(), c.skipped)).collect();
    assert_eq!(skipped, [(id, true), (changes[0].id.clone(), false)]);
    // Redacted text (and JSON) has nothing left to find.
    let mut v = json!({"accountUuid": "[REDACTED_ACCOUNT_1]", "u": "https://a:[REDACTED_URL_PASSWORD_1]@h/?token=[REDACTED_URL_TOKEN_1]"});
    let before = v.clone();
    let mut fourth = Redactor::new([]);
    fourth.json(&mut v, "x");
    assert_eq!((v, fourth.changes().len()), (before, 0));
    let mut third = Redactor::new([]);
    third.text(&b, "x");
    assert!(third.changes().is_empty(), "{:?}", third.changes());
    assert_eq!(VERSION, 1);
}

/// A user name learnt from a path is also replaced in Claude Code's folder names, and a folder
/// name alone is enough.
#[test]
fn user_names_in_folder_names() {
    let mut r = Redactor::new([]);
    assert_eq!(r.text("cwd /home/al-ice/work", "a"), "cwd /home/user1/work");
    assert_eq!(r.text("projects/-home-al-ice-work/s.jsonl", "b"), "projects/-home-user1-work/s.jsonl");
    assert_eq!(r.text("-Users-erin-code-x", "c"), "-Users-user2-code-x");
    assert_eq!(r.changes().iter().map(|c| c.count).collect::<Vec<_>>(), [2, 1]);
}

/// JSON: every string, keys too; whole values by their key; numbers and order untouched.
#[test]
fn json_values() {
    let key = noise(24, 40);
    let mut v = json!({
        "cwd": "/home/alice/w",
        "message": {"content": [{"type": "text", "text": "hi dave.k@corp-mail.co.uk"}]},
        "apiKey": key,
        "accountUuid": "0b0e0000-0000-4000-8000-00000000abcd",
        "files": {"/home/alice/w/a.rs": {"lines": 3}},
        "usage": {"input_tokens": 12, "cache_read_input_tokens": 7},
        "token_type": "bearer",
    });
    let mut r = Redactor::new([]);
    r.json(&mut v, "第 3 行");
    assert_eq!(
        v,
        json!({
            "cwd": "/home/user1/w",
            "message": {"content": [{"type": "text", "text": "hi [REDACTED_EMAIL_1]"}]},
            "apiKey": "[REDACTED_NAMED_SECRET_1]",
            "accountUuid": "[REDACTED_ACCOUNT_1]",
            "files": {"/home/user1/w/a.rs": {"lines": 3}},
            "usage": {"input_tokens": 12, "cache_read_input_tokens": 7},
            "token_type": "bearer",
        })
    );
    let kinds: Vec<_> = r.changes().iter().map(|c| c.kind).collect();
    assert!(kinds.contains(&Kind::User) && kinds.contains(&Kind::Email) && kinds.contains(&Kind::Account));
}

/// A secret may hold a `/` (base64): only values that look like paths or URLs are let go.
#[test]
fn secrets_with_a_slash() {
    let mut r = Redactor::new([]);
    let line = "aws_secret_access_key=wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
    let mut v = json!({"aws_secret_access_key": "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY"});
    r.json(&mut v, "a");
    assert_eq!(v["aws_secret_access_key"], "[REDACTED_NAMED_SECRET_1]");
    assert!(!r.text(line, "b").contains("wJalr"), "{line}");
    let mut v = json!({"token_path": "/run/secrets/x9Kd2", "secret_url": "https://h.io/a9Zk3x"});
    let before = v.clone();
    Redactor::new([]).json(&mut v, "c");
    assert_eq!(v, before);
}

/// As text: the same strings change as with [`Redactor::json`], and nothing else does: key
/// order, spacing and escapes stay.
#[test]
fn json_text_keeps_the_rest() {
    let key = noise(24, 41);
    let doc = format!(
        r#"{{"z":1, "cwd" : "/home/alice/w","apiKey":"{key}","list":["a\"b", {{"accountUuid":"0b0e0000-0000-4000-8000-00000000abcd"}}],"/home/alice/k":{{"lines":3}},"esc":"\u00e9 \n"}}"#
    );
    let mut r = Redactor::new([]);
    let out = r.json_text(&doc, "x").unwrap();
    assert!(out.starts_with(r#"{"z":1, "cwd" : "/home/user1/w","apiKey":"[REDACTED_NAMED_SECRET_1]","list":["a\"b", {"accountUuid":"[REDACTED_ACCOUNT_1]"}],"/home/user1/k""#), "{out}");
    assert!(out.ends_with(r#""esc":"\u00e9 \n"}"#), "{out}");
    let mut v: serde_json::Value = serde_json::from_str(&doc).unwrap();
    let mut r2 = Redactor::new([]);
    r2.json(&mut v, "x");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&out).unwrap(), v);
    let rules = |r: &Redactor| {
        // Not `field`: the first place a value is met depends on the order keys are gone over.
        let mut x: Vec<_> = r.changes().iter().map(|c| (c.rule, c.count)).collect();
        x.sort();
        x
    };
    assert_eq!(rules(&r), rules(&r2));
    assert!(Redactor::new([]).json_text("not json", "x").is_none());
    assert!(Redactor::new([]).json_text(r#"{"a":"#, "x").is_none());
}

#[test]
fn fields_shown_only_when_names() {
    use tscope_analysis::redact::shown_field;
    assert_eq!(shown_field("apiKey"), "apiKey");
    assert_eq!(shown_field("/home/user1/k"), "（键）");
    assert_eq!(shown_field("a b"), "（键）");
}

/// A user name once seen in a home path is replaced wherever it stands as a word.
#[test]
fn a_known_user_name_in_text() {
    let mut r = Redactor::new([]);
    assert_eq!(r.text("cd /home/alice/w", "a"), "cd /home/user1/w");
    assert_eq!(r.text("推送 alice 的分支，Alice 说的，给alice发。", "b"), "推送 user1 的分支，user1 说的，给user1发。");
    assert_eq!(r.text("I am alice. (alice)", "b"), "I am user1. (user1)");
    // Part of a word, a name, a version or a host: left.
    let left = "malice alice_x alice2 alice-terminal 1.0+alice3 dde.alice.org /opt/alice x-alice";
    assert_eq!(r.text(left, "c"), left);
    // Part of an e-mail address: the whole address goes.
    for e in ["alice@corp-mail.co.uk", "alice.smith@corp-mail.co.uk", "bob@alice.io"] {
        let out = r.text(&format!("mail {e} now"), "d");
        assert!(out.starts_with("mail [REDACTED_EMAIL_") && out.ends_with("] now"), "{e} → {out}");
    }
    // A rule of its own: skipped without the paths.
    let word = r.changes().iter().find(|c| c.rule == "user_word").unwrap().clone();
    assert_eq!(word.placeholder, "user1");
    let mut r2 = Redactor::new([word.id.clone()]);
    assert_eq!(r2.text("/home/alice/w alice", "e"), "/home/user1/w alice");
    // Two letters: only in paths.
    let mut r = Redactor::new([]);
    r.text("/home/jo/w", "a");
    assert_eq!(r.text("jo said", "b"), "jo said");
}

/// Learned first, a name is replaced before its home path is met; a name learned but never
/// met is not listed.
#[test]
fn learned_before_met() {
    let mut r = Redactor::new([]);
    r.learn("cwd /home/alice/w", "a");
    r.learn("cwd /home/bob/w", "a");
    assert_eq!(r.text("alice 说", "b"), "user1 说");
    let c = r.changes();
    assert_eq!(c.len(), 1);
    assert_eq!((c[0].placeholder.as_str(), c[0].count), ("user1", 1));
}
