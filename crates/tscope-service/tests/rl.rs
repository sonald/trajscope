//! 06 M6-7: RL dumps as they are on disk: TRL's `completions/*.parquet`, verifiers' `vf-eval`
//! results, verl's `{step}.jsonl`. Each becomes trajectories with group, step, reward (and its
//! parts) and advantage; a group the dump does not name is derived and marked. Conservation:
//! every row is a trajectory, and per group the samples, the reward and the advantage add up to
//! what was written. Synthetic dumps in the shapes the frameworks' code writes.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};
use tscope_query::Query;
use tscope_service::datasets::{files_in, import_with};
use tscope_service::index::{index_scan, open_store, open_store_reader, scan};

fn index(data: &Path) -> Query {
    let mut store = open_store(data).unwrap();
    index_scan(&mut store, &scan(&tscope_service::datasets::source(data)), &mut |_| {}).unwrap();
    Query::open(&open_store_reader(data).unwrap()).unwrap()
}

fn jsonl(path: &Path, rows: &[Value]) {
    std::fs::write(path, rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
}

/// Per group of a dataset: (samples, reward sum, advantage sum, derived), from the index.
fn groups(q: &Query, dataset: &str) -> BTreeMap<String, (i64, f64, f64, bool)> {
    let t = q
        .table(&format!(
            "SELECT group_id, count(*), coalesce(sum(reward), 0), coalesce(sum(advantage), 0), bool_and(group_derived) \
             FROM trajectories WHERE dataset = '{dataset}' GROUP BY group_id ORDER BY group_id"
        ))
        .unwrap();
    t.rows
        .into_iter()
        .map(|r| {
            let f = |i: usize| r[i].clone().unwrap_or_default();
            (f(0), (f(1).parse().unwrap(), f(2).parse().unwrap(), f(3).parse().unwrap(), f(4) == "true"))
        })
        .collect()
}

fn round(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

#[test]
fn trl_completions_both_eras() {
    let dir = tempfile::tempdir().unwrap();
    let dump = dir.path().join("completions");
    std::fs::create_dir(&dump).unwrap();
    // Two logging steps; the same prompt at both. Rewards per function, NaN where one does not
    // apply; advantage per sample. Strings (TRL before 1.15).
    let db = tscope_query::duckdb::Connection::open_in_memory().unwrap();
    let file = |n: u32| dump.join(format!("completions_{n:05}.parquet")).display().to_string();
    db.execute_batch(&format!(
        "COPY (SELECT step, prompt, completion, a::DOUBLE AS accuracy_reward, f::DOUBLE AS format_reward, adv::DOUBLE AS advantage FROM (VALUES
            (10, 'What is 2+2?', '4', 1.0, 0.5, 0.75),
            (10, 'What is 2+2?', '5', 0.0, 0.5, -0.75),
            (10, 'Name a prime.', '7', 1.0, 'NaN'::DOUBLE, 0.0),
            (10, 'Name a prime.', '9', 1.0, 'NaN'::DOUBLE, 0.0)
         ) t(step, prompt, completion, a, f, adv)) TO '{}' (FORMAT parquet);
         COPY (SELECT step, prompt, completion, a::DOUBLE AS accuracy_reward, f::DOUBLE AS format_reward, adv::DOUBLE AS advantage FROM (VALUES
            (20, 'What is 2+2?', '4', 1.0, 1.0, 0.5),
            (20, 'What is 2+2?', 'four', 1.0, 0.0, -0.5)
         ) t(step, prompt, completion, a, f, adv)) TO '{}' (FORMAT parquet);",
        file(10),
        file(20)
    ))
    .unwrap();
    let data = dir.path().join("index");
    let files = files_in(&dump).unwrap();
    assert!(files[0].ends_with("completions_00010.parquet"));
    let d = import_with(&data, &files, None, Some("trl-run"), &[]).unwrap();
    assert_eq!((d.preset.as_str(), d.rows, d.trajectories), ("trl/grpo-completions", 6, 6));
    let q = index(&data);
    let g = groups(&q, "trl-run");
    assert_eq!(g.len(), 3, "{g:?}");
    // The sums: 1.5 + 0.5 = 2.0 at step 10; 1 + 1 (NaN parts left out); 2.0 + 1.0 at step 20.
    let mut got: Vec<(i64, f64, f64, bool)> = g.values().map(|v| (v.0, round(v.1), round(v.2), v.3)).collect();
    got.sort_by(|a, b| a.1.total_cmp(&b.1));
    assert_eq!(got, [(2, 2.0, 0.0, true), (2, 2.0, 0.0, true), (2, 3.0, 0.0, true)]);
    let steps = q.table("SELECT DISTINCT train_step FROM trajectories ORDER BY 1").unwrap().rows;
    assert_eq!(steps, [[Some("10".to_string())], [Some("20".to_string())]]);
    // In TQL too: the samples the trainer pushed up, and whose group was derived.
    let sql = tscope_query::tql::compile(
        "trajectories | where dataset == \"trl-run\" and advantage > 0 and group_derived",
        0,
    )
    .unwrap();
    assert_eq!(q.table(&sql).unwrap().rows.len(), 2);
    // The same prompt at two steps: two groups, one task.
    let tasks = q.table("SELECT count(DISTINCT task_id) FROM trajectories").unwrap().rows;
    assert_eq!(tasks[0][0].as_deref(), Some("2"));
    // NaN means the function did not apply: left out of the parts, not counted as 0.
    let parts = q
        .table("SELECT reward_parts FROM trajectories WHERE reward = 1 ORDER BY length(reward_parts::VARCHAR)")
        .unwrap()
        .rows;
    let p = |x: &str| vec![Some(x.to_string())];
    assert_eq!(
        parts,
        [
            p(r#"{"accuracy_reward":1.0}"#),
            p(r#"{"accuracy_reward":1.0}"#),
            p(r#"{"accuracy_reward":1.0,"format_reward":0.0}"#)
        ]
    );

    // Lists of messages (TRL 1.15 on), a tool call and its answer by name only.
    let dump2 = dir.path().join("completions2");
    std::fs::create_dir(&dump2).unwrap();
    let call = r#"[{"role": "assistant", "content": "", "tool_calls": [{"type": "function", "function": {"name": "calc", "arguments": {"x": "2+2"}}}]}, {"role": "tool", "name": "calc", "content": "4"}, {"role": "assistant", "content": "4"}]"#;
    db.execute_batch(&format!(
        "COPY (SELECT step, prompt, completion, a::DOUBLE AS accuracy_reward, adv::DOUBLE AS advantage FROM (VALUES
            (5, '[{{\"role\": \"user\", \"content\": \"2+2?\"}}]', '{call}', 1.0, 0.5),
            (5, '[{{\"role\": \"user\", \"content\": \"2+2?\"}}]', '[{{\"role\": \"assistant\", \"content\": \"5\"}}]', 0.0, -0.5)
         ) t(step, prompt, completion, a, adv)) TO '{}' (FORMAT parquet);",
        dump2.join("completions_00005.parquet").display()
    ))
    .unwrap();
    import_with(&data, &files_in(&dump2).unwrap(), None, Some("trl-msgs"), &[]).unwrap();
    let q = index(&data);
    let g = groups(&q, "trl-msgs");
    assert_eq!(g.values().map(|v| (v.0, v.1, v.2)).collect::<Vec<_>>(), [(2, 1.0, 0.0)]);
    let calls = q
        .table("SELECT count(*), count(result_seq) FROM tool_calls WHERE traj_id IN (SELECT traj_id FROM trajectories WHERE dataset = 'trl-msgs')")
        .unwrap()
        .rows;
    assert_eq!(calls[0], [Some("1".to_string()), Some("1".to_string())]);
}

#[test]
fn verifiers_results_both_versions() {
    let dir = tempfile::tempdir().unwrap();
    let call = |id: &str| {
        json!({"id": id, "type": "function", "function": {"name": "search", "arguments": "{\"q\": \"x\"}"}}).to_string()
    };
    let flat = |id: &str| json!({"id": id, "name": "search", "arguments": "{\"q\": \"x\"}"}).to_string();
    let prompt = |n: u32| json!([{"role": "system", "content": "Use tools."}, {"role": "user", "content": format!("Question {n}")}]);
    // 0.1.5: `id`; tool answers without an id (they answer the oldest call); interleaved rows.
    let old: Vec<Value> = [(0, 1.0, 0.5), (1, 0.0, 0.25), (0, 0.5, 0.5), (1, 1.0, 0.75)]
        .into_iter()
        .enumerate()
        .map(|(i, (id, judge, count))| {
            json!({"id": id, "prompt": prompt(id), "task": "default", "answer": "a",
                "completion": [
                    {"role": "assistant", "content": "", "tool_calls": [call(&format!("c{i}a")), call(&format!("c{i}b"))]},
                    {"role": "tool", "content": "r1", "tool_calls": null},
                    {"role": "tool", "content": "r2", "tool_calls": null},
                    {"role": "assistant", "content": "done", "tool_calls": null}],
                "reward": judge + count, "judge_reward": judge, "tool_count_reward": count, "info": {}})
        })
        .collect();
    let f = dir.path().join("old.jsonl");
    jsonl(&f, &old);
    let data = dir.path().join("index");
    let d = import_with(&data, &[f], None, Some("vf-old"), &[]).unwrap();
    assert_eq!((d.preset.as_str(), d.trajectories), ("verifiers/vf-eval-0.1.5", 4));
    // 0.3: `example_id`, the flat call shape, `tool_call_id`, metrics and timings.
    let new: Vec<Value> = (0..3)
        .map(|i| {
            json!({"example_id": 7, "prompt": prompt(7), "task": "t", "answer": "a",
                "completion": [
                    {"role": "assistant", "content": "", "reasoning_content": "think", "tool_calls": [flat(&format!("k{i}"))]},
                    {"role": "tool", "content": "r", "tool_call_id": format!("k{i}")}],
                "reward": i as f64, "metrics": {"num_turns": 1.0}, "num_turns": 1.0, "generation_ms": 12.0,
                "is_completed": true, "is_truncated": false, "stop_condition": "done", "timing": {}, "info": {}})
        })
        .collect();
    let f = dir.path().join("new.jsonl");
    jsonl(&f, &new);
    let d = import_with(&data, &[f], None, Some("vf-new"), &[]).unwrap();
    assert_eq!((d.preset.as_str(), d.trajectories), ("verifiers/vf-eval", 3));
    let q = index(&data);
    // Rollouts of an example are its samples (the task); no group, no step.
    let by_task = |ds: &str| {
        q.table(&format!(
            "SELECT task_id, count(*), sum(reward), sum(n_tool_calls) FROM trajectories WHERE dataset = '{ds}' GROUP BY 1 ORDER BY 1"
        ))
        .unwrap()
        .rows
    };
    let s = |x: &str| Some(x.to_string());
    let nums = |rows: Vec<Vec<Option<String>>>| {
        rows.into_iter()
            .map(|r| r.into_iter().map(|c| c.unwrap().parse::<f64>().unwrap()).collect::<Vec<_>>())
            .collect::<Vec<_>>()
    };
    assert_eq!(nums(by_task("vf-old")), [[0.0, 2.0, 2.5, 4.0], [1.0, 2.0, 2.0, 4.0]]);
    assert_eq!(nums(by_task("vf-new")), [[7.0, 3.0, 3.0, 3.0]]);
    // Every call has its answer, by id or by order.
    let open = q.table("SELECT count(*) FROM tool_calls WHERE result_seq IS NULL").unwrap().rows;
    assert_eq!(open[0][0].as_deref(), Some("0"));
    let parts = q.table("SELECT DISTINCT reward_parts FROM trajectories WHERE dataset = 'vf-new'").unwrap().rows;
    assert_eq!(parts, [[s(r#"{"num_turns":1.0}"#)]], "timings are not reward parts");
    // The thinking is kept as thinking.
    let thinking = q
        .table("SELECT count(*) FROM steps WHERE kind = 'thinking' AND traj_id IN (SELECT traj_id FROM trajectories WHERE dataset = 'vf-new')")
        .unwrap()
        .rows;
    assert_eq!(thinking[0][0].as_deref(), Some("3"));
}

#[test]
fn verl_dumps_with_and_without_uid() {
    let dir = tempfile::tempdir().unwrap();
    let dump = dir.path().join("rollout");
    std::fs::create_dir(&dump).unwrap();
    // Released trainers: no uid, samples of one prompt not next to each other (balanced batch).
    let row = |input: &str, output: &str, score: f64, step: i64| json!({"input": input, "output": output, "gts": "x", "score": score, "step": step, "acc": score});
    jsonl(
        &dump.join("1.jsonl"),
        &[
            row("user: a?", "ok", 1.0, 1),
            row("user: b?", "no", 0.0, 1),
            row("user: a?", "no", 0.0, 1),
            row("user: b?", "ok", 1.0, 1),
        ],
    );
    jsonl(&dump.join("2.jsonl"), &[row("user: a?", "ok", 1.0, 2), row("user: a?", "ok", 1.0, 2)]);
    std::fs::write(dump.join("notes.txt"), "not a dump").unwrap();
    let files = files_in(&dump).unwrap();
    assert_eq!(
        files.iter().map(|f| f.file_name().unwrap().to_str().unwrap()).collect::<Vec<_>>(),
        ["1.jsonl", "2.jsonl"]
    );
    let data = dir.path().join("index");
    let d = import_with(&data, &files, None, Some("verl-old"), &[]).unwrap();
    assert_eq!((d.preset.as_str(), d.trajectories), ("verl/rollout-dump", 6));
    // The TransferQueue trainer: `uid` = group_session_index; a group id with `_` in it stays whole.
    let uid = dir.path().join("3.jsonl");
    let mut u = row("user: c?", "ok", 1.0, 3);
    u["uid"] = json!("g_1_0_0");
    u["advantage"] = json!(0.5);
    u["advantage_mean"] = json!(0.0);
    let mut v = row("user: c?", "no", 0.0, 3);
    v["uid"] = json!("g_1_1_0");
    v["advantage"] = json!(-0.5);
    v["advantage_mean"] = json!(0.0);
    jsonl(&uid, &[u, v]);
    import_with(&data, &[uid], None, Some("verl-uid"), &[]).unwrap();
    let q = index(&data);
    // A 0–1 reward with no pass line: the 通过 column is the average reward and the head says
    // what counts as passed; one answer per sample, so no steps.
    let (p, _) =
        tscope_service::task_view::page(&data, "verl-old", tscope_service::tasks::Verdict::All, None, 0, 0).unwrap();
    assert_eq!(p.passed_head, "平均奖励");
    assert!(p.meta.contains("奖励大于 0 算通过"), "{}", p.meta);
    assert!(!p.stepped);
    let rows: Vec<(&str, usize, &str)> =
        p.rows.iter().map(|r| (r.passed.as_str(), r.failed, r.steps.as_str())).collect();
    assert_eq!(rows, [("0.75", 0, "—"), ("0.50", 0, "—")]);
    let old = groups(&q, "verl-old");
    let mut got: Vec<(i64, f64, bool)> = old.values().map(|v| (v.0, v.1, v.3)).collect();
    got.sort_by(|a, b| a.1.total_cmp(&b.1));
    assert_eq!(got, [(2, 1.0, true), (2, 1.0, true), (2, 2.0, true)]);
    let new = groups(&q, "verl-uid");
    assert_eq!(new.into_iter().collect::<Vec<_>>(), [("g_1".to_string(), (2, 1.0, 0.0, false))]);
    let parts = q.table("SELECT DISTINCT reward_parts FROM trajectories WHERE reward = 1").unwrap().rows;
    assert_eq!(parts[0][0].as_deref(), Some(r#"{"acc":1.0}"#));
}

/// A node of a verifiers v1 trace as `Episode.to_json` writes it (`exclude_none`; token streams
/// as lists). Hand-written from verifiers 0.5.1's `graph.py` / `trace.py`, not produced by it.
fn node(parent: Option<usize>, message: Value, sampled: bool) -> Value {
    let logprobs = if sampled { json!([-0.1, -0.2]) } else { json!([]) };
    let mut n = json!({"message": message, "sampled": sampled, "timestamp": 1765900000.5, "semantic_parents": [],
        "token_ids": [1, 2, 3], "mask": [false, true, true], "is_content": [], "logprobs": logprobs});
    if let Some(p) = parent {
        n["parent"] = json!(p);
    }
    n
}

fn trace(id: &str, nodes: Vec<Value>, rewards: Value, extra: Value) -> Value {
    let parents: Vec<u64> = nodes.iter().filter_map(|n| n["parent"].as_u64()).collect();
    let leaves = (0..nodes.len() as u64).filter(|i| !parents.contains(i)).count();
    let reward: f64 = rewards
        .as_object()
        .unwrap()
        .values()
        .filter(|r| !r.is_null())
        .map(|r| r["score"].as_f64().unwrap() * r["weight"].as_f64().unwrap_or(1.0))
        .sum();
    let mut t = json!({"version": 1, "id": id, "attempt": 1, "verifiers": {"version": "0.5.1"},
        "task": {"type": "math", "data": {"question": "q"}, "key": "t", "hash": "h"},
        "agent": {"config": {"model": "policy"}, "name": "agent", "trainable": true}, "tools": [], "nodes": nodes,
        "calls": [{"node": 2, "model": "Qwen/Qwen3-4B", "finish_reason": "stop",
            "usage": {"prompt_tokens": 10, "completion_tokens": 5}, "time": {"start": 0.0, "end": 1.0, "duration": 1.0}}],
        "rewards": rewards, "metrics": {"turns": 1.0}, "info": {}, "is_completed": true, "ok": true,
        "stop_condition": "done", "stop_info": {}, "is_timeout": false, "errors": [], "timing": {},
        "reward": reward, "is_format_violation": false, "has_error": false, "num_input_tokens": 10,
        "num_output_tokens": 5, "num_total_tokens": 15, "num_branches": leaves, "num_turns": 1, "is_truncated": false});
    for (k, v) in extra.as_object().unwrap() {
        match k.strip_prefix('/') {
            Some(_) => *t.pointer_mut(k).unwrap() = v.clone(),
            None => t[k] = v.clone(),
        }
    }
    t
}

fn episode(id: &str, group: Option<&str>, run: Value, traces: Vec<Value>) -> Value {
    let mut e = json!({"id": id, "attempt": 1, "env": {"id": "math"},
        "task": {"type": "math", "data": {}, "key": "t", "hash": "h"},
        "run": run, "ok": !traces.is_empty(), "is_timeout": false, "errors": [], "traces": traces,
        "num_input_tokens": 0, "num_output_tokens": 0, "num_total_tokens": 0, "num_turns": 0});
    if let Some(g) = group {
        e["group"] = json!({ "id": g });
    }
    e
}

#[test]
fn prime_rl_trace_stream() {
    let dir = tempfile::tempdir().unwrap();
    let traces = dir.path().join("traces");
    let stream = traces.join("stream");
    let notes = traces.join("annotations");
    std::fs::create_dir_all(&stream).unwrap();
    std::fs::create_dir_all(notes.join("orchestrator")).unwrap();
    let train = |step: i64| json!({"type": "train", "id": "run1", "work": {"type": "train", "step": step}});
    let sys = json!({"role": "system", "content": "Solve it."});
    let user = json!({"role": "user", "content": [{"type": "text", "text": "2+2?"}]});
    let call = json!({"role": "assistant", "content": null, "reasoning_content": "add",
        "tool_calls": [{"id": "c1", "type": "function", "name": "calc", "arguments": "{\"x\": \"2+2\"}"}]});
    let result = json!({"role": "tool", "tool_call_id": "c1", "content": "4"});
    let answer = json!({"role": "assistant", "content": "4"});
    let one = |w: f64| json!({"correct": {"score": 1.0, "weight": 1.0}, "format": {"score": 0.5, "weight": w}});
    // e1: a tool call and its answer. e2: forked (a compaction attempt left as a leaf).
    let e1 = episode(
        "e1",
        Some("g1"),
        train(3),
        vec![trace(
            "t1",
            vec![
                node(None, sys.clone(), false),
                node(Some(0), user.clone(), false),
                node(Some(1), call, true),
                node(Some(2), result, false),
                node(Some(3), answer.clone(), true),
            ],
            one(0.2),
            json!({}),
        )],
    );
    let e2 = episode(
        "e2",
        Some("g1"),
        train(3),
        vec![trace(
            "t2",
            vec![
                node(None, sys, false),
                node(Some(0), user.clone(), false),
                node(Some(1), json!({"role": "assistant", "content": "summary"}), true),
                node(Some(1), json!({"role": "assistant", "content": "5"}), true),
            ],
            json!({"correct": {"score": 0.0, "weight": 1.0}, "format": null}),
            json!({}),
        )],
    );
    // e3: the sandbox failed, nothing was scored. e4: no trace at all.
    let e3 = episode(
        "e3",
        Some("g2"),
        train(4),
        vec![trace(
            "t3",
            vec![node(None, user.clone(), false)],
            json!({"correct": null}),
            json!({"ok": false, "has_error": true, "stop_condition": "error",
                "errors": [{"type": "SandboxError", "message": "x", "attempt": 1}]}),
        )],
    );
    let e4 = episode("e4", Some("g2"), train(4), vec![]);
    std::fs::write(stream.join("00000.jsonl"), [&e1, &e2, &e3, &e4].map(|e| e.to_string() + "\n").concat()).unwrap();
    // A sealed chunk: e5 an eval (no step; the task by its hash), e6 two agents, one dropped.
    let mut e5 = episode(
        "e5",
        None,
        json!({"type": "eval", "id": "ev"}),
        vec![trace(
            "t5",
            vec![node(None, user.clone(), false), node(Some(0), answer.clone(), true)],
            one(1.0),
            json!({}),
        )],
    );
    e5["task"] = json!({"type": "math", "data": {}, "hash": "abc"});
    let e6 = episode(
        "e6",
        Some("g3"),
        train(4),
        vec![
            trace(
                "t6a",
                vec![node(None, user.clone(), false), node(Some(0), answer.clone(), true)],
                one(0.0),
                json!({}),
            ),
            trace(
                "t6b",
                vec![node(None, user, false), node(Some(0), answer, true)],
                one(0.0),
                json!({"dropped": "filtered", "/agent/name": "second"}),
            ),
        ],
    );
    std::fs::write(stream.join("00001.jsonl.zst"), seekable(&[&e5, &e6])).unwrap();
    // Chunk 0 while it is being sealed: the twin is there too (and a half-written one).
    std::fs::write(stream.join("00000.jsonl.zst"), seekable(&[&e1, &e2, &e3, &e4])).unwrap();
    std::fs::write(stream.join("00002.jsonl.zst.tmp"), b"half").unwrap();
    std::fs::write(traces.join("stream.index.jsonl"), "{}\n").unwrap();
    // The orchestrator's updates: arrival, then the batch that took the trace (its advantage).
    let upd = |id: &str, info: Value| json!({"trace_id": id, "chunk": 0, "offset": 0, "info": info}).to_string() + "\n";
    let arrival = json!({"kind": "train", "arrival": {"step": 4, "time": 1.0}});
    let ship = |a: f64| json!({"effective": true, "ship": {"step": 5, "time": 2.0}, "advantage": a, "advantage_branches": [0]});
    // A producer whose index is missing: its own stream is read.
    std::fs::create_dir_all(notes.join("late")).unwrap();
    let late = json!({"version": 2, "trace_id": "t6b", "info": {"advantage": 0.3}, "branches": []});
    std::fs::write(notes.join("late/00000.jsonl"), late.to_string() + "\n").unwrap();
    let orchestrator = [
        upd("t1", arrival.clone()),
        upd("t2", arrival),
        upd("t1", json!({"advantage": 9.0})),
        upd("t1", ship(0.55)),
        upd("t2", ship(-0.55)),
        upd("t6a", ship(0.0)),
    ];
    std::fs::write(notes.join("orchestrator.index.jsonl"), orchestrator.concat()).unwrap();
    std::fs::write(notes.join("trainer.index.jsonl"), upd("t1", json!({"kind": "train"}))).unwrap();

    let files = files_in(&traces).unwrap();
    let names: Vec<&str> = files.iter().map(|f| f.file_name().unwrap().to_str().unwrap()).collect();
    assert_eq!(names, ["00000.jsonl", "00001.jsonl.zst"]);
    let data = dir.path().join("index");
    let d = import_with(&data, &files, None, Some("prime"), &[]).unwrap();
    // Conservation: 6 episodes; 1 + 1 + 1 + 0 + 1 + 2 traces; one episode with none.
    assert_eq!((d.preset.as_str(), d.rows, d.trajectories, d.empty), ("verifiers/episodes", 6, 6, 1));
    let q = index(&data);
    let rows = q
        .table(
            "SELECT group_id, task_id, train_step, reward, advantage, infra, exit_status, model, reward_parts \
             FROM trajectories WHERE dataset = 'prime' ORDER BY path",
        )
        .unwrap()
        .rows;
    let s = |x: &str| Some(x.to_string());
    let num = |c: &Option<String>| c.as_ref().map(|x| x.parse::<f64>().unwrap());
    let head = |r: &Vec<Option<String>>| {
        (r[0].clone(), r[1].clone(), num(&r[2]), num(&r[3]), num(&r[4]), r[5].clone(), r[6].clone())
    };
    assert_eq!(head(&rows[0]), (s("g1"), s("t"), Some(3.0), Some(1.1), Some(0.55), s("false"), s("done")));
    assert_eq!(rows[0][7..], [s("Qwen/Qwen3-4B"), s(r#"{"correct":1.0,"format":0.1}"#)]);
    assert_eq!(head(&rows[1]), (s("g1"), s("t"), Some(3.0), Some(0.0), Some(-0.55), s("false"), s("done")));
    // Not scored is not zero; a failed sandbox is the environment's.
    assert_eq!(head(&rows[2]), (s("g2"), s("t"), Some(4.0), None, None, s("true"), s("error: SandboxError")));
    assert_eq!(head(&rows[3]), (None, s("abc"), None, Some(1.5), None, s("false"), s("done")));
    assert_eq!(head(&rows[4]), (s("g3"), s("t"), Some(4.0), Some(1.0), Some(0.0), s("false"), s("done")));
    assert_eq!(head(&rows[5]), (s("g3"), s("t"), Some(4.0), Some(1.0), Some(0.3), s("true"), s("dropped: filtered")));
    // The tool call has its result; the thinking is kept; the fork says what was left out.
    let calls = q.table("SELECT count(*), count(result_seq) FROM tool_calls").unwrap().rows;
    assert_eq!(calls[0], [s("1"), s("1")]);
    let k = q.table("SELECT count(*) FROM steps WHERE kind = 'thinking'").unwrap().rows;
    assert_eq!(k[0][0].as_deref(), Some("1"));
    let fork = std::fs::read_to_string(d.dir.join("rows/00000001-0.jsonl")).unwrap();
    assert!(fork.contains("2 个分支") && fork.contains("1 条消息") && fork.contains(r#""text":"5""#), "{fork}");
    assert!(!fork.contains("summary"));
    assert!(fork.contains("训练用的优势记在第 1 个分支上"), "{fork}");
}

/// A sealed prime-rl chunk: zstd in several frames, then the seekable format's seek table in a
/// skippable frame (magic 0x184D2A5E), as `pyzstd.SeekableZstdFile` writes it.
fn seekable(episodes: &[&Value]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut table = Vec::new();
    for e in episodes {
        let raw = e.to_string() + "\n";
        let frame = zstd::encode_all(raw.as_bytes(), 3).unwrap();
        table.extend((frame.len() as u32).to_le_bytes());
        table.extend((raw.len() as u32).to_le_bytes());
        out.extend(frame);
    }
    table.extend((episodes.len() as u32).to_le_bytes());
    table.push(0);
    table.extend(0x8F92_EAB1u32.to_le_bytes());
    out.extend(0x184D_2A5Eu32.to_le_bytes());
    out.extend((table.len() as u32).to_le_bytes());
    out.extend(table);
    out
}
