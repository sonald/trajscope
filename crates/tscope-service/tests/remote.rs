//! 05 M3-2: getting a dataset from a Hub, against a fake one on localhost. A download that
//! breaks off resumes with a Range request; with every file here no network is needed.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tscope_service::remote::{Got, Hub, get};

struct FakeHub {
    url: String,
    /// The Range headers asked for, in order.
    ranges: Arc<Mutex<Vec<String>>>,
    /// Cut the next file download off halfway.
    cut_next: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl FakeHub {
    fn start(files: Vec<(String, Vec<u8>)>) -> FakeHub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let ranges = Arc::new(Mutex::new(Vec::new()));
        let cut_next = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let (r, c, s) = (ranges.clone(), cut_next.clone(), stop.clone());
        let files: HashMap<String, Vec<u8>> = files.into_iter().collect();
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                if s.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut conn) = conn else { continue };
                let mut reader = BufReader::new(conn.try_clone().unwrap());
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
                let mut range: Option<u64> = None;
                loop {
                    let mut h = String::new();
                    reader.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                    if let Some(v) = h.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        r.lock().unwrap().push(v.trim().to_string());
                        range = v.trim().trim_end_matches('-').parse().ok();
                    }
                }
                let send = |conn: &mut std::net::TcpStream, status: &str, len: usize, body: &[u8]| {
                    let _ = write!(conn, "HTTP/1.1 {status}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n");
                    let _ = conn.write_all(body);
                };
                if path.starts_with("/api/datasets/demo/swe/tree/main") {
                    let list: Vec<serde_json::Value> = files
                        .iter()
                        .map(|(p, b)| serde_json::json!({"type": "file", "path": p, "size": b.len(), "oid": "x"}))
                        .chain([serde_json::json!({"type": "file", "path": "README.md", "size": 10, "oid": "y"})])
                        .collect();
                    let body = serde_json::to_vec(&list).unwrap();
                    send(&mut conn, "200 OK", body.len(), &body);
                } else if let Some(p) = path.strip_prefix("/datasets/demo/swe/resolve/main/")
                    && let Some(bytes) = files.get(p)
                {
                    let from = range.unwrap_or(0) as usize;
                    let rest = &bytes[from..];
                    let status = if from > 0 { "206 Partial Content" } else { "200 OK" };
                    if c.swap(false, Ordering::SeqCst) {
                        // Promise all, send half, hang up.
                        send(&mut conn, status, rest.len(), &rest[..rest.len() / 2]);
                    } else {
                        send(&mut conn, status, rest.len(), rest);
                    }
                } else {
                    send(&mut conn, "404 Not Found", 0, b"");
                }
            }
        });
        FakeHub { url, ranges, cut_next, stop }
    }

    fn shut(&self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the accept loop so it sees the stop.
        let _ = std::net::TcpStream::connect(self.url.trim_start_matches("http://"));
    }
}

fn shards() -> Vec<(String, Vec<u8>)> {
    let (_, rows) = fixtures_gen::dataset_rows().remove(0);
    let line = |r: &serde_json::Value| r.to_string() + "\n";
    vec![
        ("data/train-0.jsonl".into(), rows[..2].iter().map(line).collect::<String>().into_bytes()),
        ("data/train-1.jsonl".into(), rows[2..].iter().map(line).collect::<String>().into_bytes()),
    ]
}

#[test]
fn a_broken_download_resumes_and_then_needs_no_network() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("index");
    let fake = FakeHub::start(shards());
    let hub = Hub::new(&fake.url, None);
    let mut asked = Vec::new();

    // First try: the first file is cut off halfway.
    fake.cut_next.store(true, Ordering::SeqCst);
    let err = get(
        &data,
        &hub,
        "demo/swe",
        "main",
        None,
        &mut |m, b| {
            asked.push((m.files.len(), b));
            true
        },
        &mut |_, _, _| {},
    )
    .unwrap_err();
    assert!(format!("{err:#}").contains("接着下"), "{err:#}");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, 2, "README is not a data file");

    // Again: it asks only for what is missing, resumes with a Range, and imports both shards.
    let got = get(
        &data,
        &hub,
        "demo/swe",
        "main",
        None,
        &mut |_, b| {
            asked.push((0, b));
            true
        },
        &mut |_, _, _| {},
    )
    .unwrap();
    assert!(asked[1].1 < asked[0].1, "the second ask is for less: {asked:?}");
    let ranges = fake.ranges.lock().unwrap().clone();
    assert_eq!(ranges.len(), 1, "{ranges:?}");
    assert_ne!(ranges[0], "0-");
    let Got::Ready { files, offline, imported: Some(imp), .. } = got else { panic!("{got:?}") };
    assert_eq!((files, offline), (2, false));
    assert_eq!((imp.rows, imp.trajectories), (3, 3), "rows counted on across shards");
    let size = |i: usize| std::fs::read(tscope_service::remote::dir(&data, "demo/swe").join(&shards()[i].0)).unwrap();
    assert_eq!(size(0), shards()[0].1, "the resumed file is whole and right");

    // No network: the saved list is enough, nothing to download, nothing asked.
    fake.shut();
    let offline_hub = Hub::new("http://127.0.0.1:9", None);
    let got =
        get(&data, &offline_hub, "demo/swe", "main", None, &mut |_, _| panic!("nothing to ask"), &mut |_, _, _| {})
            .unwrap();
    assert!(matches!(got, Got::Ready { offline: true, downloaded: 0, imported: None, .. }), "{got:?}");
}

#[test]
fn saying_no_downloads_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("index");
    let fake = FakeHub::start(shards());
    let got =
        get(&data, &Hub::new(&fake.url, None), "demo/swe", "main", None, &mut |_, _| false, &mut |_, _, _| {}).unwrap();
    assert_eq!(got, Got::Declined);
    assert!(!tscope_service::datasets::is_imported(&data, "demo/swe"));
    let d = tscope_service::remote::dir(&data, "demo/swe");
    assert!(!d.join("data").exists());
    fake.shut();
}
