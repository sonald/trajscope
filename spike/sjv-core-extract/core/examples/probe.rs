//! Probe: index local JSONL files with the viewer core; print only counts and timings.
use std::path::Path;
use std::time::Instant;
use sjv_core_spike::jsonl_entry::EntryStatus;
use sjv_core_spike::jsonl_session::JsonlSession;

fn main() -> std::io::Result<()> {
    let paths: Vec<String> = std::env::args().skip(1).collect();
    let (mut files, mut bytes, mut entries, mut hint_yes, mut hint_no, mut hint_none) = (0u64, 0u64, 0u64, 0, 0, 0);
    let (mut valid, mut bad_json, mut bad_utf8, mut oversized) = (0u64, 0u64, 0u64, 0u64);
    let (mut with_type, mut with_ts, mut with_group) = (0u64, 0u64, 0u64);
    let mut index_us: Vec<u128> = Vec::new();
    let mut select_us: Vec<u128> = Vec::new();
    let mut max_entry = 0u64; let mut summaries = 0u64; let mut per_file_gap: Vec<(usize,u64,u64)> = Vec::new();
    for p in &paths {
        let t0 = Instant::now();
        let mut s = JsonlSession::open(Path::new(p))?;
        let mut prog = s.progress()?;
        while !prog.complete { prog = s.scan_next()?; }
        index_us.push(t0.elapsed().as_micros());
        files += 1;
        bytes += s.identity().size;
        let n = prog.total_entries.unwrap_or(prog.indexed_entries);
        entries += n;
        match prog.event_stream_hint { Some(true) => hint_yes += 1, Some(false) => hint_no += 1, None => hint_none += 1 }
        let before = summaries;
        for i in 0..n {
            if let Some(sum) = s.entry_summary(i)? {
                summaries += 1;
                max_entry = max_entry.max(sum.location.byte_end - sum.location.byte_start);
                match sum.status {
                    EntryStatus::Valid => valid += 1,
                    EntryStatus::InvalidJson(_) => bad_json += 1,
                    EntryStatus::InvalidUtf8 => bad_utf8 += 1,
                    EntryStatus::Oversized => oversized += 1,
                }
                if let Some(ev) = sum.event_summary {
                    if ev.event_type.is_some() { with_type += 1; }
                    if ev.timestamp.is_some() { with_ts += 1; }
                    if ev.grouping.is_some() { with_group += 1; }
                }
            }
        }
        if summaries - before != n { per_file_gap.push((files as usize, n, summaries - before)); }
        // select (seek + parse) up to 20 entries spread across the file
        let step = (n / 20).max(1);
        let mut i = 0;
        while i < n {
            let t = Instant::now();
            let _ = s.select_entry(i)?;
            select_us.push(t.elapsed().as_micros());
            i += step;
        }
    }
    index_us.sort(); select_us.sort();
    let pct = |v: &Vec<u128>, q: f64| if v.is_empty() { 0 } else { v[((v.len() as f64 - 1.0) * q).round() as usize] };
    println!("summaries={summaries} gaps={:?}", &per_file_gap[..per_file_gap.len().min(5)]);
    println!("files={files} bytes={bytes} entries={entries} max_entry_bytes={max_entry}");
    println!("status valid={valid} invalid_json={bad_json} invalid_utf8={bad_utf8} oversized={oversized}");
    println!("event_stream_hint yes={hint_yes} no={hint_no} undecided={hint_none}");
    println!("entry_summary has_type={with_type} has_timestamp={with_ts} has_grouping={with_group}");
    println!("index_us_per_file p50={} p95={} max={} total_ms={}", pct(&index_us,0.5), pct(&index_us,0.95), pct(&index_us,1.0), index_us.iter().sum::<u128>()/1000);
    println!("select_entry_us n={} p50={} p95={} max={}", select_us.len(), pct(&select_us,0.5), pct(&select_us,0.95), pct(&select_us,1.0));
    Ok(())
}
