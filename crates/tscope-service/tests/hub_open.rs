//! 06 M6-8 in the terminal's shell: `o` on 数据集 opens 打开 HuggingFace 数据集, against a fake
//! Hub on localhost. The first rows are previewed, the mapping changed one row at a time and
//! saved, and Enter downloads, imports with it and indexes; the task table opens. Synthetic rows.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tscope_service::shell::Shell;

/// How the fake Hub sends a file: whole; the first time only half and then the connection
/// closes; or half, then nothing until `go` is set.
#[derive(Clone)]
enum Mode {
    Whole,
    BreakOnce,
    Stall(Arc<AtomicBool>),
}

fn fake_hub(files: Vec<(&'static str, Vec<u8>)>) -> String {
    fake_hub_with(files.into_iter().map(|(p, b)| (p, b, Mode::Whole)).collect(), Default::default())
}

/// The Hub for `demo/qa`; `asked` counts the requests for each file's bytes.
fn fake_hub_with(files: Vec<(&'static str, Vec<u8>, Mode)>, asked: Arc<Mutex<HashMap<String, usize>>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let order: Vec<(String, usize)> = files.iter().map(|(p, b, _)| (p.to_string(), b.len())).collect();
    let files: HashMap<String, (Vec<u8>, Mode)> = files.into_iter().map(|(p, b, m)| (p.to_string(), (b, m))).collect();
    let files = Arc::new(files);
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut conn) = conn else { continue };
            let (files, order, asked) = (files.clone(), order.clone(), asked.clone());
            std::thread::spawn(move || {
                let mut reader = BufReader::new(conn.try_clone().unwrap());
                let mut first = String::new();
                if reader.read_line(&mut first).is_err() {
                    return;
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
                let head = |conn: &mut std::net::TcpStream, status: &str, len: usize| {
                    let _ = write!(conn, "HTTP/1.1 {status}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n");
                };
                if path == "/api/datasets/demo/qa/revision/main" {
                    let b = json!({ "sha": "c0ffee" }).to_string();
                    head(&mut conn, "200 OK", b.len());
                    let _ = conn.write_all(b.as_bytes());
                } else if path.starts_with("/api/datasets/demo/qa/tree/") {
                    let list: Vec<_> =
                        order.iter().map(|(p, n)| json!({"type": "file", "path": p, "size": n})).collect();
                    let b = json!(list).to_string();
                    head(&mut conn, "200 OK", b.len());
                    let _ = conn.write_all(b.as_bytes());
                } else if let Some((p, (bytes, mode))) = path
                    .strip_prefix("/datasets/demo/qa/resolve/")
                    .and_then(|r| r.split_once('/'))
                    .and_then(|(_, p)| files.get_key_value(p))
                {
                    let (a, b) = range.unwrap_or((0, bytes.len()));
                    let body = &bytes[a..b.min(bytes.len())];
                    head(&mut conn, if range.is_some() { "206 Partial Content" } else { "200 OK" }, body.len());
                    // A preview's Range request is always whole; a download's (from 0, or resumed) may not be.
                    let download = range.is_none() || b == usize::MAX;
                    let n = if download {
                        let mut a = asked.lock().unwrap();
                        let n = a.entry(p.clone()).or_default();
                        *n += 1;
                        *n
                    } else {
                        0
                    };
                    match mode {
                        Mode::BreakOnce if download && n == 1 => {
                            let _ = conn.write_all(&body[..body.len() / 2]);
                        }
                        Mode::Stall(go) if download => {
                            let _ = conn.write_all(&body[..body.len() / 2]);
                            let _ = conn.flush();
                            while !go.load(Ordering::SeqCst) {
                                std::thread::sleep(Duration::from_millis(5));
                            }
                            let _ = conn.write_all(&body[body.len() / 2..]);
                        }
                        _ => {
                            let _ = conn.write_all(body);
                        }
                    }
                } else {
                    head(&mut conn, "404 Not Found", 0);
                }
            });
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
    // Before downloading: what it is read as, the files, the first 3 rows as read.
    assert_eq!(h["title"], "认不出这是哪种数据集");
    assert_eq!(h["status"], "你改的映射 我的/demo/qa，还没存");
    assert_eq!(h["found"], "5 行 → 5 条轨迹 · 题目 0/5 · 奖励 0/5 · 步骤 5/5");
    assert_eq!(h["files"]["line"], format!("1 个 jsonl · 共 {} 字节", rows().len()));
    assert_eq!(h["files"]["here"], "本机还没有");
    assert!(h["files"]["to"].as_str().unwrap().ends_with("downloads/demo__qa"), "{h}");
    assert_eq!(h["reads"].as_array().unwrap().len(), 3);
    assert_eq!(h["reads"][0]["text"], "0 步 · 没评测");
    assert_eq!(h["foot"], "下好后导入，索引建好直接进题目表");
    assert_eq!(h["help"], "Enter 下载并打开 · m 改映射 · Esc 取消");

    // 改映射: Enter takes the next column that fits (meta.score, then q_id) for 题目.
    keys(&mut sh, "m");
    let h = sh.vm()["hub_open"].clone();
    assert_eq!(h["stage"], "mapping");
    assert_eq!(h["mapping"]["title"], "改映射 · demo/qa");
    let labels: Vec<&str> = h["rows"].as_array().unwrap().iter().map(|r| r["label"].as_str().unwrap()).collect();
    assert_eq!(labels, ["题目", "轨迹", "一步的样子", "结果", "奖励", "结束方式", "分组", "更多"]);
    assert_eq!((h["rows"][0]["value"].as_str(), h["rows"][0]["at"].as_bool()), (Some("（没有）"), Some(true)));
    keys(&mut sh, "enter enter");
    let h = sh.vm()["hub_open"].clone();
    assert_eq!(h["rows"][0]["value"], "q_id");
    assert_eq!(h["found"], "5 行 → 5 条轨迹 · 题目 5/5 · 奖励 0/5 · 步骤 5/5");
    assert_eq!(h["mapping"]["first"]["task"], "q0");
    // 奖励: written; Esc leaves it as it was.
    keys(&mut sh, "j j j j e");
    assert_eq!(sh.vm()["hub_open"]["typing"], true);
    sh.type_text("meta.scor");
    sh.key("escape");
    assert_eq!(sh.vm()["hub_open"]["found"], "5 行 → 5 条轨迹 · 题目 5/5 · 奖励 0/5 · 步骤 5/5", "Esc: not changed");
    sh.key("e");
    sh.type_text("meta.score");
    sh.key("enter");
    let h = sh.vm()["hub_open"].clone();
    assert_eq!(h["found"], "5 行 → 5 条轨迹 · 题目 5/5 · 奖励 5/5 · 步骤 5/5");
    assert_eq!(
        (h["rows"][4]["value"].as_str(), h["rows"][4]["note"].as_str()),
        (Some("meta.score"), Some("大于 0 算通过"))
    );
    assert_eq!(h["mapping"]["first"]["head"], "0 步 · ✗ 没通过");
    // 更多: the rows not shown yet.
    keys(&mut sh, "j j j enter");
    assert_eq!(sh.vm()["hub_open"]["rows"].as_array().unwrap().len(), 12);
    sh.key("ctrl+s");
    let h = sh.vm()["hub_open"].clone();
    assert!(h["note"].as_str().unwrap().starts_with("存好了"), "{h}");
    assert_eq!(h["status"], "用你的映射 我的/demo/qa");
    assert_eq!(std::fs::read_dir(config.join("mappings")).unwrap().count(), 1);

    // Back, and Enter: downloaded, imported with it, indexed, the task table shows.
    sh.key("escape");
    assert_eq!(sh.vm()["hub_open"]["stage"], "listed");
    assert_eq!(sh.vm()["hub_open"]["title"], "用你的映射 我的/demo/qa");
    sh.key("enter");
    let vm = settle(&mut sh);
    assert!(vm["hub_open"].is_null(), "{}", vm["hub_open"]);
    assert_eq!(vm["screen"], "tasks");
    assert_eq!(vm["notice"], "demo/qa 导入好了");
    let tasks = vm["page"].to_string();
    assert!(tasks.contains("q0") && tasks.contains("q1"), "{tasks}");
}

/// A download that breaks off in its second file: the box says which; Enter tries again and
/// only that file is asked for again (from where it broke).
#[test]
fn a_broken_download_says_which_file_and_tries_only_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let asked: Arc<Mutex<HashMap<String, usize>>> = Default::default();
    let mut sh = Shell::new(&dir.path().join("index"), 0);
    sh.hub_endpoint = Some(fake_hub_with(
        vec![("data/a.jsonl", rows(), Mode::Whole), ("data/b.jsonl", rows(), Mode::BreakOnce)],
        asked.clone(),
    ));
    sh.config_dir = Some(dir.path().join("config"));
    sh.enter_datasets();
    sh.key("o");
    sh.type_text("demo/qa");
    sh.key("enter");
    settle(&mut sh);
    sh.key("enter");
    let vm = settle(&mut sh);
    let h = &vm["hub_open"];
    assert_eq!(h["stage"], "unfinished", "{h}");
    assert_eq!(h["unfinished"]["line"], "✗ 第 2 个文件没下完：连接被断开了");
    assert_eq!(h["unfinished"]["sub"], "前 1 个已经下好；再试只下剩下的。");
    assert_eq!(h["help"], "Enter 再试一次 · Esc 关掉");
    sh.key("enter");
    let vm = settle(&mut sh);
    assert!(vm["hub_open"].is_null(), "{}", vm["hub_open"]);
    assert_eq!(vm["notice"], "demo/qa 导入好了");
    let asked = asked.lock().unwrap();
    assert_eq!((asked["data/a.jsonl"], asked["data/b.jsonl"]), (1, 2), "the whole file is not asked for again");
}

/// While it downloads: a bar a file; Esc stops it, what is done stays and the notice says so.
#[test]
fn a_download_shows_each_file_and_esc_stops_it() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("index");
    let go = Arc::new(AtomicBool::new(false));
    let mut sh = Shell::new(&data, 0);
    sh.hub_endpoint = Some(fake_hub_with(
        vec![("data/a.jsonl", rows(), Mode::Whole), ("data/b.jsonl", rows(), Mode::Stall(go.clone()))],
        Default::default(),
    ));
    sh.enter_datasets();
    sh.key("o");
    sh.type_text("demo/qa");
    sh.key("enter");
    settle(&mut sh);
    sh.key("enter");
    let start = Instant::now();
    let h = loop {
        sh.poll();
        let h = sh.vm()["hub_open"].clone();
        if h["getting"]["files"][1]["text"].as_str().is_some_and(|t| t.contains('/')) {
            break h;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "{h}");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(h["stage"], "getting");
    assert_eq!(h["getting"]["files"][0]["text"], "下好了");
    assert_eq!(h["getting"]["files"][0]["name"], "a.jsonl");
    let half = rows().len() / 2;
    assert_eq!(h["getting"]["files"][1]["text"], format!("{half} 字节 / {} 字节", rows().len()));
    assert_eq!(h["help"], "Enter 放到后台 · Esc 停下");
    sh.key("escape");
    assert!(sh.vm()["hub_open"].is_null());
    go.store(true, Ordering::SeqCst);
    let vm = settle(&mut sh);
    assert_eq!(vm["notice"], "demo/qa 停下了，下好的留着，下次接着下");
    let d = data.join("downloads/demo__qa/data");
    assert!(d.join("a.jsonl").is_file() && !d.join("b.jsonl").exists(), "the first stays, the second is not whole");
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
    // Enter downloads; Enter again puts it in the background, and another box is opened
    // before the download is done.
    keys(&mut sh, "enter enter");
    assert_eq!(sh.vm()["notice"], "demo/qa 在后台下载，下好了会说一声");
    sh.key("o");
    sh.type_text("demo/zz");
    let vm = settle(&mut sh);
    let h = &vm["hub_open"];
    assert_eq!((h["stage"].as_str(), h["name"].as_str()), (Some("typing"), Some("demo/zz")), "{h}");
    assert_eq!(vm["screen"], "datasets");
    assert_eq!(vm["notice"], "demo/qa 导入好了，在数据集页");
}
