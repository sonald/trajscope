//! 06 M6-8: `tscope dataset peek` on a file here, with a mapping file: what each field finds
//! and each trajectory's task, reward and steps, nothing imported. Synthetic rows.

use std::process::Command;

#[test]
fn peek_a_file_with_a_mapping_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("rows.jsonl");
    let row = |i: u32| {
        serde_json::json!({"q_id": format!("q{i}"), "meta": {"score": i},
            "conv": [{"role": "user", "content": "hi"}, {"role": "assistant", "content": "yo"}]})
        .to_string()
            + "\n"
    };
    std::fs::write(&file, row(1) + &row(2) + &row(3)).unwrap();
    let map = dir.path().join("m.toml");
    std::fs::write(
        &map,
        "name = \"mine/qa\"\n[fields]\ntask_id = \"q_id\"\nreward = \"meta.score\"\n[steps]\ncolumn = \"conv\"\n",
    )
    .unwrap();
    let config = dir.path().join("config");
    let run = |extra: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_tscope"))
            .args(["dataset", "peek"])
            .arg(&file)
            .args(extra)
            .env("TSCOPE_CONFIG_DIR", &config)
            .output()
            .unwrap();
        (out.status.code(), String::from_utf8_lossy(&out.stdout).to_string())
    };
    let (code, text) = run(&["--rows", "2"]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("没有一个预设"), "{text}");
    let (code, text) = run(&["--rows", "2", "--mapping", map.to_str().unwrap()]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("列：conv、meta、q_id"), "{text}");
    assert!(text.contains("映射：mine/qa"), "{text}");
    assert!(text.contains("2 行 → 2 条轨迹；取到：题目 2/2，组 0/2，训练步 0/2，奖励 2/2"), "{text}");
    assert!(text.contains("行 1  题目 q2  组 —  步 —  奖励 2  2 步（0 次调用）  hi"), "{text}");
    assert!(!dir.path().join("index").exists());
}
