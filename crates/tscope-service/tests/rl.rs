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
    let thinking =
        q.table("SELECT sum(thinking_without_text) FROM trajectories WHERE dataset = 'vf-new'").unwrap().rows;
    assert_eq!(thinking[0][0].as_deref(), Some("0"));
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
    let mut v = row("user: c?", "no", 0.0, 3);
    v["uid"] = json!("g_1_1_0");
    jsonl(&uid, &[u, v]);
    import_with(&data, &[uid], None, Some("verl-uid"), &[]).unwrap();
    let q = index(&data);
    let old = groups(&q, "verl-old");
    let mut got: Vec<(i64, f64, bool)> = old.values().map(|v| (v.0, v.1, v.3)).collect();
    got.sort_by(|a, b| a.1.total_cmp(&b.1));
    assert_eq!(got, [(2, 1.0, true), (2, 1.0, true), (2, 2.0, true)]);
    let new = groups(&q, "verl-uid");
    assert_eq!(new.into_iter().collect::<Vec<_>>(), [("g_1".to_string(), (2, 1.0, 0.0, false))]);
    let parts = q.table("SELECT DISTINCT reward_parts FROM trajectories WHERE reward = 1").unwrap().rows;
    assert_eq!(parts[0][0].as_deref(), Some(r#"{"acc":1.0}"#));
}
