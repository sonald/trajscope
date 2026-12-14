//! pi adapter on files pi's own `SessionManager` wrote (`fixtures/pi`, see `make.mjs`) and on
//! hand-written legacy and broken files. Not checked against a real pi session.

mod pi_sessions {
    use std::path::{Path, PathBuf};

    use serde_json::Value;
    use tscope_adapters::pi;
    use tscope_model::{EventKind, ToolKind, Trajectory, TurnOrigin, Usage};

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/pi").join(name)
    }

    fn kinds(t: &Trajectory) -> Vec<String> {
        t.events
            .iter()
            .map(|e| match &e.kind {
                EventKind::Prompt { .. } => "prompt".into(),
                EventKind::Thinking { .. } => "thinking".into(),
                EventKind::AgentText { .. } => "text".into(),
                EventKind::ToolCall(c) => format!("call:{}", c.name),
                EventKind::ToolResult { .. } => "result".into(),
                EventKind::Interrupt => "interrupt".into(),
                EventKind::Compaction { .. } => "compaction".into(),
                EventKind::Branch { left, .. } => format!("branch:{left}"),
                EventKind::LocalCommand { .. } => "local".into(),
                EventKind::Unknown { record_type } => format!("unknown:{record_type}"),
                EventKind::Broken { .. } => "broken".into(),
                other => format!("{other:?}"),
            })
            .collect()
    }

    /// What pi itself counts for a session: every assistant message on any route, and the usage
    /// of summaries and `usage` entries. Read straight from the file, as the oracle.
    fn spent(path: &Path) -> (Usage, f64) {
        let (mut u, mut cost) = (Usage::default(), 0.0);
        for line in std::fs::read_to_string(path).unwrap().lines() {
            let r: Value = serde_json::from_str(line).unwrap();
            let usage = match r["type"].as_str() {
                Some("message") if r["message"]["role"] == "assistant" => &r["message"]["usage"],
                Some("compaction" | "branch_summary" | "usage") => &r["usage"],
                _ => continue,
            };
            if usage.is_null() {
                continue;
            }
            let n = |k: &str| usage[k].as_u64().unwrap();
            u.add(&Usage {
                input: n("input"),
                output: n("output"),
                cache_read: n("cacheRead"),
                cache_write: n("cacheWrite"),
            });
            cost += usage["cost"]["total"].as_f64().unwrap();
        }
        (u, cost)
    }

    #[test]
    fn shows_the_route_to_the_last_entry() {
        let path = fixture("tree.jsonl");
        let t = pi::read_file(&path).unwrap();
        assert_eq!(t.title.as_deref(), Some("Fix the parser"));
        assert_eq!(t.cwd.as_deref(), Some("/work/demo"));
        assert_eq!(t.parent_id, None);
        assert_eq!(
            kinds(&t),
            [
                "prompt",
                "thinking",
                "call:read",
                "result",
                "text",
                "call:edit",
                "result",
                "call:bash",
                "result",
                // The regex attempt (7 records, with the `!git status`, the model change and the
                // write) was left behind; pi summarised it.
                "branch:7",
                "prompt",
                "thinking",
                "call:edit",
                "result",
                "compaction",
                "prompt",
                "call:bash",
                "result",
                "text",
                "interrupt",
            ]
        );
        let c = &t.counts;
        assert_eq!((c.lines, c.records, c.broken, c.sidechain, c.unknown), (30, 30, 0, 7, 0));
        assert!(c.conserved(), "{c:?}");
        assert_eq!(c.shown, 16);

        // One model call per assistant message on the route; tokens and cost of every route.
        assert_eq!(t.model_calls.len(), 6);
        assert_eq!(t.model_calls[3].model.as_deref(), Some("gpt-5"));
        let (usage, cost) = spent(&path);
        assert_eq!(t.usage, usage);
        assert!((t.cost_usd.unwrap() - cost).abs() < 1e-12);
        let on_route: u64 = t.model_calls.iter().map(|m| m.usage.output).sum();
        assert!(on_route < t.usage.output, "the abandoned write and the summaries cost tokens too");

        let calls: Vec<_> =
            t.events.iter().filter_map(|e| if let EventKind::ToolCall(c) = &e.kind { Some(c) } else { None }).collect();
        assert_eq!((calls[0].kind, calls[0].path.as_deref()), (ToolKind::Read, Some("src/dur.rs")));
        assert_eq!((calls[1].kind, calls[1].lines_added, calls[1].lines_removed), (ToolKind::Edit, Some(1), Some(1)));
        assert_eq!(calls[2].command.as_deref(), Some("cargo test dur"));
        assert!(calls[2].result.as_ref().unwrap().is_error);
        assert!(calls.iter().all(|c| c.result.is_some()));
        // The redacted thinking has no text.
        assert_eq!(t.fidelity.thinking_without_text, 1);
        let Some(EventKind::Branch { summary, .. }) =
            t.events.iter().map(|e| &e.kind).find(|k| matches!(k, EventKind::Branch { .. }))
        else {
            unreachable!()
        };
        assert_eq!(summary.as_deref(), Some("Tried a regex rewrite; it was dropped."));
        let Some(EventKind::Compaction { pre_tokens, .. }) =
            t.events.iter().map(|e| &e.kind).find(|k| matches!(k, EventKind::Compaction { .. }))
        else {
            unreachable!()
        };
        assert_eq!(*pre_tokens, Some(48000));
    }

    #[test]
    fn a_fork_names_its_parent() {
        let tree = pi::read_file(&fixture("tree.jsonl")).unwrap();
        let fork = pi::read_file(&fixture("fork.jsonl")).unwrap();
        assert_eq!(fork.parent_id.as_deref(), Some(tree.id.as_str()));
        let k = kinds(&fork);
        assert_eq!(&k[..kinds(&tree).len()], kinds(&tree).as_slice());
        assert_eq!(&k[kinds(&tree).len()..], ["prompt", "text"]);
        // The entries copied from the parent (written before the fork's header) carry the
        // parent's cost; only the rest is the fork's own.
        let (all, copied) = (fork.cost_usd.unwrap(), fork.cost_inherited_usd.unwrap());
        assert!((copied - tree.cost_usd.unwrap()).abs() < 1e-9, "{copied} vs {:?}", tree.cost_usd);
        assert!(all > copied);
        assert_eq!(tree.cost_inherited_usd, None);
    }

    #[test]
    fn sniffs_the_header() {
        assert!(pi::sniff(&std::fs::read(fixture("tree.jsonl")).unwrap()));
        assert!(!pi::sniff(br#"{"type":"user","sessionId":"s"}"#));
        assert!(!pi::sniff(br#"{"type":"session_meta","payload":{}}"#));
        assert_eq!(pi::id_from_path("/a/--w--/2026-03-01T10-00-00-000Z_abc-123.jsonl"), "abc-123");
    }

    fn parse(lines: &[&str]) -> Trajectory {
        pi::parse(Path::new("/x/2026-01-01T00-00-00-000Z_s1.jsonl"), (lines.join("\n") + "\n").as_bytes())
    }

    const ASSISTANT: &str = r#""role":"assistant","content":[{"type":"text","text":"ok"}],"provider":"p","model":"m","usage":{"input":1,"output":2,"cacheRead":0,"cacheWrite":0,"totalTokens":3,"cost":{"total":0.5}},"stopReason":"stop""#;

    #[test]
    fn a_version_1_file_is_one_line_of_entries() {
        let t = parse(&[
            r#"{"type":"session","id":"s1","timestamp":"2026-01-01T00:00:00Z","cwd":"/w"}"#,
            r#"{"type":"message","timestamp":"2026-01-01T00:00:01Z","message":{"role":"user","content":"hi"}}"#,
            &format!(r#"{{"type":"message","timestamp":"2026-01-01T00:00:02Z","message":{{{ASSISTANT}}}}}"#),
            r#"{"type":"compaction","timestamp":"2026-01-01T00:00:03Z","summary":"s","firstKeptEntryIndex":1,"tokensBefore":9}"#,
            r#"{"type":"message","timestamp":"2026-01-01T00:00:04Z","message":{"role":"hookMessage","customType":"x","content":"c"}}"#,
        ]);
        assert_eq!(kinds(&t), ["prompt", "text", "compaction"]);
        assert_eq!((t.counts.sidechain, t.counts.meta), (0, 2));
        assert_eq!(t.cost_usd, Some(0.5));
    }

    #[test]
    fn another_root_leaves_the_first_tree_behind() {
        // `resetLeaf()` then a new first message: the new root is the route.
        let t = parse(&[
            r#"{"type":"session","version":3,"id":"s1","timestamp":"2026-01-01T00:00:00Z","cwd":"/w"}"#,
            r#"{"type":"message","id":"a","parentId":null,"timestamp":"2026-01-01T00:00:01Z","message":{"role":"user","content":"first"}}"#,
            &format!(
                r#"{{"type":"message","id":"b","parentId":"a","timestamp":"2026-01-01T00:00:02Z","message":{{{ASSISTANT}}}}}"#
            ),
            r#"{"type":"message","id":"c","parentId":null,"timestamp":"2026-01-01T00:00:03Z","message":{"role":"user","content":"again"}}"#,
            r#"{"type":"label","id":"d","parentId":"c","timestamp":"2026-01-01T00:00:04Z","targetId":"c","label":"x"}"#,
            &format!(
                r#"{{"type":"message","id":"e","parentId":"d","timestamp":"2026-01-01T00:00:05Z","message":{{{ASSISTANT}}}}}"#
            ),
            r#"{"type":"mystery","id":"f","parentId":"e","timestamp":"2026-01-01T00:00:06Z"}"#,
            "{broken",
        ]);
        // The label sits in the parent chain; the unknown entry is the leaf.
        assert_eq!(kinds(&t), ["branch:2", "prompt", "text", "unknown:mystery", "broken"]);
        let Some(EventKind::Prompt { origin: TurnOrigin::Human, text }) = t.events.get(1).map(|e| &e.kind) else {
            unreachable!()
        };
        assert_eq!(text, "again");
        assert_eq!((t.counts.sidechain, t.counts.broken, t.counts.unknown), (2, 1, 1));
        assert!(t.counts.conserved());
        // Both answers were paid for; one is shown.
        assert_eq!((t.model_calls.len(), t.usage.output, t.cost_usd), (1, 4, Some(1.0)));
    }

    #[test]
    fn a_tool_that_called_a_model_is_side_usage() {
        let t = parse(&[
            r#"{"type":"session","version":3,"id":"s1","timestamp":"2026-01-01T00:00:00Z","cwd":"/w"}"#,
            r#"{"type":"message","id":"a","parentId":null,"timestamp":"2026-01-01T00:00:01Z","message":{"role":"assistant","content":[{"type":"toolCall","id":"t1","name":"subagent","arguments":{"task":"x"}}],"model":"m","usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0,"cost":{"total":0.1}},"stopReason":"toolUse"}}"#,
            r#"{"type":"message","id":"b","parentId":"a","timestamp":"2026-01-01T00:00:02Z","message":{"role":"toolResult","toolCallId":"t1","toolName":"subagent","content":[{"type":"text","text":"done"}],"isError":false,"usage":{"input":50,"output":7,"cacheRead":0,"cacheWrite":0,"cost":{"total":0.2}}}}"#,
        ]);
        assert_eq!(t.usage.output, 1);
        assert_eq!(t.model_calls[0].side.iter().map(|s| s.usage.output).sum::<u64>(), 7);
        assert!((t.cost_usd.unwrap() - 0.3).abs() < 1e-12);
    }
}
