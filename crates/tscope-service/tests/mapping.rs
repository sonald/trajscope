//! 06 M6-8: a mapping you make. Rows no preset knows are previewed with a mapping edited by
//! hand (what each field finds, before anything is imported), saved as one of yours, and from
//! then on matched before the presets; the CLI takes a mapping file too (tested in tscope-cli). Synthetic rows.

use serde_json::{Value, json};
use tscope_adapters::hf::{Mapping, Shape};
use tscope_service::datasets::{
    PREVIEW_FIELDS, import_mapped, presets, preview, read_mapping, save_mapping, sniff, used_columns, user_mappings,
};

fn rows() -> Vec<Value> {
    (0..4)
        .map(|i| {
            json!({"q_id": format!("q{}", i / 2), "attempt": i % 2, "meta": {"score": if i == 3 { Value::Null } else { json!(i as f64 / 2.0) }},
                "conv": [{"role": "user", "content": format!("Question   {}\nplease", i / 2)},
                         {"role": "assistant", "content": "", "tool_calls": [{"id": "a", "type": "function", "function": {"name": "bash", "arguments": "{\"command\": \"ls\"}"}}]},
                         {"role": "tool", "tool_call_id": "a", "content": "x"},
                         {"role": "assistant", "content": "done"}]})
        })
        .collect()
}

#[test]
fn a_mapping_made_by_hand_previews_saves_and_is_matched_first() {
    let rows = rows();
    let builtin = presets(None);
    assert!(sniff(&builtin, &rows[0]).is_none(), "no preset knows these columns");

    // A first try: the steps column is wrong, the reward path too.
    let mut m = Mapping { name: "mine/qa".into(), ..Default::default() };
    m.fields.task_id = Some("q_id".into());
    m.fields.reward = Some("score".into());
    m.steps.shape = Shape::OpenaiMessages;
    m.steps.column = "messages".into();
    let p = preview(&rows, &m);
    let found = |p: &tscope_service::datasets::Preview, k: &str| p.found.iter().find(|f| f.0 == k).unwrap().1;
    assert_eq!(p.found.len(), PREVIEW_FIELDS.len());
    assert_eq!((p.rows, p.trajectories.len()), (4, 4));
    assert_eq!((found(&p, "task_id"), found(&p, "reward"), found(&p, "events")), (4, 0, 0));

    // Fixed: every row has steps and a task; the null score stays missing.
    m.fields.reward = Some("meta.score".into());
    m.fields.sample = Some("attempt".into());
    m.steps.column = "conv".into();
    let p = preview(&rows, &m);
    assert_eq!((found(&p, "task_id"), found(&p, "reward"), found(&p, "events")), (4, 3, 4));
    let t = &p.trajectories[1];
    assert_eq!((t.task.as_deref(), t.reward, t.events, t.calls), (Some("q0"), Some(0.5), 4, 1));
    assert_eq!(t.first, "Question 0 please", "whitespace folded");
    assert_eq!(p.trajectories[3].reward, None);

    // Saved: it reads back the same, with the columns it uses to recognise a file.
    let config = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(config.path().join("mappings")).unwrap();
    std::fs::write(config.path().join("mappings/broken.toml"), "name = ").unwrap();
    assert_eq!(used_columns(&m), ["q_id", "meta", "attempt", "conv"]);
    let path = save_mapping(config.path(), &m).unwrap();
    assert!(path.ends_with("mappings/mine__qa.toml"), "{path:?}");
    let mine = user_mappings(Some(config.path()));
    assert_eq!(mine.len(), 1, "the broken file is left out");
    assert_eq!(mine[0].sniff, ["q_id", "meta", "attempt", "conv"]);
    assert_eq!(Mapping { sniff: vec![], ..mine[0].clone() }, m);
    let all = presets(Some(config.path()));
    assert_eq!(all[0].name, "mine/qa", "yours come first");
    assert_eq!(sniff(&all, &rows[0]).unwrap().name, "mine/qa");
    assert_eq!(read_mapping(&path).unwrap(), mine[0]);

    // Imported with it: the preview said what the trajectories hold.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("rows.jsonl");
    std::fs::write(&file, rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
    let d = import_mapped(&dir.path().join("index"), &[file], Some(m), None, &[]).unwrap();
    assert_eq!((d.name.as_str(), d.preset.as_str(), d.rows, d.trajectories), ("mine/qa", "mine/qa", 4, 4));
}

#[test]
fn a_mapping_that_uses_no_column_is_not_saved() {
    let config = tempfile::tempdir().unwrap();
    let m = Mapping { name: "empty".into(), ..Default::default() };
    assert!(save_mapping(config.path(), &m).is_err());
}

#[test]
fn the_editor_shows_what_each_change_makes() {
    use tscope_service::mapedit::{Field, MapEdit};
    let config = tempfile::tempdir().unwrap();
    let cols = vec!["attempt".to_string(), "conv".into(), "meta".into(), "q_id".into()];
    let mut e = MapEdit::new("demo/qa", rows(), cols.clone(), Some(config.path()));
    assert_eq!(e.preset, None);
    assert_eq!(e.get(Field::Steps), "conv", "the first column holding a list");
    assert_eq!(e.mapping.name, "我的/demo/qa");
    assert_eq!(e.status(), "你改的映射 我的/demo/qa，还没存");
    assert_eq!(e.found_line(), "4 行 → 4 条轨迹 · 题目 0/4 · 奖励 0/4 · 步骤 4/4");
    e.set(Field::Task, " q_id ");
    e.set(Field::Reward, "meta.score");
    assert_eq!(e.found_line(), "4 行 → 4 条轨迹 · 题目 4/4 · 奖励 3/4 · 步骤 4/4");
    assert_eq!(e.sample_lines(1), ["题目 q0 · 奖励 0 · 4 步 · Question 0 please"]);
    e.set(Field::Steps, "");
    assert!(e.found_line().ends_with("步骤 0/4"), "{}", e.found_line());
    assert_eq!(e.status(), "认不出这是哪种数据集：改一下映射");
    e.set(Field::Steps, "conv");
    let first = e.shape_name();
    e.next_shape();
    assert_ne!(e.shape_name(), first);
    for _ in 1..tscope_service::mapedit::SHAPES.len() {
        e.next_shape();
    }
    assert_eq!(e.shape_name(), first, "round and back");
    let path = e.save(config.path()).unwrap();
    assert!(path.is_file());
    assert_eq!(e.status(), "用你的映射 我的/demo/qa");
    assert_eq!(e.to_import().unwrap().name, "我的/demo/qa");

    // Next time the same rows are recognised by it.
    let again = MapEdit::new("demo/qa", rows(), cols, Some(config.path()));
    assert_eq!(again.status(), "认作 我的/demo/qa");
    assert_eq!(again.to_import(), None);
    assert_eq!(again.found_line(), "4 行 → 4 条轨迹 · 题目 4/4 · 奖励 3/4 · 步骤 4/4");
}

#[test]
fn changing_a_preset_makes_it_yours() {
    use tscope_service::mapedit::{Field, MapEdit};
    let (_, rows) = fixtures_gen::dataset_rows().remove(0);
    let mut e = MapEdit::new("demo/swe", rows, vec![], None);
    let preset = e.preset.clone().unwrap();
    assert_eq!(e.status(), format!("认作 {preset}"));
    let task = e.get(Field::Task);
    e.set(Field::Task, &task);
    assert_eq!(e.preset.as_deref(), Some(preset.as_str()), "the same value is no change");
    e.set(Field::Model, "nothing.here");
    assert_eq!((e.preset.as_deref(), e.mapping.name.as_str()), (None, "我的/demo/swe"));
    assert!(e.mapping.sniff.is_empty(), "matched again by the columns it uses once saved");
}
