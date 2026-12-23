//! 06 M6-8: looking at a dataset on the Hub before downloading it, against a fake Hub on
//! localhost. The first rows come from HTTP Range requests: far fewer bytes than the file,
//! from one pinned commit, through a redirect to another host (which gets no token); a server
//! that ignores Range is refused, and a preview that would read past its cap stops.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use tscope_service::remote::Hub;

#[derive(Default)]
struct Seen {
    /// Bytes of file bodies sent.
    sent: AtomicU64,
    /// Requests to the CDN that carried an Authorization header.
    cdn_auth: AtomicU64,
    /// Paths asked for.
    paths: Mutex<Vec<String>>,
}

struct Fake {
    url: String,
    seen: Arc<Seen>,
    /// Answer Range requests with the whole file (200).
    ignore_range: Arc<AtomicBool>,
}

const SHA: &str = "0123abcd";

fn start(files: Vec<(&'static str, Vec<u8>)>) -> Fake {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Seen::default());
    let ignore_range = Arc::new(AtomicBool::new(false));
    let (s, ig, base) = (seen.clone(), ignore_range.clone(), url.clone());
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
            s.paths.lock().unwrap().push(path.clone());
            let (mut range, mut auth) = (None::<(usize, Option<usize>)>, false);
            loop {
                let mut h = String::new();
                reader.read_line(&mut h).unwrap();
                if h.trim().is_empty() {
                    break;
                }
                let lower = h.to_ascii_lowercase();
                if let Some(v) = lower.strip_prefix("range: bytes=") {
                    let (a, b) = v.trim().split_once('-').unwrap();
                    range = Some((a.parse().unwrap(), b.parse().ok()));
                }
                auth |= lower.starts_with("authorization:");
            }
            let send = |conn: &mut std::net::TcpStream, status: &str, extra: &str, body: &[u8]| {
                let _ = write!(
                    conn,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n",
                    body.len()
                );
                let _ = conn.write_all(body);
            };
            if path == "/api/datasets/demo/big/revision/main" {
                send(&mut conn, "200 OK", "", serde_json::json!({ "sha": SHA }).to_string().as_bytes());
            } else if path.starts_with(&format!("/api/datasets/demo/big/tree/{SHA}")) {
                let mut list: Vec<_> = files
                    .iter()
                    .map(|(p, b)| serde_json::json!({"type": "file", "path": p, "size": b.len()}))
                    .collect();
                list.sort_by_key(|v| v["path"].as_str().unwrap().to_string());
                send(&mut conn, "200 OK", "", serde_json::to_string(&list).unwrap().as_bytes());
            } else if let Some(p) = path.strip_prefix(&format!("/datasets/demo/big/resolve/{SHA}/")) {
                // The Hub sends file bytes from another host.
                send(&mut conn, "302 Found", &format!("Location: {base}/cdn/{p}\r\n"), b"");
            } else if let Some(bytes) = path.strip_prefix("/cdn/").and_then(|p| files.get(p)) {
                s.cdn_auth.fetch_add(u64::from(auth), Ordering::SeqCst);
                match range {
                    Some((a, b)) if !ig.load(Ordering::SeqCst) => {
                        let b = b.map_or(bytes.len(), |b| (b + 1).min(bytes.len()));
                        let range = format!("Content-Range: bytes {a}-{}/{}\r\n", b - 1, bytes.len());
                        s.sent.fetch_add((b - a) as u64, Ordering::SeqCst);
                        send(&mut conn, "206 Partial Content", &range, &bytes[a..b]);
                    }
                    _ => {
                        s.sent.fetch_add(bytes.len() as u64, Ordering::SeqCst);
                        send(&mut conn, "200 OK", "", bytes);
                    }
                }
            } else {
                send(&mut conn, "404 Not Found", "", b"");
            }
        }
    });
    Fake { url, seen, ignore_range }
}

/// A Parquet file of 20 000 rows (several MB: the text does not compress) in row groups of 2 000.
fn big_parquet(dir: &std::path::Path) -> Vec<u8> {
    let path = dir.join("big.parquet");
    let db = tscope_query::duckdb::Connection::open_in_memory().unwrap();
    db.execute_batch(&format!(
        "SET threads = 1; COPY (SELECT i AS id, 'task-' || (i // 4) AS task, (i % 3)::DOUBLE AS reward,
                (SELECT string_agg(md5((i * 40 + j)::VARCHAR), '') FROM range(12) t(j)) AS text
               FROM range(20000) r(i)) TO '{}' (FORMAT parquet, ROW_GROUP_SIZE 2000)",
        path.display()
    ))
    .unwrap();
    std::fs::read(path).unwrap()
}

#[test]
fn the_first_rows_of_a_parquet_file_cost_a_small_part_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = big_parquet(dir.path());
    let size = file.len() as u64;
    assert!(size > 3_000_000, "{size}");
    let fake = start(vec![("data/train-00000.parquet", file), ("data/train-00001.parquet", vec![0; 10])]);
    let hub = Hub::new(&fake.url, Some("secret-token".into()));
    let p = hub.peek("demo/big", "main", 5, 8 << 20).unwrap();
    assert_eq!(p.sha, SHA);
    assert_eq!(p.file.path, "data/train-00000.parquet");
    assert_eq!(p.manifest.files.len(), 2);
    assert_eq!(p.columns, ["id", "task", "reward", "text"]);
    let ids: Vec<i64> = p.rows.iter().map(|r| r["id"].as_i64().unwrap()).collect();
    assert_eq!(ids, [0, 1, 2, 3, 4]);
    assert_eq!(p.rows[4]["task"], "task-1");
    let sent = fake.seen.sent.load(Ordering::SeqCst);
    assert_eq!(sent, p.fetched, "what the server sent is what the preview counted");
    eprintln!("peek: {sent} of {size} bytes");
    assert!(sent * 4 < size, "{sent} of {size}");
    // Every byte came through the redirect, from the pinned commit, and the CDN got no token.
    let paths = fake.seen.paths.lock().unwrap().clone();
    assert!(paths.iter().filter(|p| p.contains("/resolve/")).all(|p| p.contains(SHA)), "{paths:?}");
    assert_eq!(fake.seen.cdn_auth.load(Ordering::SeqCst), 0);
    assert_eq!(p.rows_total, None, "the second file is no Parquet file inside: no count");

    // Two whole files: the rows in all, from their footers.
    let file = std::fs::read(dir.path().join("big.parquet")).unwrap();
    let fake = start(vec![("data/train-00000.parquet", file.clone()), ("data/train-00001.parquet", file)]);
    let p = Hub::new(&fake.url, None).peek("demo/big", "main", 5, 8 << 20).unwrap();
    assert_eq!(p.rows_total, Some(40_000));
    assert_eq!(fake.seen.sent.load(Ordering::SeqCst), p.fetched);
}

#[test]
fn json_lines_are_read_from_the_start_until_enough_are_whole() {
    let rows: String = (0..50_000).map(|i| format!("{{\"id\": {i}, \"text\": \"{}\"}}\n", "y".repeat(40))).collect();
    let size = rows.len() as u64;
    let fake = start(vec![("rows.jsonl", rows.into_bytes())]);
    let p = Hub::new(&fake.url, None).peek("demo/big", "main", 3, 8 << 20).unwrap();
    assert_eq!(p.rows.len(), 3);
    assert_eq!(p.rows[2]["id"], 2);
    assert!(p.fetched < size / 4, "{} of {size}", p.fetched);
}

#[test]
fn a_server_that_ignores_range_and_a_cap_that_is_reached_stop_the_preview() {
    let dir = tempfile::tempdir().unwrap();
    let fake = start(vec![("data/train.parquet", big_parquet(dir.path()))]);
    let hub = Hub::new(&fake.url, None);
    fake.ignore_range.store(true, Ordering::SeqCst);
    let e = hub.peek("demo/big", "main", 5, 8 << 20).unwrap_err();
    assert!(format!("{e:#}").contains("不支持按范围读取"), "{e:#}");
    fake.ignore_range.store(false, Ordering::SeqCst);
    let before = fake.seen.sent.load(Ordering::SeqCst);
    let e = hub.peek("demo/big", "main", 5, 100_000).unwrap_err();
    assert!(format!("{e:#}").contains("超过上限"), "{e:#}");
    assert!(fake.seen.sent.load(Ordering::SeqCst) - before <= 100_000);
}
