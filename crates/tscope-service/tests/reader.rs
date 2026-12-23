//! Reader view model on synthetic sessions (05 M1-3, M1-4, M1-5). Never reads a real session.

use std::path::{Path, PathBuf};

use fixtures_gen::{Fixture, START, Session};
use tscope_model::Trajectory;
use tscope_service::detail::{OUTPUT_HEAD_LINES, OUTPUT_MORE_LINES, OUTPUT_TAIL_LINES, raw_view, step_detail};
use tscope_service::dump::{DumpOpts, dump};
use tscope_service::reader::{
    Block, HighlightKind, ROUND_THRESHOLD, ReaderModel, StepStatus, StepVm, TurnVm, turn_counts,
};
use tscope_service::{ReaderOpts, Rules, build, is_subagent_path, open};

struct Opened {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

fn write(fixtures: Vec<Fixture>) -> Opened {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("proj");
    fixtures_gen::write_all(&root, &fixtures).unwrap();
    Opened { _dir: dir, root }
}

fn open_one(o: &Opened, name: &str) -> Trajectory {
    open(&o.root.join(name)).unwrap()
}

fn model(t: &Trajectory, opts: &ReaderOpts) -> ReaderModel {
    build(t, &Rules::builtin(), opts)
}

/// Every step in a turn, in order, wherever the fold put it.
fn steps(t: &TurnVm) -> Vec<&StepVm> {
    fn walk<'a>(b: &'a Block, out: &mut Vec<&'a StepVm>) {
        match b {
            Block::Step(s) => out.push(s),
            Block::Reads { steps, .. } => out.extend(steps),
            Block::Segment(s) => s.items.iter().for_each(|b| walk(b, out)),
            Block::Round(r) => r.blocks.iter().for_each(|b| walk(b, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    t.blocks.iter().for_each(|b| walk(b, &mut out));
    out
}

fn segments(t: &TurnVm) -> Vec<(&'static str, usize, bool)> {
    fn walk(b: &Block, out: &mut Vec<(&'static str, usize, bool)>) {
        match b {
            Block::Segment(s) => out.push((s.activity, s.n_steps, s.expanded)),
            Block::Round(r) => r.blocks.iter().for_each(|b| walk(b, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    t.blocks.iter().for_each(|b| walk(b, &mut out));
    out
}

#[test]
fn steps_are_numbered_per_turn_from_one() {
    let o = write(fixtures_gen::basic());
    let m = model(&open_one(&o, "basic.jsonl"), &ReaderOpts::default());
    assert_eq!(m.turns.len(), 3);
    assert_eq!(m.n_steps, 12);
    for t in &m.turns {
        let ns: Vec<usize> = steps(t).iter().map(|s| s.n).collect();
        assert_eq!(ns, (1..=t.n_steps).collect::<Vec<_>>(), "turn {}", t.index);
    }
}

#[test]
fn segments_follow_activity_and_failure() {
    let o = write(fixtures_gen::basic());
    let m = model(&open_one(&o, "basic.jsonl"), &ReaderOpts::default());
    let t1 = &m.turns[0];
    // look, edit, test ✗, debug (look after a failure), edit, test ✓
    let acts: Vec<&str> = segments(t1).iter().map(|s| s.0).collect();
    assert_eq!(acts, ["查看", "修改", "验证", "排查", "修改", "验证"]);
    // Only the failed segment is open by default (03 §5.3).
    let open: Vec<bool> = segments(t1).iter().map(|s| s.2).collect();
    assert_eq!(open, [false, false, true, false, false, false]);
    assert_eq!(t1.tags, ["测试失败 1 次，已修复"]);
    assert!(!t1.ends_failed);
    let failed: Vec<usize> = steps(t1).iter().filter(|s| s.status == StepStatus::Failed).map(|s| s.n).collect();
    assert_eq!(failed, [4]);
    assert_eq!(steps(t1)[3].outcome.as_deref(), Some("✗ 2 项失败"));
}

#[test]
fn looks_between_edits_join_the_edit() {
    let mut s = Session::new("absorb", "/w", START);
    s.prompt("改两处");
    s.edit("a.rs", 1, 1).read("b.rs", 10).grep("x", 1).edit("b.rs", 2, 0);
    s.read("c.rs", 5);
    let o = write(vec![Fixture { path: "absorb.jsonl".into(), body: s.finish() }]);
    let m = model(&open_one(&o, "absorb.jsonl"), &ReaderOpts::default());
    let segs = segments(&m.turns[0]);
    assert_eq!(segs.iter().map(|s| (s.0, s.1)).collect::<Vec<_>>(), [("修改", 4), ("查看", 1)]);
}

#[test]
fn bookkeeping_is_numbered_but_does_not_cut_segments() {
    let mut s = Session::new("todo", "/w", START);
    s.prompt("看看");
    s.read("a.rs", 3).todo(2).read("b.rs", 3);
    let o = write(vec![Fixture { path: "todo.jsonl".into(), body: s.finish() }]);
    let t = open_one(&o, "todo.jsonl");
    let m = model(&t, &ReaderOpts::default());
    assert_eq!(m.turns[0].n_steps, 3);
    assert_eq!(m.turns[0].n_segments, 1);
    assert_eq!(turn_counts(&t, &Rules::builtin(), false)[0].segments, 1);
}

#[test]
fn long_turns_get_rounds_and_only_the_last_is_open() {
    let o = write(fixtures_gen::rounds());
    let t = open_one(&o, "rounds.jsonl");
    let m = model(&t, &ReaderOpts::default());
    let turn = &m.turns[0];
    assert!(turn.n_segments > ROUND_THRESHOLD);
    assert!(turn.rounds_shown);
    let rounds: Vec<(usize, bool, bool)> = turn
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Round(r) => Some((r.index, r.expanded, r.failed)),
            _ => None,
        })
        .collect();
    assert_eq!(rounds.len(), turn.n_rounds);
    let open: Vec<usize> = rounds.iter().filter(|r| r.1).map(|r| r.0).collect();
    assert_eq!(open, [turn.n_rounds]);
    // Failure is written on the round title instead of opening it (03 §4).
    assert!(rounds.iter().any(|r| r.2 && !r.1));
    // Counts agree with the cheap path the seg-compare script uses.
    let c = &turn_counts(&t, &Rules::builtin(), false)[0];
    assert_eq!((c.calls, c.segments, c.rounds), (turn.n_steps, turn.n_segments, turn.n_rounds));
    // Every step appears exactly once, in order.
    let ns: Vec<usize> = steps(turn).iter().map(|s| s.n).collect();
    assert_eq!(ns, (1..=turn.n_steps).collect::<Vec<_>>());
}

#[test]
fn selecting_a_step_opens_its_round_and_segment() {
    let o = write(fixtures_gen::rounds());
    let t = open_one(&o, "rounds.jsonl");
    let opts = ReaderOpts { selected: Some((1, 3)), ..Default::default() };
    let m = model(&t, &opts);
    let Block::Round(first) = m.turns[0].blocks.iter().find(|b| matches!(b, Block::Round(_))).unwrap() else {
        unreachable!()
    };
    assert_eq!(first.index, 1);
    assert!(first.expanded);
    let sel: Vec<&StepVm> = steps(&m.turns[0]).into_iter().filter(|s| s.selected).collect();
    assert_eq!(sel.len(), 1);
    assert_eq!(sel[0].n, 3);
}

#[test]
fn short_turns_have_no_rounds() {
    let o = write(fixtures_gen::basic());
    let m = model(&open_one(&o, "basic.jsonl"), &ReaderOpts::default());
    assert!(m.turns.iter().all(|t| !t.rounds_shown && !t.blocks.iter().any(|b| matches!(b, Block::Round(_)))));
}

#[test]
fn flat_view_lists_every_call_and_merges_reads() {
    let mut s = Session::new("flat", "/w", START);
    s.prompt("读读");
    s.read("a.rs", 3).read("b.rs", 3).read("c.rs", 3).edit("a.rs", 1, 0);
    let o = write(vec![Fixture { path: "flat.jsonl".into(), body: s.finish() }]);
    let mut opts = ReaderOpts::default();
    opts.flat_turns.insert(1);
    let m = model(&open_one(&o, "flat.jsonl"), &opts);
    let turn = &m.turns[0];
    assert!(turn.flat);
    assert!(matches!(&turn.blocks[0], Block::Reads { steps, .. } if steps.len() == 3));
    assert!(matches!(&turn.blocks[1], Block::Step(s) if s.n == 4));
}

#[test]
fn highlights_cover_the_five_kinds() {
    let o = write(fixtures_gen::messy());
    let m = model(&open_one(&o, "messy.jsonl"), &ReaderOpts::default());
    let kinds: Vec<HighlightKind> = m.highlights.iter().map(|h| h.kind).collect();
    assert_eq!(
        kinds,
        [
            HighlightKind::Interrupted,
            HighlightKind::Corrected,
            HighlightKind::Compaction,
            HighlightKind::BackgroundFailed
        ]
    );
    let o = write(fixtures_gen::basic());
    let m = model(&open_one(&o, "basic.jsonl"), &ReaderOpts::default());
    assert_eq!(
        m.highlights.iter().map(|h| (h.kind, h.turn, h.step)).collect::<Vec<_>>(),
        [(HighlightKind::TestFailed, 1, Some(4))]
    );
}

#[test]
fn correction_by_wording_is_flagged_as_a_guess() {
    let mut s = Session::new("c", "/w", START);
    s.prompt("加个按钮").edit("a.rs", 1, 0).text("好了");
    s.prompt("不对，按钮应该在右边").edit("a.rs", 1, 1);
    let o = write(vec![Fixture { path: "c.jsonl".into(), body: s.finish() }]);
    let m = model(&open_one(&o, "c.jsonl"), &ReaderOpts::default());
    let h = &m.highlights[0];
    assert_eq!((h.kind, h.turn), (HighlightKind::Corrected, 2));
    assert!(h.evidence.contains("可能不准"), "{}", h.evidence);
}

#[test]
fn subagent_runs_are_attached_and_readable_alone() {
    let o = write(fixtures_gen::subagent());
    let id = "0b0e0000-0000-4000-8000-000000000003";
    let t = open_one(&o, &format!("{id}.jsonl"));
    assert_eq!(t.subagents.len(), 1);
    let m = model(&t, &ReaderOpts::default());
    let first = steps(&m.turns[0])[0];
    assert_eq!(first.subagent.as_deref(), Some("a5f3c2e1"));
    // The subagent's own file reads as one turn.
    let p = o.root.join(format!("{id}/subagents/agent-a5f3c2e1.jsonl"));
    assert!(is_subagent_path(&p));
    let sub = open(&p).unwrap();
    let m = model(&sub, &ReaderOpts { subagent: true, ..Default::default() });
    assert_eq!(m.turns.len(), 1);
    assert_eq!(m.turns[0].n_steps, 4);
}

#[test]
fn broken_and_unfinished_lines_are_kept_and_counted() {
    let o = write(fixtures_gen::messy());
    let t = open_one(&o, "messy.jsonl");
    assert!(t.counts.conserved());
    assert_eq!(t.counts.broken, 2);
    let text = dump(&model(&t, &ReaderOpts::default()), DumpOpts::default());
    assert!(text.contains("行不是有效的 JSON，跳过了"), "{text}");
    assert!(text.contains("最后一行还没写完"));
}

#[test]
fn step_detail_reads_back_from_the_file() {
    let mut s = Session::new("d", "/w", START);
    s.prompt("跑一下");
    let long: String = (1..=100).map(|i| format!("out {i}\n")).collect();
    s.bash("./run.sh", "Run it", &long, 3);
    let o = write(vec![Fixture { path: "d.jsonl".into(), body: s.finish() }]);
    let t = open_one(&o, "d.jsonl");
    let seq = t.events.iter().find(|e| matches!(e.kind, tscope_model::EventKind::ToolCall(_))).unwrap().seq;
    let d = step_detail(&t, seq, 0).unwrap();
    assert_eq!(d.name, "Bash");
    assert_eq!(d.exit_code, Some(3));
    assert!(d.is_error);
    assert!(d.input.contains("./run.sh"));
    assert_eq!(d.output_head.lines().count(), OUTPUT_HEAD_LINES);
    assert_eq!(d.output_tail.lines().count(), OUTPUT_TAIL_LINES);
    assert_eq!(d.output_hidden_lines, 101 - OUTPUT_HEAD_LINES - OUTPUT_TAIL_LINES);
    assert_eq!(d.output_head.lines().next(), Some("Exit code 3"));
    // "展开" shows the folded lines a batch at a time, until none are left.
    let d = step_detail(&t, seq, 20).unwrap();
    assert_eq!(d.output_head.lines().count(), OUTPUT_HEAD_LINES + 20);
    assert_eq!(d.output_hidden_lines, 101 - OUTPUT_HEAD_LINES - 20 - OUTPUT_TAIL_LINES);
    let d = step_detail(&t, seq, OUTPUT_MORE_LINES).unwrap();
    assert_eq!((d.output_hidden_lines, d.output_head.lines().count(), d.output_tail.as_str()), (0, 101, ""));

    let raw = raw_view(&t, seq).unwrap();
    assert_eq!(raw.status, "有效");
    let focus = &raw.rows[raw.focus.unwrap()];
    assert_eq!(focus.pointer, "/message/content/0");
    assert!(raw.source.starts_with('{'));
    assert_eq!(raw.span.line, t.events[seq as usize].span.line);
}

#[test]
fn every_turn_in_every_fixture_builds() {
    let o = write(fixtures_gen::all(1));
    for f in fixtures_gen::all(1) {
        let p: &Path = &f.path;
        let t = open(&o.root.join(p)).unwrap();
        let sub = is_subagent_path(p);
        let m = model(&t, &ReaderOpts { subagent: sub, ..Default::default() });
        let counts = turn_counts(&t, &Rules::builtin(), sub);
        let human: Vec<&TurnVm> = m.turns.iter().filter(|t| t.prompt_seq.is_some()).collect();
        assert_eq!(human.len(), counts.len(), "{}", p.display());
        for (vm, c) in human.iter().zip(&counts) {
            assert_eq!((vm.n_steps, vm.n_segments, vm.n_rounds), (c.calls, c.segments, c.rounds));
            assert_eq!(steps(vm).len(), vm.n_steps);
        }
    }
}

/// 03 §8 C1/C2: the literal form is the file's bytes (escapes kept); decoded values only for
/// strings; lines and subtrees copy source bytes.
#[test]
fn literal_forms_and_copy_items() {
    let mut s = Session::new("c", "/w", START);
    s.prompt("看一下");
    s.bash("printf 'a\\tb'", "Tab", "第一行\n\"引号\"\n", 0);
    let o = write(vec![Fixture { path: "c.jsonl".into(), body: s.finish() }]);
    let t = open_one(&o, "c.jsonl");
    let seq = t.events.iter().find(|e| matches!(e.kind, tscope_model::EventKind::ToolCall(_))).unwrap().seq;
    let d = step_detail(&t, seq, 0).unwrap();
    assert!(d.output_is_string);
    assert_eq!(d.output_text, "第一行\n\"引号\"\n");
    // As written: one JSON string with its escapes, cut from the line itself.
    assert!(d.output_literal.starts_with('"') && d.output_literal.contains(r#"\n\"引号\""#), "{}", d.output_literal);
    assert!(d.result_line.as_ref().unwrap().contains(&d.output_literal));
    assert!(d.input_literal.starts_with('{') && d.call_line.contains(&d.input_literal));
    assert!(d.input_literal.contains(r#"a\\tb"#), "{}", d.input_literal);
    let path = o.root.join("c.jsonl").to_string_lossy().into_owned();
    let items = tscope_service::detail::copy_items(&d, &path);
    let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
    let at = format!("原文位置 c.jsonl:{}", d.call.line);
    assert_eq!(labels, ["命令", "输出（2 行）", "命令和输出", "这一步的 JSON", at.as_str()]);
    assert_eq!(items[0].text, "printf 'a\\tb'");
    assert_eq!(items[1].text, "第一行\n\"引号\"\n");
    assert_eq!(items[2].text, "printf 'a\\tb'\n\n第一行\n\"引号\"\n");
    // The step's JSON is the file's bytes, not a re-serialisation: the call line, then the result's.
    let file = std::fs::read(o.root.join("c.jsonl")).unwrap();
    let span = d.call;
    let call = &file[span.offset as usize..span.offset as usize + span.len as usize];
    assert!(items[3].text.as_bytes().starts_with(call));
    assert!(items[3].text.ends_with(d.result_line.as_deref().unwrap()));
    assert_eq!(items[4].text, format!("{path}:{}", d.call.line));
}

/// A session with a rewind: turn 4 is sent again from where turn 2 was sent.
fn rewound(with_parent: bool) -> Vec<Fixture> {
    let mut s = Session::new("rw", "/w", START);
    if with_parent {
        s.chain();
    }
    s.prompt("开始");
    s.text("好的，从哪里开始？");
    let from = s.last_uuid().unwrap();
    let send = |s: &mut Session, text: &str| {
        if with_parent {
            s.prompt_from(&from, text);
        } else {
            s.prompt(text);
        }
    };
    send(&mut s, "先试办法 A");
    s.bash("./try-a.sh", "Try A", "boom\n", 1);
    s.prompt("再改一下 A");
    s.bash("./try-a.sh", "Try A", "boom\n", 1);
    // Not on the route (no uuid): a line in between that the card does not count.
    s.raw(serde_json::json!({"type": "file-history-snapshot", "messageId": "m"}));
    send(&mut s, "换办法 B");
    s.bash("./try-b.sh", "Try B", "ok\n", 0);
    vec![Fixture { path: "rw.jsonl".into(), body: s.finish() }]
}

/// 01 RDR-5: the card at the prompt sent again, tags on the turns left; nothing renumbered.
#[test]
fn a_rewind_gets_a_card() {
    let o = write(rewound(true));
    let t = open_one(&o, "rw.jsonl");
    let m = model(&t, &ReaderOpts::default());
    let headlines: Vec<_> = m.turns.iter().map(|tv| (tv.index, tv.headline.as_str(), tv.tags.clone())).collect();
    assert_eq!(headlines[1], (2, "先试办法 A", vec!["没接着走".to_string()]));
    assert!(headlines[2].2.contains(&"没接着走".to_string()));
    assert_eq!(headlines[3].1, "换办法 B");
    assert!(headlines[3].2.contains(&"回头重来".to_string()));
    let Block::Note { text, .. } = &m.turns[3].blocks[0] else { panic!("no card: {:?}", m.turns[3].blocks[0]) };
    assert_eq!(
        text,
        "回头重来：这一句是退回到第 2 回合之前重新发的\n第 2–3 回合那条路线没有接着走（6 行记录，2 步）。会话条上它们是灰色斜纹。\n它的第一句：“先试办法 A”"
    );
    assert_eq!(m.turns[3].rewound_from, Some(1));
    assert_eq!(m.turns.iter().filter(|tv| tv.blocks.iter().any(|b| matches!(b, Block::Note { .. }))).count(), 1);
    // The same session written without parentUuid: the same events, and no card.
    let plain = write(rewound(false));
    let p = open_one(&plain, "rw.jsonl");
    // (Byte offsets differ: the lines with parentUuid are longer.)
    let kinds = |t: &Trajectory| {
        t.events.iter().map(|e| (e.seq, std::mem::discriminant(&e.kind), e.span.line)).collect::<Vec<_>>()
    };
    assert_eq!(kinds(&t), kinds(&p));
    assert!(model(&p, &ReaderOpts::default()).turns.iter().all(|tv| !tv.tags.iter().any(|x| x == "回头重来")));
}

/// 01 RDR-3, RDR-8: Markdown is drawn, but images are not loaded and too much stays plain.
#[test]
fn markdown_is_made_safe() {
    use tscope_service::reader::{MARKDOWN_MAX, markdown_safe};
    assert_eq!(
        markdown_safe("**改好了**，见 [文档](https://x.test)").unwrap(),
        "**改好了**，见 [文档](https://x.test)"
    );
    assert_eq!(
        markdown_safe("看图 ![流程图](https://x.test/a.png) 和 ![](b.png)").unwrap(),
        "看图 〔图片：流程图〕 和 〔图片〕"
    );
    // HTML is shown as its source.
    assert_eq!(markdown_safe("<img src=\"https://x.test/t.gif\">").unwrap(), "&lt;img src=\"https://x.test/t.gif\">");
    assert_eq!(markdown_safe("用 <details> 折叠").unwrap(), "用 &lt;details> 折叠");
    assert_eq!(
        markdown_safe("![参考图][r]\n\n[r]: https://x.test/r.png").unwrap(),
        "〔图片：参考图〕\n\n[r]: https://x.test/r.png"
    );
    // Code is left as written: fenced blocks and code spans.
    let code = "看这段：\n```html\n<img src=\"a.png\"> ![x](y)\n```\n还有 `Vec<String>` 和 ``a ` <b>`` 以及 <i>";
    assert_eq!(
        markdown_safe(code).unwrap(),
        "看这段：\n```html\n<img src=\"a.png\"> ![x](y)\n```\n还有 `Vec<String>` 和 ``a ` <b>`` 以及 &lt;i>"
    );
    assert!(markdown_safe(&"a".repeat(MARKDOWN_MAX + 1)).is_none());
}

/// 01 RDR-6, RDR-7: 解析后 opens JSON written inside strings (and outputs that are JSON);
/// its copy items are offered only then.
#[test]
fn nested_json_is_parsed() {
    use serde_json::json;
    use tscope_service::detail::{copy_items, parsed};
    let mut s = Session::new("nj", "/w", START);
    s.prompt("查一下");
    let id =
        s.call("mcp__db__query", json!({"sql": "select 1", "params": "{\"opts\": \"[1, {\\\"deep\\\": true}]\"}"}));
    s.result(&id, "{\"rows\": [[1]], \"meta\": \"{\\\"ms\\\": 3}\"}", false, json!({}));
    let id2 = s.call("Bash", json!({"command": "ls"}));
    s.result(&id2, "a\nb\n", false, json!({}));
    let o = write(vec![Fixture { path: "nj.jsonl".into(), body: s.finish() }]);
    let t = open_one(&o, "nj.jsonl");
    let calls: Vec<u32> =
        t.events.iter().filter(|e| matches!(e.kind, tscope_model::EventKind::ToolCall(_))).map(|e| e.seq).collect();
    let d = step_detail(&t, calls[0], 0).unwrap();
    let input: serde_json::Value = serde_json::from_str(d.input_parsed.as_deref().unwrap()).unwrap();
    assert_eq!(input, json!({"sql": "select 1", "params": {"opts": [1, {"deep": true}]}}));
    let output: serde_json::Value = serde_json::from_str(d.output_parsed.as_deref().unwrap()).unwrap();
    assert_eq!(output, json!({"rows": [[1]], "meta": {"ms": 3}}));
    // The 复制 menu keeps to its five entries (design/v4 B1): 解析后 is a way to look at a step,
    // not something to copy. A call with no command copies its input.
    let labels: Vec<_> = copy_items(&d, "nj.jsonl").into_iter().map(|c| c.label).collect();
    assert_eq!(labels[..4], ["输入", "输出（1 行）", "输入和输出", "这一步的 JSON"]);
    assert!(labels[4].starts_with("原文位置 nj.jsonl:"), "{labels:?}");
    // Nothing nested: no 解析后, no such copy items.
    let d = step_detail(&t, calls[1], 0).unwrap();
    assert_eq!((d.input_parsed, d.output_parsed), (None, None));
    // Five levels are opened; the sixth stays a string. Strings that only look like JSON stay.
    let mut v = json!(["bottom"]);
    for _ in 0..6 {
        v = json!({"n": v.to_string()});
    }
    let mut at: serde_json::Value = serde_json::from_str(&parsed(&v).unwrap()).unwrap();
    let mut opened = 0;
    while let Some(next) = at.get("n").filter(|n| n.is_object()).cloned() {
        opened += 1;
        at = next;
    }
    assert_eq!(opened, 5);
    assert!(at["n"].is_string());
    assert_eq!(parsed(&json!({"x": "{not json", "y": "[1, 2"})), None);
}
