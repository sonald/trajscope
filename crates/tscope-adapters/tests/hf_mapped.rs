//! 05 M3-1: every sample row in `design/samples/hf` opens through its preset. Only counts and
//! kinds are checked (the samples are public data kept for design, not for snapshots).

use std::path::{Path, PathBuf};

use serde_json::Value;
use tscope_adapters::{dataset, hf};
use tscope_model::{EventKind, ToolKind, Trajectory};

fn samples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../design/samples/hf")
}

/// Rows of a datasets-server answer: `{row}` or `{rows: [{row}]}`.
fn rows(file: &str) -> Vec<Value> {
    let v: Value = serde_json::from_slice(&std::fs::read(samples().join(file)).unwrap()).unwrap();
    match v.get("rows").and_then(Value::as_array) {
        Some(rs) => rs.iter().filter_map(|r| r.get("row").cloned()).collect(),
        None => vec![v.get("row").cloned().unwrap()],
    }
}

/// Convert, write each trajectory's normalised file, read it back.
fn open(row: &Value, dataset: &str, idx: u64, dir: &Path) -> (String, Vec<Trajectory>) {
    let m = hf::sniff(row).expect("a preset recognises the row");
    let ts = hf::convert(row, &m, dataset, idx)
        .into_iter()
        .map(|n| {
            let p = dir.join(format!("{idx}-{}.jsonl", n.sample.unwrap_or(0)));
            std::fs::write(&p, n.to_jsonl()).unwrap();
            assert!(dataset::sniff(&std::fs::read(&p).unwrap()));
            dataset::read_file(&p).unwrap()
        })
        .collect();
    (m.name, ts)
}

fn calls(t: &Trajectory) -> Vec<&tscope_model::ToolCall> {
    t.events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::ToolCall(c) => Some(c),
            _ => None,
        })
        .collect()
}

fn prompts(t: &Trajectory) -> usize {
    t.events.iter().filter(|e| matches!(e.kind, EventKind::Prompt { .. })).count()
}

#[test]
fn hf_mapped_samples_open() {
    let dir = tempfile::tempdir().unwrap();
    let cases = [
        ("nebius__SWE-agent-trajectories.row0.json", "nebius/SWE-agent-trajectories"),
        ("nebius__SWE-rebench-leaderboard-trajectories.row0.json", "nebius/SWE-rebench-leaderboard-trajectories"),
        ("SWE-Gym__OpenHands-Sampled-Trajectories.row0.json", "SWE-Gym/OpenHands-Sampled-Trajectories"),
        ("open-thoughts__AgentTrove.row0.json", "open-thoughts/AgentTrove"),
        ("open-r1__OpenR1-Math-220k.row0.json", "open-r1/OpenR1-Math-220k"),
        ("OpenHands__CodeScout_Training_Rollouts.rows0-23.json", "OpenHands/CodeScout_Training_Rollouts"),
        ("OpenHands__CodeScout_Training_Rollouts.one-task.json", "OpenHands/CodeScout_Training_Rollouts"),
    ];
    for (file, preset) in cases {
        for (i, row) in rows(file).iter().enumerate() {
            let (name, ts) = open(row, preset, i as u64, dir.path());
            assert_eq!(name, preset, "{file}");
            for t in &ts {
                assert!(t.counts.conserved(), "{file} row {i}");
                assert_eq!(t.counts.broken + t.counts.unknown, 0, "{file} row {i}");
                assert!(prompts(t) >= 1, "{file} row {i}: no prompt");
                let e = t.eval.as_ref().expect("dataset trajectories carry their scoring");
                assert_eq!((e.dataset.as_str(), e.row), (preset, i as u64));
            }
        }
    }
}

#[test]
fn hf_mapped_shapes_and_scores() {
    let dir = tempfile::tempdir().unwrap();
    let one = |file: &str, preset: &str| open(&rows(file)[0], preset, 0, dir.path()).1;

    // SWE-agent: the actions written in the text become shell commands with their output.
    let t = &one("nebius__SWE-agent-trajectories.row0.json", "nebius/SWE-agent-trajectories")[0];
    let c = calls(t);
    assert!(c.len() > 20, "{}", c.len());
    assert!(c.iter().all(|c| c.kind == ToolKind::Shell));
    let without: usize = c.iter().filter(|c| c.result.is_none()).count();
    assert!(without <= 1, "{without} actions without output (only the last may have none)");
    let e = t.eval.as_ref().unwrap();
    assert_eq!((e.reward, e.resolved), (Some(0.0), Some(false)), "target false is a reward of 0, not none");
    assert!(e.exit_status.is_some());

    // SWE-rebench: the event list inside a JSON string.
    let t =
        &one("nebius__SWE-rebench-leaderboard-trajectories.row0.json", "nebius/SWE-rebench-leaderboard-trajectories")
            [0];
    assert_eq!(calls(t).len(), 62);
    assert!(calls(t).iter().all(|c| c.result.is_some()));
    assert_eq!(t.eval.as_ref().unwrap().resolved, Some(true));

    // SWE-Gym: OpenHands' editor tool is read / write / edit by its command.
    let t = &one("SWE-Gym__OpenHands-Sampled-Trajectories.row0.json", "SWE-Gym/OpenHands-Sampled-Trajectories")[0];
    let kinds: Vec<ToolKind> = calls(t).iter().map(|c| c.kind).collect();
    assert_eq!(kinds.len(), 6);
    assert!(kinds.iter().all(|k| matches!(k, ToolKind::Read | ToolKind::Write | ToolKind::Edit)), "{kinds:?}");
    assert!(calls(t).iter().all(|c| c.path.is_some()));
    assert!(
        calls(t).iter().rev().skip(1).all(|c| c.result.is_some()),
        "only the last call may end the run without output"
    );

    // AgentTrove: no reward in the row — none, not 0.
    let t = &one("open-thoughts__AgentTrove.row0.json", "open-thoughts/AgentTrove")[0];
    assert_eq!(t.eval.as_ref().unwrap().reward, None);
    assert!(!calls(t).is_empty());

    // OpenR1: one row, two samples in one group, scored true and false.
    let ts = one("open-r1__OpenR1-Math-220k.row0.json", "open-r1/OpenR1-Math-220k");
    let scores: Vec<(Option<u32>, Option<f64>)> =
        ts.iter().map(|t| t.eval.as_ref().map(|e| (e.sample, e.reward)).unwrap()).collect();
    assert_eq!(scores, [(Some(0), Some(1.0)), (Some(1), Some(0.0))]);
    let groups: Vec<_> = ts.iter().map(|t| t.eval.as_ref().unwrap().group.clone()).collect();
    assert!(groups[0].is_some() && groups[0] == groups[1]);

    // CodeScout: the reward is the sum of three parts; group, sample and step come along.
    let rs = rows("OpenHands__CodeScout_Training_Rollouts.one-task.json");
    assert_eq!(rs.len(), 4);
    let ts: Vec<Trajectory> = rs.iter().enumerate().flat_map(|(i, r)| open(r, "cs", i as u64, dir.path()).1).collect();
    for t in &ts {
        let e = t.eval.as_ref().unwrap();
        let parts: f64 = e
            .reward_parts
            .iter()
            .filter(|(k, _)| matches!(k.as_str(), "file_reward" | "module_reward" | "entity_reward"))
            .map(|p| p.1)
            .sum();
        assert!((e.reward.unwrap() - parts).abs() < 1e-9);
        assert_eq!(e.reward_parts.len(), 5);
        assert!(e.sample.is_some() && e.train_step.is_some() && e.group.is_some());
        assert_eq!(e.pass_at, Some(3.0));
        assert!(calls(t).iter().any(|c| c.kind == ToolKind::Shell));
    }
    let samples: std::collections::BTreeSet<u32> = ts.iter().filter_map(|t| t.eval.as_ref().unwrap().sample).collect();
    assert_eq!(samples.len(), 4);
}
