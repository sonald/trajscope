//! Probe: run SJV string detection over local JSONL entries; print only counts/timings.
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;
use sjv_core_spike::json::{parse_json, ChildLocator, JsonKind, ParsedJson, NodeId};
use sjv_core_spike::jsonl_session::JsonlSession;
use sjv_core_spike::semantic_detection::{detect, Detection, NestedBudget};

fn block_type(p: &ParsedJson<'_>, n: &sjv_core_spike::json::JsonNode) -> Option<String> {
    if n.kind != JsonKind::Object { return None; }
    for &c in &n.children {
        let cn = p.node(c);
        if let ChildLocator::ObjectKey { key, .. } = &cn.locator {
            if key == "type" && cn.kind == JsonKind::String {
                return p.decoded_string_for_node(cn).map(|s| s.to_cow().into_owned());
            }
        }
    }
    None
}

/// Context label: outermost-priority tool_result > tool_use > toolUseResult > nearest text/thinking;
/// otherwise "other:<top-level key>" (schema field name only, never content).
fn ctx(p: &ParsedJson<'_>, id: NodeId) -> String {
    let own_key = match &p.node(id).locator { ChildLocator::ObjectKey { key, .. } => key.clone(), _ => String::new() };
    let (mut tr, mut tu, mut tur, mut nearest) = (false, false, false, None::<String>);
    let mut top = String::from("(root)");
    let mut cur = Some(id);
    while let Some(c) = cur {
        let n = p.node(c);
        if let Some(t) = block_type(p, n) {
            match t.as_str() {
                "tool_result" => tr = true,
                "tool_use" => tu = true,
                "text" | "thinking" | "redacted_thinking" => if nearest.is_none() { nearest = Some(t) },
                _ => {}
            }
        }
        if let ChildLocator::ObjectKey { key, .. } = &n.locator {
            if key == "toolUseResult" { tur = true; }
            if n.parent.map(|pp| pp == p.root()).unwrap_or(false) { top = key.clone(); }
        }
        cur = n.parent;
    }
    if tr { return "tool_result".into(); }
    if tu { return "tool_use.input".into(); }
    if tur { return "toolUseResult".into(); }
    if let Some(t) = nearest { return if own_key == "signature" { format!("{t}.signature") } else { t }; }
    format!("other:{top}")
}

fn kind(d: Detection) -> &'static str {
    match d { Detection::PlainText(_) => "plain", Detection::Markdown => "markdown", Detection::NestedJson{..} => "nested_json", Detection::Code => "code", Detection::Html => "html" }
}

fn main() -> std::io::Result<()> {
    let min: usize = std::env::var("MIN").ok().and_then(|v| v.parse().ok()).unwrap_or(256);
    let mut counts: BTreeMap<(String, &str), u64> = BTreeMap::new();
    let mut det_ns: Vec<u128> = Vec::new();
    let mut no_files: Vec<(u64, f64, f64, f64)> = Vec::new();
    for p in std::env::args().skip(1) {
        let bytes = std::fs::read(&p)?;
        for line in bytes.split(|&b| b == b'\n') {
            if line.is_empty() { continue; }
            let Ok(parsed) = parse_json(line) else { continue };
            let mut stack = vec![parsed.root()];
            while let Some(id) = stack.pop() {
                let n = parsed.node(id);
                stack.extend(n.children.iter().copied());
                if n.kind != JsonKind::String { continue; }
                let Some(ds) = parsed.decoded_string_for_node(n) else { continue };
                if ds.decoded_len() < min { continue; }
                let key = match &n.locator { ChildLocator::ObjectKey { key, .. } => Some(key.as_str()), _ => None };
                let text = ds.to_cow();
                let t = Instant::now();
                let d = detect(&text, key, NestedBudget::with_max_depth(5).unwrap());
                det_ns.push(t.elapsed().as_nanos());
                let c = ctx(&parsed, id);
                *counts.entry((c, kind(d))).or_default() += 1;
            }
        }
        // event hint "no" files: top-level family coverage over first 200 entries
        let mut s = JsonlSession::open(Path::new(&p))?;
        let mut prog = s.progress()?;
        while !prog.complete { prog = s.scan_next()?; }
        if prog.event_stream_hint == Some(false) {
            let n = prog.total_entries.unwrap_or(prog.indexed_entries);
            let m = n.min(200);
            let (mut ty, mut ts, mut gr) = (0u64, 0u64, 0u64);
            for i in 0..m { if let Some(sum) = s.entry_summary(i)? { if let Some(ev) = sum.event_summary {
                if ev.event_type.is_some() { ty += 1 } if ev.timestamp.is_some() { ts += 1 } if ev.grouping.is_some() { gr += 1 } } } }
            let f = |x: u64| if m == 0 { 0.0 } else { x as f64 / m as f64 };
            no_files.push((n, f(ty), f(ts), f(gr)));
        }
    }
    det_ns.sort();
    let pct = |q: f64| if det_ns.is_empty() { 0 } else { det_ns[((det_ns.len() as f64 - 1.0) * q).round() as usize] };
    println!("strings>= {min}B: n={} detect_ns p50={} p95={} max={}", det_ns.len(), pct(0.5), pct(0.95), pct(1.0));
    for ((c, k), v) in &counts { println!("{c:16} {k:12} {v}"); }
    no_files.sort_by_key(|x| x.0);
    println!("hint=no files (entries, type%, ts%, group% over first<=200):");
    for (n, a, b, c) in &no_files { println!("  n={n:5} type={:.0}% ts={:.0}% group={:.0}%", a*100.0, b*100.0, c*100.0); }
    Ok(())
}
