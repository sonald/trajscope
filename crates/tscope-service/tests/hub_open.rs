//! 06 M6-8 in the terminal's shell: `o` on 数据集 opens 打开 HuggingFace 数据集, against a fake
//! Hub on localhost. The first rows are previewed, the mapping changed one row at a time and
//! saved, and Enter downloads, imports with it and indexes; the task table opens. Synthetic rows.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tscope_service::shell::Shell;

fn fake_hub(files: Vec<(&'static str, Vec<u8>)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let files: HashMap<String, Vec<u8>> = files.into_iter().map(|(p, b)| (p.to_string(), b)).collect();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut conn) = conn else { continue };
            let mut reader = BufReader::new(conn.try_clone().unwrap());
            let mut first = String::new();
            if reader.read_line(&mut first).is_err() {
                continue;
            }
            let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
            let mut range = None::<(usize, usize)>;
            loop {
                let mut h = String::new();
                if reader.read_line(&mut h).is_err() || h.trim().is_empty() {
                    break;
                }
                if let Some(v) = h.to_ascii_lowercase().strip_prefix("range: bytes=") {
                    let (a, b) = v.trim().split_once('-').unwrap();
                    range = Some((a.parse().unwrap(), b.parse::<usize>().map_or(usize::MAX, |b| b + 1)));
                }
            }
            let mut send = |status: &str, body: &[u8]| {
                let _ =
                    write!(conn, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = conn.write_all(body);
            };
            if path == "/api/datasets/demo/qa/revision/main" {
                send("200 OK", json!({ "sha": "c0ffee" }).to_string().as_bytes());
            } else if path.starts_with("/api/datasets/demo/qa/tree/") {
                let list: Vec<_> =
                    files.iter().map(|(p, b)| json!({"type": "file", "path": p, "size": b.len()})).collect();
                send("200 OK", json!(list).to_string().as_bytes());
            } else if let Some(bytes) = path
                .strip_prefix("/datasets/demo/qa/resolve/")
                .and_then(|r| r.split_once('/'))
                .and_then(|(_, p)| files.get(p))
            {
                match range {
                    Some((a, b)) => send("206 Partial Content", &bytes[a..b.min(bytes.len())]),
                    None => send("200 OK", bytes),
                }
            } else {
                send("404 Not Found", b"");
            }
        }
    });
    url
}

fn rows() -> Vec<u8> {
    (0..6)
        .map(|i| {
            json!({"q_id": format!("q{}", i / 3), "meta": {"score": (i % 3) as f64},
                "conv": [{"role": "user", "content": format!("Question {}", i / 3)}, {"role": "assistant", "content": "an answer"}]})
            .to_string()
                + "\n"
        })
        .collect::<String>()
        .into_bytes()
}

fn settle(sh: &mut Shell) -> Value {
    let start = Instant::now();
    loop {
        sh.poll();
        if !sh.busy() {
            return sh.vm();
        }
        assert!(start.elapsed() < Duration::from_secs(20), "still busy");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn keys(sh: &mut Shell, ks: &str) {
    for k in ks.split_whitespace() {
        sh.key(k);
    }
}

#[test]
fn open_preview_change_save_and_get_a_hub_dataset() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("index");
    let config = dir.path().join("config");
    let mut sh = Shell::new(&data, 0);
    sh.hub_endpoint = Some(fake_hub(vec![("data/train.jsonl", rows())]));
    sh.config_dir = Some(config.clone());
    sh.enter_datasets();
    assert!(sh.key("o"));
    let vm = sh.vm();
    assert_eq!(vm["hub_open"]["stage"], "typing");
    assert_eq!(vm["hub_open"]["typing"], true);
    sh.type_text("demo");
    sh.key("enter");
    assert_eq!(sh.vm()["hub_open"]["note"], "写成 组织/名字");
    sh.type_text("/qa");
    sh.key("enter");
    let vm = settle(&mut sh);
    let h = &vm["hub_open"];
    assert_eq!(h["stage"], "listed", "{h}");
    assert_eq!(h["typing"], false);
    assert!(h["size"].as_str().unwrap().starts_with("要下载"), "{h}");
    assert_eq!(h["status"], "你改的映射 我的/demo/qa，还没存");
    assert_eq!(h["found"], "5 行 → 5 条轨迹 · 题目 0/5 · 奖励 0/5 · 步骤 5/5");
    assert_eq!(h["samples"].as_array().unwrap().len(), 3);
    assert_eq!(h["help"], "Enter 下载并打开 · m 改映射 · Esc 关掉");

    // 改映射: row 0 is the shape, then the fields; j twice is 题面, once more 题目.
    keys(&mut sh, "m j j j");
    let h = sh.vm()["hub_open"].clone();
    assert_eq!(h["stage"], "mapping");
    assert_eq!(h["columns"], "conv、meta、q_id");
    let rows = h["rows"].as_array().unwrap();
    assert_eq!(rows[0]["label"], "步骤的样子");
    assert_eq!((rows[3]["label"].as_str(), rows[3]["at"].as_bool()), (Some("题目"), Some(true)));
    sh.key("enter");
    assert_eq!(sh.vm()["hub_open"]["typing"], true);
    sh.type_text("q_id");
    sh.key("enter");
    keys(&mut sh, "j j j j enter");
    sh.type_text("meta.scor");
    sh.key("escape");
    assert_eq!(sh.vm()["hub_open"]["found"], "5 行 → 5 条轨迹 · 题目 5/5 · 奖励 0/5 · 步骤 5/5", "Esc: not changed");
    sh.key("enter");
    sh.type_text("meta.score");
    sh.key("enter");
    assert_eq!(sh.vm()["hub_open"]["found"], "5 行 → 5 条轨迹 · 题目 5/5 · 奖励 5/5 · 步骤 5/5");
    sh.key("w");
    let h = sh.vm()["hub_open"].clone();
    assert!(h["note"].as_str().unwrap().starts_with("存好了"), "{h}");
    assert_eq!(h["status"], "用你的映射 我的/demo/qa");
    assert_eq!(std::fs::read_dir(config.join("mappings")).unwrap().count(), 1);

    // Back, and Enter: downloaded, imported with it, indexed, the task table shows.
    sh.key("escape");
    assert_eq!(sh.vm()["hub_open"]["stage"], "listed");
    sh.key("enter");
    let vm = settle(&mut sh);
    assert!(vm["hub_open"].is_null(), "{}", vm["hub_open"]);
    assert_eq!(vm["screen"], "tasks");
    assert_eq!(vm["notice"], "demo/qa 导入好了");
    let tasks = vm["page"].to_string();
    assert!(tasks.contains("q0") && tasks.contains("q1"), "{tasks}");
}

#[test]
fn escape_closes_and_a_hub_that_is_not_there_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut sh = Shell::new(&dir.path().join("index"), 0);
    sh.hub_endpoint = Some("http://127.0.0.1:9".into());
    sh.enter_datasets();
    sh.key("o");
    sh.type_text("demo/none");
    sh.key("enter");
    let vm = settle(&mut sh);
    assert_eq!(vm["hub_open"]["stage"], "failed");
    assert!(vm["hub_open"]["note"].as_str().unwrap().contains("连不上"), "{}", vm["hub_open"]);
    sh.key("escape");
    assert!(sh.vm()["hub_open"].is_null());
    assert_eq!(sh.vm()["screen"], "datasets");
}

#[test]
fn a_late_answer_does_not_land_on_the_box_opened_since() {
    let dir = tempfile::tempdir().unwrap();
    let mut sh = Shell::new(&dir.path().join("index"), 0);
    sh.hub_endpoint = Some(fake_hub(vec![("data/train.jsonl", rows())]));
    sh.config_dir = Some(dir.path().join("config"));
    sh.enter_datasets();
    sh.key("o");
    sh.type_text("demo/qa");
    sh.key("enter");
    settle(&mut sh);
    // Enter downloads; the box is closed and another opened before the download is done.
    keys(&mut sh, "enter escape o");
    sh.type_text("demo/zz");
    let vm = settle(&mut sh);
    let h = &vm["hub_open"];
    assert_eq!((h["stage"].as_str(), h["name"].as_str()), (Some("typing"), Some("demo/zz")), "{h}");
    assert_eq!(vm["screen"], "datasets");
    assert_eq!(vm["notice"], "demo/qa 导入好了，在数据集页");
}
