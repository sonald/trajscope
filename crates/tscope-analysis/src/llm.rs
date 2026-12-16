//! The LLM module (05 M5-5, 02 §6.2 "LLM 接入", 01 LLM-1–LLM-4). Calls go to an API the
//! person chose (Anthropic, or one that speaks OpenAI's chat completions), with their own key.
//!
//! - What is sent comes in as [`Piece`]s: one per event, already written out with its `[#seq]`
//!   (the service does that), and the turn and round it is in.
//! - [`plan`] packs them into requests that fit the model's context: everything in one when it
//!   fits, else whole turns, else a turn's rounds. Nothing is cut short; a round that does not
//!   fit on its own is reported ([`Plan::too_big`]) and the plan cannot be sent.
//! - The [`Manifest`] says what will go where before anything is sent: the service, the model,
//!   each request's turns and events, its tokens (estimated here, never by asking the API, which
//!   would send the content) and the price when it is known. It is kept with the result.
//! - Results are cached in a sidecar file (NDJSON) by (hash of exactly what is sent, model,
//!   prompt version). Refusals, answers cut off and errors are not cached.
//! - The answer is a list of claims, each with the `seq`s it rests on; one that names none is
//!   shown as "没有依据" (01 LLM-2).
//!
//! The key is handed in for each call and is never written to the manifest, the cache or an
//! error.

use std::collections::{BTreeSet, HashMap};
use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The API version this module was written against (Anthropic `anthropic-version`).
pub const ANTHROPIC_VERSION: &str = "2026-10-21";
pub const DEFAULT_MODEL: &str = "claude-opus-5-5";

/// The Claude API itself.
pub const ANTHROPIC_URL: &str = "https://api.anthropic.com";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Anthropic,
    /// `POST {base_url}/chat/completions`.
    OpenAi,
}

/// Where requests go and what they cost.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Provider {
    pub kind: Kind,
    pub base_url: String,
    pub model: String,
    /// The model's context window, in tokens.
    pub context_tokens: u64,
    /// Room kept for the answer (`max_tokens`).
    pub max_output: u64,
    /// Dollars per million input / output tokens; None when not known.
    pub price_in: Option<f64>,
    pub price_out: Option<f64>,
    /// Anthropic: let the API answer with another model when this one declines
    /// (`fallbacks: "default"`). Only the Claude API itself takes it.
    #[serde(default)]
    pub fallbacks: bool,
}

/// Known prices (dollars per million tokens, Anthropic's first-party rates, 2026-11).
fn anthropic_price(model: &str) -> Option<(f64, f64)> {
    Some(match model {
        "claude-fable-5-2" => (8.0, 40.0),
        "claude-fable-5-1" | "claude-fable-5" => (10.0, 50.0),
        "claude-opus-5-5" => (4.0, 20.0),
        "claude-opus-5" | "claude-opus-4-8" | "claude-opus-4-7" | "claude-opus-4-6" => (5.0, 25.0),
        "claude-sonnet-5-5" | "claude-sonnet-5" => (2.0, 10.0),
        "claude-sonnet-4-6" => (3.0, 15.0),
        "claude-haiku-5-5" => (0.10, 0.50),
        "claude-haiku-4-5" => (1.0, 5.0),
        _ => return None,
    })
}

impl Provider {
    pub fn anthropic(model: &str) -> Provider {
        let price = anthropic_price(model);
        Provider {
            kind: Kind::Anthropic,
            base_url: ANTHROPIC_URL.into(),
            model: model.into(),
            context_tokens: if model == "claude-haiku-4-5" { 200_000 } else { 1_000_000 },
            max_output: 16_000,
            price_in: price.map(|p| p.0),
            price_out: price.map(|p| p.1),
            fallbacks: matches!(model, "claude-fable-5-2" | "claude-fable-5-1" | "claude-opus-5-5" | "claude-opus-5"),
        }
    }

    /// An OpenAI-compatible service: its context and prices are whatever the person says.
    pub fn openai(base_url: &str, model: &str, context_tokens: u64) -> Provider {
        Provider {
            kind: Kind::OpenAi,
            base_url: base_url.trim_end_matches('/').into(),
            model: model.into(),
            context_tokens,
            max_output: 8_000,
            price_in: None,
            price_out: None,
            fallbacks: false,
        }
    }

    /// Tokens one request may carry of the trajectory: the context less the answer and the
    /// instructions around it.
    pub fn budget(&self, overhead: u64) -> u64 {
        self.context_tokens.saturating_sub(self.max_output).saturating_sub(overhead)
    }

    pub fn cost(&self, input: u64, output: u64) -> Option<f64> {
        Some(self.price_in? * input as f64 / 1e6 + self.price_out? * output as f64 / 1e6)
    }

    pub fn endpoint(&self) -> String {
        let base = self.base_url.trim_end_matches('/');
        match self.kind {
            Kind::Anthropic => format!("{base}/v1/messages"),
            Kind::OpenAi => format!("{base}/chat/completions"),
        }
    }
}

/// One event, written out for the model.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub turn: u32,
    /// The model call it belongs to within the turn (its output and the results it got).
    pub round: u32,
    pub seq: u32,
    /// Starts with `[#seq]`.
    pub text: String,
}

/// Tokens of a text, estimated on the high side: a token per three bytes of ASCII, one per
/// other character. Only for planning; the API's own count comes back with the answer.
pub fn estimate(text: &str) -> u64 {
    let (mut ascii, mut other) = (0u64, 0u64);
    for c in text.chars() {
        if c.is_ascii() { ascii += 1 } else { other += 1 }
    }
    ascii.div_ceil(3) + other
}

/// What the person asks, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    /// Changes when the instructions change: part of the cache key.
    pub prompt_version: String,
    pub system: String,
    pub question: String,
}

/// One request of a plan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChunkInfo {
    /// First and last turn in it.
    pub turns: (u32, u32),
    /// Set when it is part of one turn: its first and last round.
    pub rounds: Option<(u32, u32)>,
    pub first_seq: u32,
    pub last_seq: u32,
    pub events: usize,
    pub tokens: u64,
}

/// What will be sent, to whom, and roughly for how much (01 LLM-3). Kept with the result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub service: String,
    pub model: String,
    pub prompt_version: String,
    pub question: String,
    pub chunks: Vec<ChunkInfo>,
    /// One more request that puts the chunks' answers together, when there is more than one.
    pub combine: bool,
    /// Estimated input tokens of every request, the combining one included.
    pub tokens_in: u64,
    /// At most this many output tokens per request.
    pub tokens_out_max: u64,
    /// Dollars at most (estimated input, every request using its whole answer room); None when
    /// the price is not known.
    pub cost_max: Option<f64>,
    /// Rounds that do not fit in one request even alone: (turn, round, tokens).
    pub too_big: Vec<(u32, u32, u64)>,
}

impl Manifest {
    /// For the confirm box: "发给 api.anthropic.com 的 claude-opus-5-5：2 次请求，约 12,300 token，最多 $0.21".
    pub fn summary(&self) -> String {
        let calls = self.chunks.len() + usize::from(self.combine);
        let cost = self.cost_max.map_or("价格未知".to_string(), |c| format!("最多 ${c:.2}"));
        format!("发给 {} 的 {}：{calls} 次请求，约 {} token（估计），{cost}", self.host(), self.model, self.tokens_in)
    }

    /// The service's host: `api.anthropic.com`.
    pub fn host(&self) -> &str {
        self.service.split("://").nth(1).unwrap_or(&self.service).split('/').next().unwrap_or("")
    }

    /// 大小 in the confirm box: "约 12,300 token · 2 次请求 · 最多 $0.21".
    pub fn size(&self) -> String {
        let calls = self.chunks.len() + usize::from(self.combine);
        let cost = self.cost_max.map_or("价格未知".to_string(), |c| format!("最多 ${c:.2}"));
        let calls = if calls > 1 { format!(" · {calls} 次请求") } else { String::new() };
        format!("约 {} token{calls} · {cost}", thousands(self.tokens_in))
    }
}

/// 26700 → "26,700".
pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub struct Plan {
    pub manifest: Manifest,
    /// The text of each request's trajectory part.
    pub texts: Vec<String>,
}

const INSTRUCTIONS: &str = "下面是一条智能体轨迹（或其中一段）。每个事件以 [#序号] 开头。\
只根据这些事件回答问题。回答只写一个 JSON 对象，不要写别的：\
{\"claims\": [{\"text\": \"一条结论\", \"seqs\": [依据的事件序号]}]}。\
每条结论列出它依据的事件序号；找不到依据就让 seqs 为空，不要编。";

const COMBINE: &str = "下面是对同一条轨迹的几段分别回答同一个问题得到的结论（JSON）。把它们合成对整条轨迹的回答：\
去掉重复，矛盾的地方说明，保留每条结论依据的事件序号。回答只写一个 JSON 对象：\
{\"claims\": [{\"text\": \"一条结论\", \"seqs\": [依据的事件序号]}]}。";

fn user_text(job: &Job, part: &str, of: Option<(usize, usize)>) -> String {
    let which = of.map_or(String::new(), |(i, n)| format!("（这是第 {} 段，共 {n} 段）", i + 1));
    format!("{INSTRUCTIONS}\n\n<轨迹{which}>\n{part}\n</轨迹>\n\n问题：{}", job.question)
}

/// Tokens of a request around the trajectory: the system prompt, the instructions, the
/// question, and some room for the wrapping.
pub fn overhead(job: &Job) -> u64 {
    estimate(&job.system) + estimate(INSTRUCTIONS) + estimate(&job.question) + 64
}

/// Pack `pieces` into requests for `p` (see the module notes).
pub fn plan(p: &Provider, job: &Job, pieces: &[Piece]) -> Plan {
    let budget = p.budget(overhead(job)).max(1);
    let total: u64 = pieces.iter().map(|x| estimate(&x.text) + 1).sum();
    let mut groups: Vec<(Vec<&Piece>, bool)> = Vec::new(); // (pieces, within one turn)
    let mut too_big = Vec::new();
    if total <= budget {
        groups.push((pieces.iter().collect(), false));
    } else {
        // Whole turns, as many as fit; a turn too big alone goes by rounds.
        let mut turns: Vec<Vec<&Piece>> = Vec::new();
        for x in pieces {
            match turns.last_mut() {
                Some(t) if t[0].turn == x.turn => t.push(x),
                _ => turns.push(vec![x]),
            }
        }
        // Sizes are added up as pieces go in (a turn can have thousands of rounds).
        let size = |v: &[&Piece]| v.iter().map(|x| estimate(&x.text) + 1).sum::<u64>();
        let (mut cur, mut cur_size): (Vec<&Piece>, u64) = (Vec::new(), 0);
        for t in turns {
            let n = size(&t);
            if n > budget {
                if !cur.is_empty() {
                    groups.push((std::mem::take(&mut cur), false));
                    cur_size = 0;
                }
                let mut rounds: Vec<Vec<&Piece>> = Vec::new();
                for x in t {
                    match rounds.last_mut() {
                        Some(r) if r[0].round == x.round => r.push(x),
                        _ => rounds.push(vec![x]),
                    }
                }
                let (mut part, mut part_size): (Vec<&Piece>, u64) = (Vec::new(), 0);
                for r in rounds {
                    let m = size(&r);
                    if m > budget {
                        too_big.push((r[0].turn, r[0].round, m));
                    }
                    if !part.is_empty() && part_size + m > budget {
                        groups.push((std::mem::take(&mut part), true));
                        part_size = 0;
                    }
                    part.extend(r);
                    part_size += m;
                }
                if !part.is_empty() {
                    groups.push((part, true));
                }
            } else {
                if !cur.is_empty() && cur_size + n > budget {
                    groups.push((std::mem::take(&mut cur), false));
                    cur_size = 0;
                }
                cur.extend(t);
                cur_size += n;
            }
        }
        if !cur.is_empty() {
            groups.push((cur, false));
        }
    }
    let n = groups.len();
    let mut texts = Vec::new();
    let mut chunks = Vec::new();
    for (i, (g, in_turn)) in groups.iter().enumerate() {
        let text = g.iter().map(|x| x.text.as_str()).collect::<Vec<_>>().join("\n");
        let of = (n > 1).then_some((i, n));
        chunks.push(ChunkInfo {
            turns: (g.first().map_or(0, |x| x.turn), g.last().map_or(0, |x| x.turn)),
            rounds: in_turn.then(|| (g[0].round, g[g.len() - 1].round)),
            first_seq: g.first().map_or(0, |x| x.seq),
            last_seq: g.last().map_or(0, |x| x.seq),
            events: g.len(),
            tokens: estimate(&job.system) + estimate(&user_text(job, &text, of)),
        });
        texts.push(text);
    }
    let combine = n > 1;
    // The combining request carries every chunk's answer, at most its whole room each.
    let combine_in = if combine { estimate(COMBINE) + estimate(&job.question) + p.max_output * n as u64 } else { 0 };
    let tokens_in = chunks.iter().map(|c| c.tokens).sum::<u64>() + combine_in;
    let calls = (n + usize::from(combine)) as u64;
    let manifest = Manifest {
        service: p.base_url.clone(),
        model: p.model.clone(),
        prompt_version: job.prompt_version.clone(),
        question: job.question.clone(),
        chunks,
        combine,
        tokens_in,
        tokens_out_max: p.max_output,
        cost_max: p.cost(tokens_in, p.max_output * calls),
        too_big,
    };
    Plan { manifest, texts }
}

/// One conclusion and the events it rests on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Claim {
    pub text: String,
    /// Empty: "没有依据".
    pub seqs: Vec<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub claims: Vec<Claim>,
    /// The model that answered (with fallbacks, possibly not the one asked).
    pub model: String,
    /// As the API counted it, over every request.
    pub usage: Usage,
    pub cost: Option<f64>,
    pub manifest: Manifest,
    /// Milliseconds since the epoch.
    pub at: i64,
    /// Read from the cache: nothing was sent.
    #[serde(default, skip_serializing)]
    pub cached: bool,
}

/// How requests leave: [`UreqHttp`], or a stand-in in tests.
pub trait Http {
    /// POST a JSON body; the status and the body as JSON (Null when it is not JSON).
    fn post(&self, url: &str, headers: &[(&str, String)], body: &Value) -> Result<(u16, Value)>;
}

pub struct UreqHttp {
    agent: ureq::Agent,
}

impl Default for UreqHttp {
    fn default() -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(std::time::Duration::from_secs(20)))
            // A long answer takes minutes.
            .timeout_global(Some(std::time::Duration::from_secs(600)))
            .user_agent("trajscope")
            .http_status_as_error(false)
            .build();
        UreqHttp { agent: config.into() }
    }
}

impl Http for UreqHttp {
    fn post(&self, url: &str, headers: &[(&str, String)], body: &Value) -> Result<(u16, Value)> {
        let mut req = self.agent.post(url);
        for (k, v) in headers {
            req = req.header(*k, v);
        }
        // No key in this message: the error names the address only.
        let bytes = serde_json::to_vec(body)?;
        let mut resp = req.send(&bytes[..]).map_err(|e| anyhow!("连不上 {url}：{e}"))?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().read_to_string().unwrap_or_default();
        Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
    }
}

/// Why a request gave no answer.
#[derive(Debug)]
pub enum Failed {
    /// The model (or its safety check) declined.
    Refused(String),
    /// The answer reached `max_tokens`.
    CutOff,
    /// The service said no: its status and message.
    Service(u16, String),
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failed::Refused(why) => write!(f, "模型拒绝回答{why}"),
            Failed::CutOff => write!(f, "回答太长，被截断了"),
            Failed::Service(s, m) => write!(f, "服务回了 {s}：{m}"),
        }
    }
}

impl std::error::Error for Failed {}

/// One request with no trajectory in it (06 M6-6 用一句话问): the text of the answer, the
/// model that wrote it, the tokens counted.
pub fn complete(http: &dyn Http, p: &Provider, key: &str, system: &str, user: &str) -> Result<(String, String, Usage)> {
    call(http, p, key, system, user)
}

/// One request: the text of the answer, the model that wrote it, the tokens counted.
fn call(http: &dyn Http, p: &Provider, key: &str, system: &str, user: &str) -> Result<(String, String, Usage)> {
    let (headers, body) = match p.kind {
        Kind::Anthropic => {
            let mut h = vec![
                ("x-api-key", key.to_string()),
                ("anthropic-version", ANTHROPIC_VERSION.to_string()),
                ("content-type", "application/json".to_string()),
            ];
            let mut b = json!({
                "model": p.model, "max_tokens": p.max_output, "system": system,
                "messages": [{"role": "user", "content": user}],
            });
            if p.fallbacks {
                h.push(("anthropic-beta", "server-side-fallback-2026-07-01".to_string()));
                b["fallbacks"] = json!("default");
            }
            (h, b)
        }
        Kind::OpenAi => (
            vec![("authorization", format!("Bearer {key}")), ("content-type", "application/json".to_string())],
            json!({
                "model": p.model, "max_tokens": p.max_output,
                "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
            }),
        ),
    };
    let (status, v) = http.post(&p.endpoint(), &headers, &body)?;
    if status != 200 {
        let msg = v["error"]["message"].as_str().or(v["error"].as_str()).unwrap_or("").to_string();
        return Err(Failed::Service(status, msg.replace(key, "…")).into());
    }
    match p.kind {
        Kind::Anthropic => {
            // Check why it stopped before reading what it wrote.
            match v["stop_reason"].as_str() {
                Some("refusal") => {
                    let cat = v["stop_details"]["category"].as_str().map_or(String::new(), |c| format!("（{c}）"));
                    return Err(Failed::Refused(cat).into());
                }
                Some("max_tokens") => return Err(Failed::CutOff.into()),
                _ => {}
            }
            // Thinking and fallback blocks come first; only text blocks are the answer.
            let text: String = v["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("");
            let usage = Usage {
                input: v["usage"]["input_tokens"].as_u64().unwrap_or(0),
                output: v["usage"]["output_tokens"].as_u64().unwrap_or(0),
            };
            Ok((text, v["model"].as_str().unwrap_or(&p.model).to_string(), usage))
        }
        Kind::OpenAi => {
            let c = &v["choices"][0];
            match c["finish_reason"].as_str() {
                Some("length") => return Err(Failed::CutOff.into()),
                Some("content_filter") => return Err(Failed::Refused(String::new()).into()),
                _ => {}
            }
            let usage = Usage {
                input: v["usage"]["prompt_tokens"].as_u64().unwrap_or(0),
                output: v["usage"]["completion_tokens"].as_u64().unwrap_or(0),
            };
            let text = c["message"]["content"].as_str().unwrap_or_default().to_string();
            Ok((text, v["model"].as_str().unwrap_or(&p.model).to_string(), usage))
        }
    }
}

/// The claims in an answer: its JSON object, or (when it wrote something else) the whole
/// text as one claim with no grounds. Sequence numbers that were not sent are dropped.
pub fn parse_claims(text: &str, sent: &BTreeSet<u32>) -> Vec<Claim> {
    #[derive(Deserialize)]
    struct Out {
        claims: Vec<Claim>,
    }
    let parsed = match (text.find('{'), text.rfind('}')) {
        (Some(a), Some(b)) if a < b => serde_json::from_str::<Out>(&text[a..=b]).ok(),
        _ => None,
    };
    match parsed {
        Some(o) => o
            .claims
            .into_iter()
            .map(|mut c| {
                c.seqs.retain(|s| sent.contains(s));
                c.seqs.sort_unstable();
                c.seqs.dedup();
                c
            })
            .collect(),
        None if text.trim().is_empty() => Vec::new(),
        None => vec![Claim { text: text.trim().to_string(), seqs: Vec::new() }],
    }
}

/// The cache key: what is sent, exactly.
fn payload_hash(job: &Job, texts: &[String]) -> String {
    let mut h = Sha256::new();
    for part in [job.system.as_str(), job.question.as_str()].into_iter().chain(texts.iter().map(String::as_str)) {
        h.update((part.len() as u64).to_le_bytes());
        h.update(part.as_bytes());
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Answers kept beside the index (01 LLM-4): one JSON line each, the last one for a key wins.
pub struct Cache {
    path: PathBuf,
    held: HashMap<(String, String, String), Answer>,
}

#[derive(Serialize, Deserialize)]
struct CacheLine {
    hash: String,
    model: String,
    prompt_version: String,
    answer: Answer,
}

impl Cache {
    pub fn open(path: &Path) -> Result<Cache> {
        let mut held = HashMap::new();
        if let Ok(text) = std::fs::read_to_string(path) {
            // A line cut off by a crash is skipped, not an error.
            for l in text.lines().filter_map(|l| serde_json::from_str::<CacheLine>(l).ok()) {
                held.insert((l.hash, l.model, l.prompt_version), l.answer);
            }
        }
        Ok(Cache { path: path.to_path_buf(), held })
    }

    pub fn len(&self) -> usize {
        self.held.len()
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    fn get(&self, hash: &str, model: &str, version: &str) -> Option<&Answer> {
        self.held.get(&(hash.to_string(), model.to_string(), version.to_string()))
    }

    fn put(&mut self, hash: String, model: String, prompt_version: String, answer: Answer) -> Result<()> {
        if let Some(d) = self.path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let line = CacheLine { hash, model, prompt_version, answer };
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&self.path)?;
        writeln!(f, "{}", serde_json::to_string(&line)?)?;
        self.held.insert((line.hash, line.model, line.prompt_version), line.answer);
        Ok(())
    }

    /// Forget everything (the next ask sends again).
    pub fn clear(&mut self) -> Result<()> {
        self.held.clear();
        match std::fs::remove_file(&self.path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

/// The cached answer to `job` over `pieces`, if there is one. Never sends anything.
pub fn lookup(p: &Provider, job: &Job, pieces: &[Piece], cache: &Cache) -> Option<Answer> {
    let Plan { texts, .. } = plan(p, job, pieces);
    let hash = payload_hash(job, &texts);
    cache.get(&hash, &p.model, &job.prompt_version).map(|a| Answer { cached: true, ..a.clone() })
}

/// Answer `job` over `pieces`: from the cache when the same thing was asked of the same model
/// with the same prompt, else by sending the plan (each part, then one request to put the
/// parts' answers together).
/// 测试连接: one short request with a fixed text (nothing from any trajectory). Ok with the
/// model that answered when the service took the key, even if the answer was cut short.
pub fn ping(http: &dyn Http, p: &Provider, key: &str) -> Result<String> {
    let mut small = p.clone();
    small.max_output = 64;
    match call(http, &small, key, "", "只回答 ok。") {
        Ok((_, model, _)) => Ok(model),
        Err(e) => match e.downcast_ref::<Failed>() {
            Some(Failed::CutOff | Failed::Refused(_)) => Ok(p.model.clone()),
            _ => Err(e),
        },
    }
}

pub fn ask(
    http: &dyn Http,
    p: &Provider,
    key: &str,
    cache: &mut Cache,
    job: &Job,
    pieces: &[Piece],
    now: i64,
) -> Result<Answer> {
    let Plan { manifest, texts } = plan(p, job, pieces);
    if let Some((turn, round, n)) = manifest.too_big.first() {
        bail!("第 {turn} 回合第 {round} 轮约 {n} token，单独一次也放不进 {} 的上下文；没有发送", p.model);
    }
    let hash = payload_hash(job, &texts);
    if let Some(a) = cache.get(&hash, &p.model, &job.prompt_version) {
        return Ok(Answer { cached: true, ..a.clone() });
    }
    let sent: BTreeSet<u32> = pieces.iter().map(|x| x.seq).collect();
    let n = texts.len();
    let mut usage = Usage::default();
    let mut model = p.model.clone();
    let mut parts = Vec::new();
    for (i, t) in texts.iter().enumerate() {
        let user = user_text(job, t, (n > 1).then_some((i, n)));
        let (text, m, u) = call(http, p, key, &job.system, &user).with_context(|| format!("第 {} 次请求", i + 1))?;
        usage.input += u.input;
        usage.output += u.output;
        model = m;
        parts.push(text);
    }
    let text = if n > 1 {
        let joined: String = parts
            .iter()
            .enumerate()
            .map(|(i, a)| format!("<第 {} 段的结论>\n{a}\n</第 {} 段的结论>\n", i + 1, i + 1))
            .collect();
        let user = format!("{COMBINE}\n\n{joined}\n问题：{}", job.question);
        let (text, m, u) = call(http, p, key, &job.system, &user).context("合并各段结论的请求")?;
        usage.input += u.input;
        usage.output += u.output;
        model = m;
        text
    } else {
        parts.pop().unwrap_or_default()
    };
    let answer = Answer {
        claims: parse_claims(&text, &sent),
        cost: p.cost(usage.input, usage.output),
        model,
        usage,
        manifest,
        at: now,
        cached: false,
    };
    cache.put(hash, p.model.clone(), job.prompt_version.clone(), answer.clone())?;
    Ok(answer)
}
