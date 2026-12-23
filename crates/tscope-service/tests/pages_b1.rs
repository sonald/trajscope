//! design/v4 B1: the 改动 page (files by folder, each change and what came right after it, the
//! changes taken together) and the 原文 page (every line of the file, one row each). Synthetic
//! sessions only.

use tscope_service::changes::DiffBlock;
use tscope_service::nav::{Page, ReaderNav};
use tscope_service::open;
use tscope_service::raw::RawKind;

fn nav_of(fixtures: Vec<fixtures_gen::Fixture>, name: &str) -> (tempfile::TempDir, ReaderNav) {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures).unwrap();
    let n = ReaderNav::new(open(&dir.path().join(name)).unwrap(), false, 0);
    (dir, n)
}

fn keys(n: &mut ReaderNav, ks: &str) {
    for k in ks.split_whitespace() {
        n.key(k);
    }
}

#[test]
fn changes_by_folder_with_what_came_after() {
    let (_d, mut n) = nav_of(fixtures_gen::strip(), "strip.jsonl");
    let c = n.changes_shared();
    let dirs: Vec<&str> = c.files.iter().map(|f| f.dir.as_str()).collect();
    // Folders stay together, in the order of their most changed file.
    let mut seen: Vec<&str> = Vec::new();
    for d in &dirs {
        if seen.last() != Some(d) {
            assert!(!seen.contains(d), "{d} split in {dirs:?}");
            seen.push(d);
        }
    }
    let m = c.files.iter().find(|f| f.sum.path == "src/config/mod.rs").expect("mod.rs changed");
    assert_eq!(m.name, "mod.rs");
    // Its first change in turn 2 is followed by a build that passes and a test that fails:
    // the test is what checked it.
    let first = m.changes.iter().find(|v| v.change.turn == 2).unwrap();
    let after = first.after.as_ref().expect("checked right away");
    assert_eq!((after.what.as_str(), after.result.as_str(), after.failed), ("cargo test -p config", "1 项失败", true));
    assert!(first.ts.is_some());
    assert!(!first.places.is_empty());
    for v in &m.changes {
        for &(a, b) in &v.places {
            assert!((0.0..=1.0).contains(&a) && a <= b && b <= 1.0, "{:?}", v.places);
        }
    }
    // Taken together: the records chain (each change's file before is the last one's after).
    let net = m.net.as_ref().expect("Claude Code records chain");
    assert!(net.added + net.removed > 0);
    assert!(net.blocks.iter().any(|b| matches!(b, DiffBlock::Change { .. })));
    assert_eq!(m.counts(), (net.added, net.removed));
    // A new file is all added.
    let layers = c.files.iter().find(|f| f.sum.path == "src/config/layers.rs").unwrap();
    assert_eq!(layers.net.as_ref().map(|x| x.removed), Some(0));

    // Tab between the columns, j picks a change, Enter opens it in the conversation.
    n.key("3");
    assert_eq!(n.page, Page::Changes);
    let at = c.files.iter().position(|f| f.sum.path == "src/config/mod.rs").unwrap();
    n.show_file("src/config/mod.rs");
    assert_eq!(n.changes_file, at);
    assert_eq!(n.changes_shown().map(|s| s.1), Some("合起来看".to_string()));
    keys(&mut n, "tab j");
    assert_eq!((n.changes_col, n.changes_item), (1, 1));
    assert_eq!(n.changes_shown().map(|s| s.1), Some(m.changes[0].change.place()));
    // The strip marks each of the file's changes.
    assert_eq!(n.strip_marks().len(), m.changes.len());
    n.key("c");
    let copied = n.take_copied().expect("c copies the diff");
    assert!(copied.text.starts_with("--- a/src/config/mod.rs"));
    n.key("enter");
    assert_eq!(n.page, Page::Convo);
    assert!(n.selected().is_some());
    n.key("backspace");
    assert_eq!(n.page, Page::Changes);
}

#[test]
fn every_line_of_the_file_is_a_row() {
    let (_d, mut n) = nav_of(fixtures_gen::strip(), "strip.jsonl");
    let lines = n.raw_lines().unwrap();
    let body = &fixtures_gen::strip()[0].body;
    assert_eq!(lines.len() as usize, body.lines().count());
    let rows = n.raw_rows(1, lines.len());
    assert_eq!(rows.len() as u32, lines.len());
    assert!(
        rows.iter().any(|r| r.kind == RawKind::Fail && r.text.starts_with("结果 · 退出码")),
        "a failed test result"
    );
    assert!(rows.iter().any(|r| r.kind == RawKind::Model && r.text.starts_with("调用 Bash · cargo test")));
    assert!(rows.iter().all(|r| !r.size.is_empty()));
    let column = lines.column(&n.traj, 50);
    assert_eq!(column.len(), 50);
    assert!(column.iter().any(|c| c.0 == RawKind::Fail));

    // From a failed step, o opens its line; j goes on line by line and the step follows.
    n.key("2");
    n.key("n");
    let step = n.selected().unwrap();
    n.key("o");
    assert_eq!(n.page, Page::Raw);
    let line = n.raw_line.unwrap();
    let v = n.raw().unwrap().unwrap();
    assert_eq!(v.span.line, line);
    assert_eq!(v.values.len(), v.rows.len());
    keys(&mut n, "j");
    assert_eq!(n.raw_line, Some(line + 1));
    // The next line is that step's result, and says so.
    assert!(n.raw_what().ends_with("的结果"), "{}", n.raw_what());
    assert_eq!(n.selected(), Some(step));
    let v = n.raw().unwrap().unwrap();
    assert!(v.values.iter().zip(&v.rows).any(|((_, bad), r)| *bad && r.label == "is_error"));
    n.key("tab");
    assert!(n.raw_source);
    n.key("c");
    assert!(n.take_copied().unwrap().text.starts_with('{'));
    assert_eq!(n.strip_marks().len(), 1);
}
