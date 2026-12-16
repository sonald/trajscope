//! 06 M6-3: one trajectory as a static HTML page. Synthetic sessions only.

use fixtures_gen::{Fixture, START, Session};
use tscope_service::html::{HtmlOpts, render, unsafe_part};

fn write(dir: &std::path::Path, name: &str, body: String) -> std::path::PathBuf {
    fixtures_gen::write_all(dir, &[Fixture { path: name.into(), body }]).unwrap();
    dir.join(name)
}

#[test]
fn basic_page() {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures_gen::basic()).unwrap();
    let r = render(&dir.path().join("basic.jsonl"), &HtmlOpts::default()).unwrap();
    assert_eq!(unsafe_part(&r.html), None);
    assert!(r.html.contains("Content-Security-Policy") && r.html.contains("default-src 'none'"));
    assert!(r.changes.is_empty());
    // The style sheet is the same on every page; the snapshot holds what follows it.
    let body = r.html.split("</style>").nth(1).unwrap();
    insta::assert_snapshot!(body);
}

/// Anything in the trajectory is text: tags in prompts, replies and tool output are shown, not
/// run or loaded.
#[test]
fn hostile_content_stays_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::new("h", "/w", START);
    s.title("<script>alert(1)</script>");
    s.prompt("看看 <img src=https://example.invalid/x.png onerror=alert(1)> 和 <a href=\"javascript:x\">链接</a>");
    s.text("</pre></section><script>fetch('https://example.invalid')</script><style>body{background:url(https://example.invalid)}</style>");
    s.bash(
        "cat x.html",
        "<iframe src=//example.invalid>",
        "<svg onload=alert(1)><link rel=stylesheet href=https://example.invalid/a.css>\n\u{1b}[31mred\u{0}",
        1,
    );
    s.write_text("/w/page.html", None, "<base href=https://example.invalid/>\n<meta http-equiv=refresh content=0>\n");
    let path = write(dir.path(), "h.jsonl", s.finish());
    for redact in [false, true] {
        let r = render(&path, &HtmlOpts { redact, ..Default::default() }).unwrap();
        assert_eq!(unsafe_part(&r.html), None, "redact={redact}");
        assert!(!r.html.contains("<script") && !r.html.contains("<img") && !r.html.contains("<iframe"));
        assert!(r.html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(r.html.contains("&lt;img src=https://example.invalid/x.png onerror=alert(1)&gt;"));
        assert!(r.html.contains("&lt;base href=https://example.invalid/&gt;"));
        // One <style>, ours, and nothing after the escaped one in the reply.
        assert_eq!(r.html.matches("<style>").count(), 1);
        // Control characters are shown, not passed through.
        assert!(!r.html.contains('\u{1b}') && !r.html.contains('\u{0}'));
    }
    // The check itself finds what it is meant to.
    for bad in [
        "<p><script>x</script></p>",
        "<p><img src=x></p>",
        "<p onclick=x>",
        "<a href=\"https://x\">",
        "<meta http-equiv=refresh content=0>",
        "<style>a{background:url(https://x)}</style>",
        "<div style=\"x\">",
    ] {
        assert!(unsafe_part(bad).is_some(), "{bad}");
    }
}

#[test]
fn redaction_reaches_every_part() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::new("r", "/home/alice/proj", START);
    s.title("修 /home/alice/proj 的测试");
    s.prompt("密钥是 sk-ant-api03-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA，邮件发 alice@corp-mail.net");
    s.read("/home/alice/proj/src/lib.rs", 3);
    s.bash("ls /home/alice", "List", "export GITHUB_TOKEN=ghp_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n", 0);
    s.write_text("/home/alice/proj/notes.md", None, "alice 的笔记\n令牌 ghp_BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB\n");
    // A key block spans lines: in the 改动 page each line alone matches nothing.
    s.write_text(
        "/home/alice/proj/key.pem",
        None,
        "-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASC\nBKcwggSjAgEAAoIBAQC7VJTUt9Us8cKj\nMzEfYyjiWA4R4/M2bS1GB4t7NXp98C3S\n-----END PRIVATE KEY-----\n",
    );
    s.text("换成 ghp_CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC 了");
    let path = write(dir.path(), "r.jsonl", s.finish());

    let r = render(&path, &HtmlOpts { redact: true, ..Default::default() }).unwrap();
    for leak in [
        "/home/alice",
        "alice",
        "sk-ant-api03",
        "ghp_AAAA",
        "ghp_BBBB",
        "ghp_CCCC",
        "alice@corp-mail.net",
        "BKcwggSjAgEAAoIBAQC7VJTUt9Us8cKj",
        "MIIEvQIBADANBgkqhkiG9w0BAQEFAASC",
    ] {
        assert!(!r.html.contains(leak), "{leak} left in the page");
    }
    assert!(r.html.contains("REDACTED_PRIVATE_KEY"));
    assert!(r.html.contains("脱敏规则"));
    assert!(!r.changes.is_empty());
    assert_eq!(unsafe_part(&r.html), None);

    let plain = render(&path, &HtmlOpts::default()).unwrap();
    assert!(plain.html.contains("/home/alice") && plain.html.contains("没有脱敏"));
    assert!(plain.changes.is_empty());

    // A skipped change (by id, as the preview lists it) is left as it was.
    let email = r.changes.iter().find(|c| c.rule == "email").unwrap().id.clone();
    let kept = render(&path, &HtmlOpts { redact: true, skip: vec![email], ..Default::default() }).unwrap();
    assert!(kept.html.contains("alice@corp-mail.net") && !kept.html.contains("/home/alice"));
}

/// Long tool output is cut in the page, and says how much.
#[test]
fn long_output_is_capped() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::new("l", "/w", START);
    s.prompt("跑");
    let long: String = (0..20_000).map(|i| format!("line {i}\n")).collect();
    s.bash("./big.sh", "Big", &long, 0);
    let path = write(dir.path(), "l.jsonl", s.finish());
    let r = render(&path, &HtmlOpts::default()).unwrap();
    assert!(r.html.contains("line 0\n") && r.html.contains("line 19999") && !r.html.contains("line 10000\n"));
    assert!(r.html.contains("中间省略了"));
    assert!(r.html.len() < long.len());
}

/// Inside a subagent the reader shows that subagent's file; its path is what the reader's sheet
/// exports, and its page says whose turns they are.
#[test]
fn a_subagent_is_its_own_page() {
    let dir = tempfile::tempdir().unwrap();
    let fx = fixtures_gen::subagent();
    fixtures_gen::write_all(dir.path(), &fx).unwrap();
    let main = dir.path().join(&fx[0].path);
    let t = tscope_service::open(&main).unwrap();
    let sub = &t.subagents.first().unwrap().trajectory;
    let sub_path = std::path::PathBuf::from(&sub.path);
    assert_eq!(sub_path, dir.path().join(&fx[1].path));
    let r = render(&sub_path, &HtmlOpts::default()).unwrap();
    assert!(r.html.contains("主代理"));
    assert_eq!(unsafe_part(&r.html), None);
}
