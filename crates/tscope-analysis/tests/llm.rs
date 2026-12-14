//! 05 M5-5: the LLM module against a fake service on localhost (no real API is called):
//! splitting, the manifest, the cache, the two request shapes, and what is not cached.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tscope_analysis::llm::{Cache, Job, Piece, Provider, UreqHttp, ask, overhead, plan};

const KEY: &str = "sk-test-SECRET-0123456789";

/// What the fake service was sent: path, headers (lowercase names), body.
type Seen = Arc<Mutex<Vec<(String, Vec<(String, String)>, Value)>>>;

struct Fake {
    url: String,
    seen: Seen,
    replies: Arc<Mutex<VecDeque<(u16, Value)>>>,
}

impl Fake {
    fn start() -> Fake {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen: Seen = Arc::default();
        let replies: Arc<Mutex<VecDeque<(u16, Value)>>> = Arc::default();
        let (s, r) = (seen.clone(), replies.clone());
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                let Ok(mut conn) = conn else { continue };
                let mut reader = BufReader::new(conn.try_clone().unwrap());
                let mut first = String::new();
                if reader.read_line(&mut first).is_err() {
                    continue;
                }
                let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
                let mut headers = Vec::new();
                let mut len = 0usize;
                loop {
                    let mut h = String::new();
                    reader.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                    let (k, v) = h.split_once(':').unwrap();
                    let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_string());
                    if k == "content-length" {
                        len = v.parse().unwrap();
                    }
                    headers.push((k, v));
                }
                let mut body = vec![0; len];
                reader.read_exact(&mut body).unwrap();
                s.lock().unwrap().push((path, headers, serde_json::from_slice(&body).unwrap_or(Value::Null)));
                let (status, reply) =
                    r.lock().unwrap().pop_front().unwrap_or((500, json!({"error": {"message": "no reply set"}})));
                let bytes = serde_json::to_vec(&reply).unwrap();
                let _ = write!(
                    conn,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bytes.len()
                );
                let _ = conn.write_all(&bytes);
            }
        });
        Fake { url, seen, replies }
    }

    fn reply(&self, status: u16, v: Value) {
        self.replies.lock().unwrap().push_back((status, v));
    }

    fn requests(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}

/// An Anthropic answer: a thinking block first (thinking is always on), then the text.
fn anthropic_reply(text: &str) -> Value {
    json!({
        "model": "claude-opus-5-5", "stop_reason": "end_turn",
        "content": [{"type": "thinking", "thinking": ""}, {"type": "text", "text": text}],
        "usage": {"input_tokens": 1200, "output_tokens": 80},
    })
}

/// Three turns; turn 2 has three rounds.
fn pieces(fill: usize) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut seq = 1;
    for (turn, rounds) in [(1, 1), (2, 3), (3, 1)] {
        for round in 0..rounds {
            for _ in 0..2 {
                out.push(Piece { turn, round, seq, text: format!("[#{seq}] {}", "x".repeat(fill)) });
                seq += 1;
            }
        }
    }
    out
}

fn job(version: &str) -> Job {
    Job {
        prompt_version: version.into(), system: "你在读一条轨迹。".into(), question: "为什么测试失败了？".into()
    }
}

fn provider(f: &Fake) -> Provider {
    Provider { base_url: f.url.clone(), ..Provider::anthropic("claude-opus-5-5") }
}

#[test]
fn llm_plan_fits_or_splits_by_turn_then_round() {
    let j = job("v1");
    // Everything fits: one request.
    let p = Provider::anthropic("claude-opus-5-5");
    let pl = plan(&p, &j, &pieces(30));
    assert_eq!((pl.manifest.chunks.len(), pl.manifest.combine), (1, false));
    assert_eq!(pl.manifest.chunks[0].events, 10);
    assert!(pl.manifest.cost_max.unwrap() > 0.0);
    assert!(
        pl.manifest.summary().contains("api.anthropic.com 的 claude-opus-5-5：1 次请求"),
        "{}",
        pl.manifest.summary()
    );
    // A small window: a piece is ~35 tokens, a round of two ~70, turn 2 ~210.
    // `room`: tokens of trajectory one request may carry.
    let small = |room: u64| Provider { context_tokens: room + 16_000 + overhead(&j), ..p.clone() };
    let pl = plan(&small(150), &j, &pieces(100));
    let shape: Vec<_> = pl.manifest.chunks.iter().map(|c| (c.turns, c.rounds, c.events)).collect();
    // Turn 1 alone; turn 2 by rounds (two rounds fit, then one); turn 3 alone.
    assert_eq!(shape, [((1, 1), None, 2), ((2, 2), Some((0, 1)), 4), ((2, 2), Some((2, 2)), 2), ((3, 3), None, 2)]);
    assert!(pl.manifest.combine && pl.manifest.too_big.is_empty());
    // Every event is sent once, in order, whole.
    let all: String = pl.texts.join("\n");
    assert_eq!(all, pieces(100).iter().map(|x| x.text.clone()).collect::<Vec<_>>().join("\n"));
    // A round that does not fit even alone is reported, not cut.
    let pl = plan(&small(40), &j, &pieces(100));
    assert!(!pl.manifest.too_big.is_empty());
    // OpenAI-compatible: the price is not known.
    let o = Provider::openai("http://localhost:1/v1", "some-model", 128_000);
    assert!(plan(&o, &j, &pieces(30)).manifest.summary().contains("价格未知"));
}

#[test]
fn llm_asks_anthropic_and_caches_the_answer() {
    let f = Fake::start();
    let dir = tempfile::tempdir().unwrap();
    let cache_path = dir.path().join("llm-cache.ndjson");
    let mut cache = Cache::open(&cache_path).unwrap();
    let p = provider(&f);
    let http = UreqHttp::default();
    // Seq 99 was not sent: it is dropped from the claim.
    f.reply(
        200,
        anthropic_reply(
            "```json\n{\"claims\": [{\"text\": \"第 3 步的断言错了\", \"seqs\": [3, 99]}, {\"text\": \"可能是时区\", \"seqs\": []}]}\n```",
        ),
    );
    let a = ask(&http, &p, KEY, &mut cache, &job("v1"), &pieces(30), 7).unwrap();
    assert!(!a.cached);
    assert_eq!(a.claims[0].seqs, [3]);
    assert!(a.claims[1].seqs.is_empty(), "no grounds: shown as 没有依据");
    assert_eq!((a.usage.input, a.usage.output, a.model.as_str()), (1200, 80, "claude-opus-5-5"));
    assert!((a.cost.unwrap() - (1200.0 * 4.0 + 80.0 * 20.0) / 1e6).abs() < 1e-12);
    // The request, as the API wants it.
    {
        let seen = f.seen.lock().unwrap();
        let (path, headers, body) = &seen[0];
        assert_eq!(path, "/v1/messages");
        let h = |k: &str| headers.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(h("x-api-key"), Some(KEY));
        assert_eq!(h("anthropic-version"), Some("2026-10-21"));
        assert_eq!(h("anthropic-beta"), Some("server-side-fallback-2026-07-01"));
        assert_eq!(body["model"], "claude-opus-5-5");
        assert_eq!(body["fallbacks"], "default");
        assert!(body.get("temperature").is_none() && body.get("top_p").is_none());
        let msgs = body["messages"].as_array().unwrap();
        assert_eq!((msgs.len(), msgs[0]["role"].as_str()), (1, Some("user")), "no prefill");
        // Every event went, whole.
        let user = msgs[0]["content"].as_str().unwrap();
        assert!(pieces(30).iter().all(|x| user.contains(&x.text)));
    }
    // The same again: from the cache, nothing sent; also after reopening the file.
    let b = ask(&http, &p, KEY, &mut cache, &job("v1"), &pieces(30), 8).unwrap();
    assert!(b.cached && b.claims == a.claims && b.at == 7);
    let mut reopened = Cache::open(&cache_path).unwrap();
    assert!(ask(&http, &p, KEY, &mut reopened, &job("v1"), &pieces(30), 9).unwrap().cached);
    assert_eq!(f.requests(), 1);
    // Another prompt version, another model or another question is asked again.
    f.reply(200, anthropic_reply("{\"claims\": []}"));
    assert!(!ask(&http, &p, KEY, &mut cache, &job("v2"), &pieces(30), 10).unwrap().cached);
    let other = Provider { model: "claude-sonnet-5-5".into(), ..p.clone() };
    f.reply(200, anthropic_reply("{\"claims\": []}"));
    assert!(!ask(&http, &other, KEY, &mut cache, &job("v1"), &pieces(30), 11).unwrap().cached);
    assert_eq!(f.requests(), 3);
    // The manifest is kept with the answer; the key is nowhere in the file.
    let text = std::fs::read_to_string(&cache_path).unwrap();
    assert!(text.contains("\"manifest\"") && text.contains("为什么测试失败了"));
    assert!(!text.contains(KEY));
    // Cleared: asked again.
    cache.clear().unwrap();
    f.reply(200, anthropic_reply("{\"claims\": []}"));
    assert!(!ask(&http, &p, KEY, &mut cache, &job("v1"), &pieces(30), 12).unwrap().cached);
}

#[test]
fn llm_split_requests_and_the_combining_one() {
    let f = Fake::start();
    let dir = tempfile::tempdir().unwrap();
    let mut cache = Cache::open(&dir.path().join("c.ndjson")).unwrap();
    let j = job("v1");
    let p = Provider { context_tokens: 150 + 16_000 + overhead(&j), ..provider(&f) };
    for i in 0..4 {
        f.reply(
            200,
            anthropic_reply(&format!("{{\"claims\": [{{\"text\": \"part {i}\", \"seqs\": [{}]}}]}}", i * 2 + 1)),
        );
    }
    f.reply(200, anthropic_reply("{\"claims\": [{\"text\": \"合起来\", \"seqs\": [1, 5]}]}"));
    let a = ask(&http(), &p, KEY, &mut cache, &j, &pieces(100), 1).unwrap();
    assert_eq!(f.requests(), 5);
    assert_eq!((a.manifest.chunks.len(), a.manifest.combine), (4, true));
    assert_eq!(a.claims, [tscope_analysis::llm::Claim { text: "合起来".into(), seqs: vec![1, 5] }]);
    assert_eq!(a.usage.input, 5 * 1200);
    let seen = f.seen.lock().unwrap();
    let user = |i: usize| seen[i].2["messages"][0]["content"].as_str().unwrap().to_string();
    assert!(user(0).contains("第 1 段，共 4 段"));
    assert!(user(4).contains("part 0") && user(4).contains("part 3"));
}

fn http() -> UreqHttp {
    UreqHttp::default()
}

#[test]
fn llm_refusals_cut_offs_and_errors_are_not_cached() {
    let f = Fake::start();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("c.ndjson");
    let mut cache = Cache::open(&path).unwrap();
    let p = provider(&f);
    let j = job("v1");
    f.reply(200, json!({"model": "claude-opus-5-5", "stop_reason": "refusal", "stop_details": {"category": "cyber"}, "content": [], "usage": {}}));
    let e = format!("{:#}", ask(&http(), &p, KEY, &mut cache, &j, &pieces(30), 1).unwrap_err());
    assert!(e.contains("拒绝") && e.contains("cyber"), "{e}");
    f.reply(200, json!({"model": "claude-opus-5-5", "stop_reason": "max_tokens", "content": [{"type": "text", "text": "{\"cla"}], "usage": {}}));
    let e = format!("{:#}", ask(&http(), &p, KEY, &mut cache, &j, &pieces(30), 2).unwrap_err());
    assert!(e.contains("截断"), "{e}");
    // An error that quotes the key does not pass it on.
    f.reply(401, json!({"error": {"type": "authentication_error", "message": format!("invalid x-api-key {KEY}")}}));
    let e = format!("{:#}", ask(&http(), &p, KEY, &mut cache, &j, &pieces(30), 3).unwrap_err());
    assert!(e.contains("401") && !e.contains(KEY), "{e}");
    assert!(cache.is_empty() && !path.exists());
    // A round too big for the window: refused before anything is sent.
    let n = f.requests();
    let tiny = Provider { context_tokens: 16_000 + 100, ..p.clone() };
    let e = format!("{:#}", ask(&http(), &tiny, KEY, &mut cache, &j, &pieces(200), 4).unwrap_err());
    assert!(e.contains("放不进") && e.contains("没有发送"), "{e}");
    assert_eq!(f.requests(), n);
    // Nothing reachable: the error names the address, not the key.
    let gone = Provider { base_url: "http://127.0.0.1:9".into(), ..p };
    let e = format!("{:#}", ask(&http(), &gone, KEY, &mut cache, &j, &pieces(30), 5).unwrap_err());
    assert!(e.contains("连不上") && !e.contains(KEY), "{e}");
}

#[test]
fn llm_asks_an_openai_compatible_service() {
    let f = Fake::start();
    let dir = tempfile::tempdir().unwrap();
    let mut cache = Cache::open(&dir.path().join("c.ndjson")).unwrap();
    let p = Provider::openai(&format!("{}/v1/", f.url), "local-model", 64_000);
    f.reply(
        200,
        json!({
            "model": "local-model",
            "choices": [{"finish_reason": "stop", "message": {"role": "assistant", "content": "{\"claims\": [{\"text\": \"ok\", \"seqs\": [2]}]}"}}],
            "usage": {"prompt_tokens": 500, "completion_tokens": 20},
        }),
    );
    let a = ask(&http(), &p, KEY, &mut cache, &job("v1"), &pieces(30), 1).unwrap();
    assert_eq!((a.claims[0].seqs.clone(), a.usage.input, a.cost), (vec![2], 500, None));
    let seen = f.seen.lock().unwrap();
    let (path, headers, body) = &seen[0];
    assert_eq!(path, "/v1/chat/completions");
    assert!(headers.iter().any(|(k, v)| k == "authorization" && v == &format!("Bearer {KEY}")));
    assert_eq!(body["messages"][0]["role"], "system");
    // Words that are not JSON are one claim with no grounds.
    let one = tscope_analysis::llm::parse_claims("测试没跑", &[1].into());
    assert_eq!((one.len(), one[0].seqs.is_empty()), (1, true));
}
