//! Exporting a query's result (05 M6-2, 01 X-1). Redacted by default (06 §4 A2: only exports
//! are redacted), with one [`Redactor`] per export, so a value has one placeholder throughout
//! and the dry run lists exactly what the export changes.
//!
//! - Parquet, CSV: the result table itself. It is first kept in a DuckDB temporary table; each
//!   text column is redacted in row order, then DuckDB writes the file. Read back by a new
//!   in-memory DuckDB: same rows, same columns.
//! - TSM (our trajectory model), JSONL: one line per trajectory of the result (it needs a
//!   `path` or `traj_id` column), its events with each tool call's whole input and output.
//! - STS-Format (<https://huggingface.co/docs/hub/session-traces-format>): a folder with one
//!   file per trajectory: a `session` line, then `message` lines (user, assistant with its
//!   reasoning and tool calls, tool). What STS has no place for (compactions, interruptions,
//!   slash commands, subagent files …) is left out and counted. Each file is checked by
//!   [`check_sts`] before the folder is kept.
//!
//! Where: never into a harness's folder or the index, never over something that exists; written
//! under a temporary name and renamed when done. File names are trajectory ids, never titles.
//! Next to a redacted export goes `<name>.redaction.tsv`: the rules version and how many
//! values each rule changed (no ids, nothing of the values).

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tscope_analysis::redact::{Change, Redactor, VERSION};
use tscope_model::{EventKind, Harness, Trajectory};
use tscope_query::Query;
use tscope_query::duckdb::Connection;

use crate::detail::step_detail;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Parquet,
    Csv,
    /// Our trajectory model, one trajectory per line.
    Tsm,
    /// Hugging Face session traces, one file per trajectory.
    Sts,
}

impl Format {
    pub fn parse(s: &str) -> Option<Format> {
        Some(match s {
            "parquet" => Format::Parquet,
            "csv" => Format::Csv,
            "tsm" | "jsonl" => Format::Tsm,
            "sts" => Format::Sts,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Format::Parquet => "Parquet",
            Format::Csv => "CSV",
            Format::Tsm => "TSM JSONL",
            Format::Sts => "STS-Format",
        }
    }

    /// Whether it writes trajectories (from the result's paths) rather than the result table.
    pub fn per_trajectory(self) -> bool {
        matches!(self, Format::Tsm | Format::Sts)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub redact: bool,
    /// Change ids not to make (from the dry run).
    pub skip: Vec<String>,
}

/// What an export did, or (dry run) would do.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    /// Rows (table formats) or trajectories (per-trajectory formats).
    pub rows: usize,
    pub columns: Vec<String>,
    /// What redaction changed, in the order first found; empty when not redacting.
    pub changes: Vec<Change>,
    /// STS: per kind of record left out, how many.
    pub dropped: BTreeMap<&'static str, usize>,
    /// CSV: text cells starting with `=`, `+`, `-` or `@` (a spreadsheet may take them as a
    /// formula). Written as they are.
    pub formula_cells: usize,
    /// Text columns of a nested type, written as their text.
    pub flattened: Vec<String>,
    /// Trajectories the result named that could not be read.
    pub unreadable: usize,
    /// What reading the written file back found; empty for a dry run.
    pub checked: String,
    pub written: Option<PathBuf>,
}

/// Folders an export must not write into: the harnesses' own folders, the sources added, and
/// the index.
pub fn protected_dirs(data: &Path) -> Vec<PathBuf> {
    let mut v = vec![data.to_path_buf()];
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        v.extend([home.join(".claude"), home.join(".codex"), home.join(".pi")]);
        if let Some(config) = crate::sources::config_root() {
            v.extend(crate::sources::load(&home, &config).into_iter().map(|s| s.root));
        }
    }
    v
}

/// Whether `out` may be written: its folder exists and is none of `protected` (nor inside one),
/// and nothing is there yet.
pub fn check_out(out: &Path, protected: &[PathBuf]) -> Result<()> {
    if out.exists() || out.symlink_metadata().is_ok() {
        bail!("{} 已经存在：导出不覆盖，换一个名字", out.display());
    }
    let parent = match out.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let dir = parent.canonicalize().with_context(|| format!("目录 {} 不存在", parent.display()))?;
    for p in protected {
        let p = p.canonicalize().unwrap_or_else(|_| p.clone());
        if dir.starts_with(&p) {
            bail!("不往 {} 里写：那是 agent 的会话目录或者索引", p.display());
        }
    }
    let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if name.is_empty() || name.ends_with(".part") {
        bail!("换一个文件名");
    }
    Ok(())
}

static TEMP: AtomicUsize = AtomicUsize::new(0);

fn quote(c: &str) -> String {
    format!("\"{}\"", c.replace('"', "\"\""))
}

fn literal(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', "''"))
}

/// The temporary name a file or folder is written under, then renamed from.
fn part(out: &Path) -> PathBuf {
    let mut s = out.as_os_str().to_owned();
    s.push(format!(".{}.part", std::process::id()));
    PathBuf::from(s)
}

/// Export the rows of `sql` (compiled TQL) as `format` to `out`; with `out` None, a dry run:
/// everything but writing.
pub fn export(q: &Query, sql: &str, format: Format, out: Option<&Path>, opts: &Options) -> Result<Outcome> {
    let mut r = Redactor::new(opts.skip.iter().cloned());
    let mut red = opts.redact.then_some(&mut r);
    let mut o = if format.per_trajectory() {
        let paths = paths_of(q, sql)?;
        if let Some(r) = red.as_deref_mut() {
            learn_files(r, &paths);
        }
        match format {
            Format::Tsm => tsm(&paths, out, red)?,
            _ => sts(&paths, out, red)?,
        }
    } else {
        table(q, sql, format, out, red)?
    };
    if opts.redact {
        o.changes = r.changes();
        if let Some(out) = &o.written {
            let side = sidecar(out);
            std::fs::write(&side, summary(&o.changes)).with_context(|| format!("写不了 {}", side.display()))?;
        }
    }
    Ok(o)
}

/// Learn the user names in the files' home paths before redacting any of them.
fn learn_files(r: &mut Redactor, paths: &[PathBuf]) {
    for (i, p) in paths.iter().enumerate() {
        if let Ok(bytes) = std::fs::read(p) {
            let at = format!("第 {} 条轨迹", i + 1);
            String::from_utf8_lossy(&bytes).lines().for_each(|l| r.learn(l, &at));
        }
    }
}

/// Where the redaction summary of an export goes.
pub fn sidecar(out: &Path) -> PathBuf {
    let mut s = out.as_os_str().to_owned();
    s.push(".redaction.tsv");
    PathBuf::from(s)
}

/// The rules version and how many values each rule changed: what may travel with an export.
pub fn summary(changes: &[Change]) -> String {
    let mut by: BTreeMap<&str, (usize, usize, usize)> = BTreeMap::new();
    for c in changes {
        let e = by.entry(c.rule).or_default();
        if c.skipped {
            e.2 += 1;
        } else {
            e.0 += 1;
            e.1 += c.count;
        }
    }
    let mut s = format!("rules_version\t{VERSION}\nrule\tvalues\toccurrences\tskipped_values\n");
    for (rule, (n, k, sk)) in by {
        let _ = writeln!(s, "{rule}\t{n}\t{k}\t{sk}");
    }
    s
}

// ---- table formats ----

fn table(q: &Query, sql: &str, format: Format, out: Option<&Path>, mut red: Option<&mut Redactor>) -> Result<Outcome> {
    let db = q.connection();
    let t = format!("export_{}", TEMP.fetch_add(1, Ordering::Relaxed));
    db.execute_batch(&format!("CREATE TEMP TABLE {t} AS {sql}"))?;
    let result = (|| {
        let mut o = Outcome::default();
        let cols: Vec<(String, String)> = {
            let mut st = db.prepare(&format!("DESCRIBE {t}"))?;
            st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<Result<_, _>>()?
        };
        o.columns = cols.iter().map(|c| c.0.clone()).collect();
        o.rows = db.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get::<_, i64>(0))? as usize;
        let mut text = Vec::new();
        for (c, ty) in &cols {
            if ty == "VARCHAR" {
                text.push(c.clone());
            } else if ty.contains("VARCHAR") || ty.starts_with("STRUCT") || ty.starts_with("MAP") || ty.contains("JSON")
            {
                db.execute_batch(&format!("ALTER TABLE {t} ALTER {} TYPE VARCHAR", quote(c)))?;
                o.flattened.push(c.clone());
                text.push(c.clone());
            }
        }
        if let Some(r) = red.as_deref_mut() {
            let columns: Vec<Vec<String>> = text.iter().map(|c| column(db, &t, c)).collect::<Result<_>>()?;
            for (c, values) in text.iter().zip(&columns) {
                values.iter().for_each(|v| r.learn(v, c));
            }
            for (c, values) in text.iter().zip(&columns) {
                redact_column(db, &t, c, values, r)?;
            }
        }
        if format == Format::Csv {
            for c in &text {
                o.formula_cells += db.query_row(
                    &format!("SELECT count(*) FROM {t} WHERE left({0}, 1) IN ('=', '+', '-', '@')", quote(c)),
                    [],
                    |r| r.get::<_, i64>(0),
                )? as usize;
            }
        }
        let Some(out) = out else { return Ok(o) };
        let tmp = part(out);
        let how = match format {
            Format::Parquet => "FORMAT parquet",
            _ => "FORMAT csv, HEADER true",
        };
        db.execute_batch(&format!("COPY {t} TO {} ({how})", literal(&tmp)))?;
        match read_back(&tmp, format) {
            Ok((rows, columns)) if rows == o.rows && columns == o.columns => {
                o.checked = format!("读回：{rows} 行、{} 列，和查询结果相同", columns.len());
            }
            Ok((rows, columns)) => {
                let _ = std::fs::remove_file(&tmp);
                bail!(
                    "读回的是 {rows} 行、{} 列，查询结果是 {} 行、{} 列：没有导出",
                    columns.len(),
                    o.rows,
                    o.columns.len()
                );
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(e.context("读回写出的文件失败：没有导出"));
            }
        }
        std::fs::rename(&tmp, out)?;
        o.written = Some(out.to_path_buf());
        Ok(o)
    })();
    let _ = db.execute_batch(&format!("DROP TABLE IF EXISTS {t}"));
    result
}

/// A text column of temporary table `t`, in row order, without its NULLs.
fn column(db: &Connection, t: &str, c: &str) -> Result<Vec<String>> {
    let mut st = db.prepare(&format!("SELECT {} FROM {t} ORDER BY rowid", quote(c)))?;
    let v = st
        .query_map([], |row| row.get::<_, Option<String>>(0))?
        .filter_map(|v| v.transpose())
        .collect::<Result<_, _>>()?;
    Ok(v)
}

/// Redact one text column of temporary table `t` (its `values`, in row order).
fn redact_column(db: &Connection, t: &str, c: &str, values: &[String], r: &mut Redactor) -> Result<()> {
    let mut map: HashMap<String, String> = HashMap::new();
    for (i, v) in values.iter().enumerate() {
        let new = r.keyed(c, v, &format!("第 {} 行的 {c}", i + 1));
        if new != *v {
            map.insert(v.clone(), new);
        }
    }
    if map.is_empty() {
        return Ok(());
    }
    let m = format!("{t}_m");
    db.execute_batch(&format!("CREATE TEMP TABLE {m} (old VARCHAR, new VARCHAR)"))?;
    {
        let mut app = db.appender(&m)?;
        for (a, b) in &map {
            app.append_row([a, b])?;
        }
    }
    db.execute_batch(&format!(
        "UPDATE {t} SET {0} = {m}.new FROM {m} WHERE {t}.{0} = {m}.old; DROP TABLE {m};",
        quote(c)
    ))?;
    Ok(())
}

/// Rows and column names of a written Parquet or CSV file, read by a DuckDB of its own.
pub fn read_back(path: &Path, format: Format) -> Result<(usize, Vec<String>)> {
    let db = Connection::open_in_memory()?;
    db.execute_batch("SET autoinstall_known_extensions = false; SET autoload_known_extensions = false;")?;
    let from = match format {
        Format::Parquet => format!("read_parquet({})", literal(path)),
        _ => format!("read_csv({}, header = true, all_varchar = true)", literal(path)),
    };
    let rows = db.query_row(&format!("SELECT count(*) FROM {from}"), [], |r| r.get::<_, i64>(0))? as usize;
    let mut st = db.prepare(&format!("DESCRIBE SELECT * FROM {from}"))?;
    let columns = st.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<_, _>>()?;
    Ok((rows, columns))
}

// ---- per-trajectory formats ----

/// The session files the result names (its `path` column, or its `traj_id` looked up), sorted,
/// each once.
pub fn paths_of(q: &Query, sql: &str) -> Result<Vec<PathBuf>> {
    let cols = q.table(&format!("SELECT * FROM ({sql}) LIMIT 0"))?.columns;
    let list = if cols.iter().any(|c| c == "path") {
        q.table(&format!("SELECT DISTINCT path FROM ({sql}) WHERE path IS NOT NULL"))?
    } else if cols.iter().any(|c| c == "traj_id") {
        q.table(&format!(
            "SELECT DISTINCT t.path FROM trajectories t WHERE t.traj_id IN (SELECT traj_id FROM ({sql})) AND t.path IS NOT NULL"
        ))?
    } else {
        bail!("导出成 JSONL 要查询结果里有 path 或 traj_id 列（比如查 trajectories）");
    };
    let mut v: Vec<PathBuf> =
        list.rows.into_iter().filter_map(|r| r.into_iter().next().flatten()).map(PathBuf::from).collect();
    v.sort();
    Ok(v)
}

/// The id written for a trajectory: the index's id, so it matches `traj_id` in queries.
fn id_of(t: &Trajectory) -> String {
    crate::index::traj_id_of(t).to_string()
}

/// A tool call's whole input (as JSON) and output, from the file.
fn call_body(t: &Trajectory, seq: u32) -> (Value, Option<String>) {
    match step_detail(t, seq, 0) {
        Ok(d) => {
            let input = serde_json::from_str(&d.input_literal).unwrap_or(Value::String(d.input_literal));
            (input, d.result.map(|_| d.output_text))
        }
        Err(_) => (Value::Null, None),
    }
}

fn strip_spans(v: &mut Value) {
    match v {
        Value::Object(o) => {
            o.remove("span");
            o.values_mut().for_each(strip_spans);
        }
        Value::Array(a) => a.iter_mut().for_each(strip_spans),
        _ => {}
    }
}

/// One TSM line: the trajectory as our model has it (without byte offsets into the source
/// file), each tool call with `input` and `output` in full.
pub fn tsm_line(t: &Trajectory) -> Result<Value> {
    let mut v = serde_json::to_value(t)?;
    if let Value::Object(o) = &mut v {
        o.insert("tsm".into(), json!(1));
        o.insert("traj_id".into(), json!(id_of(t)));
    }
    if let Some(events) = v.get_mut("events").and_then(Value::as_array_mut) {
        for (e, ev) in events.iter_mut().zip(&t.events) {
            if matches!(ev.kind, EventKind::ToolCall(_)) {
                let (input, output) = call_body(t, ev.seq);
                if let Some(k) = e.get_mut("kind").and_then(Value::as_object_mut) {
                    k.insert("input".into(), input);
                    k.insert("output".into(), output.map_or(Value::Null, Value::String));
                }
            }
        }
    }
    strip_spans(&mut v);
    Ok(v)
}

fn tsm(paths: &[PathBuf], out: Option<&Path>, mut red: Option<&mut Redactor>) -> Result<Outcome> {
    let mut o = Outcome::default();
    let mut body = String::new();
    let mut seqs: Vec<Vec<u32>> = Vec::new();
    for (i, p) in paths.iter().enumerate() {
        let Ok(t) = crate::open(p) else {
            o.unreadable += 1;
            continue;
        };
        let mut v = tsm_line(&t)?;
        if let Some(r) = red.as_deref_mut() {
            r.json(&mut v, &format!("第 {} 条轨迹", i + 1));
        }
        seqs.push(t.events.iter().map(|e| e.seq).collect());
        body += &serde_json::to_string(&v)?;
        body.push('\n');
        o.rows += 1;
    }
    let Some(out) = out else { return Ok(o) };
    let tmp = part(out);
    std::fs::write(&tmp, &body).with_context(|| format!("写不了 {}", tmp.display()))?;
    let back = std::fs::read_to_string(&tmp)?;
    let mut n = 0;
    for (line, want) in back.lines().zip(&seqs) {
        let v: Value = serde_json::from_str(line)?;
        let got: Vec<u32> = v["events"]
            .as_array()
            .map(|a| a.iter().filter_map(|e| e["seq"].as_u64().map(|s| s as u32)).collect())
            .unwrap_or_default();
        if &got != want {
            let _ = std::fs::remove_file(&tmp);
            bail!("读回第 {} 条轨迹的事件序号对不上：没有导出", n + 1);
        }
        n += 1;
    }
    if n != o.rows {
        let _ = std::fs::remove_file(&tmp);
        bail!("读回 {n} 条轨迹，写的是 {} 条：没有导出", o.rows);
    }
    std::fs::rename(&tmp, out)?;
    o.checked = format!("读回：{n} 条轨迹，每条的事件序号和读入的相同");
    o.written = Some(out.to_path_buf());
    Ok(o)
}

// ---- STS ----

/// The harness name STS gets.
fn sts_harness(h: Harness) -> &'static str {
    match h {
        Harness::ClaudeCode => "claude-code",
        Harness::Codex => "codex",
        Harness::Pi => "pi",
        Harness::Dataset => "dataset",
    }
}

#[derive(Default)]
struct Msg {
    role: &'static str,
    content: String,
    reasoning: String,
    calls: Vec<(String, String, Value)>,
    call_id: Option<String>,
    ts: Option<i64>,
    model: Option<String>,
    group: Option<u32>,
}

/// One trajectory as STS lines (redacted when `red` is given), and what was left out.
pub fn sts_lines(
    t: &Trajectory,
    mut red: Option<&mut Redactor>,
    at: &str,
    dropped: &mut BTreeMap<&'static str, usize>,
) -> Result<Vec<String>> {
    let text = |s: &str, red: &mut Option<&mut Redactor>| match red.as_deref_mut() {
        Some(r) => r.text(s, at),
        None => s.to_string(),
    };
    let mut msgs: Vec<Msg> = Vec::new();
    let mut drop = |k: &'static str| *dropped.entry(k).or_default() += 1;
    for ev in &t.events {
        let group = ev.call_group;
        // Agent output joins the open assistant message of the same model call.
        let joins =
            |msgs: &Vec<Msg>| msgs.last().is_some_and(|m| m.role == "assistant" && group.is_some() && m.group == group);
        match &ev.kind {
            EventKind::Prompt { text: s, .. } => {
                msgs.push(Msg { role: "user", content: text(s, &mut red), ts: ev.ts, ..Msg::default() })
            }
            EventKind::AgentText { .. } | EventKind::Thinking { .. } | EventKind::ToolCall(_) => {
                if matches!(&ev.kind, EventKind::Thinking { text, .. } if text.is_empty()) {
                    drop("只有签名的思考");
                    continue;
                }
                if !joins(&msgs) {
                    let model = group.and_then(|g| t.model_calls.get(g as usize)).and_then(|c| c.model.clone());
                    msgs.push(Msg { role: "assistant", ts: ev.ts, model, group, ..Msg::default() });
                }
                let m = msgs.last_mut().expect("pushed");
                match &ev.kind {
                    EventKind::AgentText { text: s } => {
                        if !m.content.is_empty() {
                            m.content.push_str("\n\n");
                        }
                        m.content += &text(s, &mut red);
                    }
                    EventKind::Thinking { text: s, .. } => {
                        if !m.reasoning.is_empty() {
                            m.reasoning.push_str("\n\n");
                        }
                        m.reasoning += &text(s, &mut red);
                    }
                    EventKind::ToolCall(c) => {
                        let (mut input, _) = call_body(t, ev.seq);
                        if let Some(r) = red.as_deref_mut() {
                            r.json(&mut input, at);
                        }
                        m.calls.push((c.id.clone(), c.name.clone(), input));
                    }
                    _ => {}
                }
            }
            EventKind::ToolResult { call_seq } => {
                let Some(EventKind::ToolCall(c)) = t.event(*call_seq).map(|e| &e.kind) else {
                    drop("找不到调用的结果");
                    continue;
                };
                let out = call_body(t, *call_seq).1.unwrap_or_default();
                msgs.push(Msg {
                    role: "tool",
                    content: text(&out, &mut red),
                    call_id: Some(c.id.clone()),
                    ts: ev.ts,
                    ..Msg::default()
                });
            }
            EventKind::Interrupt => drop("中断"),
            EventKind::Compaction { .. } => drop("上下文压缩"),
            EventKind::Away { .. } => drop("离开摘要"),
            EventKind::Branch { .. } => drop("回到前面的分支"),
            EventKind::LocalCommand { .. } => drop("斜杠命令"),
            EventKind::Meta { .. } => drop("元记录"),
            EventKind::Unknown { .. } => drop("未识别的记录"),
            EventKind::Broken { .. } => drop("坏行"),
        }
    }
    if !t.subagents.is_empty() {
        *dropped.entry("子代理（没有展开）").or_default() += t.subagents.len();
    }
    let mut head =
        json!({"type": "session", "harness": sts_harness(t.harness), "id": id_of(t), "exportedBy": "trajscope"});
    if let Some(title) = &t.title {
        head["name"] = json!(text(title, &mut red));
    }
    let mut lines = vec![serde_json::to_string(&head)?];
    for m in msgs {
        let mut msg = json!({"role": m.role, "content": m.content});
        if !m.reasoning.is_empty() {
            msg["reasoningContent"] = json!(m.reasoning);
        }
        if !m.calls.is_empty() {
            let calls: Vec<Value> = m
                .calls
                .iter()
                .map(|(id, name, input)| {
                    json!({"id": id, "type": "function", "function": {"name": name, "arguments": input.to_string()}})
                })
                .collect();
            msg["toolCalls"] = Value::Array(calls);
        }
        if let Some(id) = m.call_id {
            msg["toolCallId"] = json!(id);
        }
        if let Some(ts) = m.ts {
            msg["timestamp"] = json!(ts);
        }
        if let Some(model) = m.model {
            msg["model"] = json!(model);
        }
        lines.push(serde_json::to_string(&json!({"type": "message", "message": msg}))?);
    }
    Ok(lines)
}

/// What [`check_sts`] counted in one file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StsCounts {
    pub messages: usize,
    pub calls: usize,
    pub results: usize,
}

/// Check one STS file's structure: the `session` line with `harness` and `id`; each message
/// with a known role; tool calls with an id, a name and arguments that are a JSON string; each
/// tool message answering a call made before it.
pub fn check_sts(text: &str) -> std::result::Result<StsCounts, String> {
    let mut lines = text.lines();
    let first: Value = serde_json::from_str(lines.next().ok_or("空文件")?).map_err(|e| format!("第 1 行：{e}"))?;
    if first["type"] != "session" || !first["harness"].is_string() || !first["id"].is_string() {
        return Err("第 1 行不是带 harness 和 id 的 session 行".into());
    }
    let mut n = StsCounts::default();
    let mut ids = std::collections::HashSet::new();
    for (i, l) in lines.enumerate() {
        let at = i + 2;
        let v: Value = serde_json::from_str(l).map_err(|e| format!("第 {at} 行：{e}"))?;
        if v["type"] != "message" {
            return Err(format!("第 {at} 行不是 message"));
        }
        let m = &v["message"];
        let role = m["role"].as_str().unwrap_or("");
        if !["user", "assistant", "system", "tool"].contains(&role) {
            return Err(format!("第 {at} 行的 role 不对"));
        }
        if !(m["content"].is_string() || m["content"].is_null() || m["content"].is_array()) {
            return Err(format!("第 {at} 行的 content 不对"));
        }
        if !(m["timestamp"].is_null() || m["timestamp"].is_i64()) {
            return Err(format!("第 {at} 行的 timestamp 不是毫秒数"));
        }
        if let Some(calls) = m.get("toolCalls") {
            for c in calls.as_array().ok_or(format!("第 {at} 行的 toolCalls 不是数组"))? {
                let id = c["id"].as_str().ok_or(format!("第 {at} 行有调用没有 id"))?;
                if !c["function"]["name"].is_string() {
                    return Err(format!("第 {at} 行有调用没有名字"));
                }
                let args = c["function"]["arguments"].as_str().ok_or(format!("第 {at} 行的 arguments 不是字符串"))?;
                serde_json::from_str::<Value>(args).map_err(|_| format!("第 {at} 行的 arguments 不是 JSON"))?;
                ids.insert(id.to_string());
                n.calls += 1;
            }
        }
        if role == "tool" {
            let id = m["toolCallId"].as_str().ok_or(format!("第 {at} 行的工具结果没有 toolCallId"))?;
            if !ids.contains(id) {
                return Err(format!("第 {at} 行的工具结果对不上前面的调用"));
            }
            n.results += 1;
        }
        n.messages += 1;
    }
    Ok(n)
}

fn sts(paths: &[PathBuf], out: Option<&Path>, mut red: Option<&mut Redactor>) -> Result<Outcome> {
    let mut o = Outcome::default();
    let mut files: Vec<(String, String)> = Vec::new();
    for (i, p) in paths.iter().enumerate() {
        let Ok(t) = crate::open(p) else {
            o.unreadable += 1;
            continue;
        };
        let lines = sts_lines(&t, red.as_deref_mut(), &format!("第 {} 条轨迹", i + 1), &mut o.dropped)?;
        let mut body = lines.join("\n");
        body.push('\n');
        files.push((format!("{}.jsonl", id_of(&t)), body));
        o.rows += 1;
    }
    let Some(out) = out else { return Ok(o) };
    let tmp = part(out);
    std::fs::create_dir(&tmp).with_context(|| format!("建不了 {}", tmp.display()))?;
    let mut total = StsCounts::default();
    for (name, body) in &files {
        let f = tmp.join(name);
        std::fs::write(&f, body)?;
        match check_sts(&std::fs::read_to_string(&f)?) {
            Ok(c) => {
                total.messages += c.messages;
                total.calls += c.calls;
                total.results += c.results;
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&tmp);
                bail!("写出的 {name} 不合 STS 的结构（{e}）：没有导出");
            }
        }
    }
    std::fs::rename(&tmp, out)?;
    o.checked = format!(
        "读回：{} 个文件都合 STS 的结构，{} 条消息、{} 次工具调用、{} 个结果",
        files.len(),
        total.messages,
        total.calls,
        total.results
    );
    o.written = Some(out.to_path_buf());
    Ok(o)
}

/// What an export will do (dry run) or did, as text: the same words in the CLI and both ends.
pub fn describe(o: &Outcome, format: Format, redact: bool) -> String {
    let what = if format.per_trajectory() { format!("{} 条轨迹", o.rows) } else { format!("{} 行", o.rows) };
    let mut s = match &o.written {
        Some(p) => format!("导出了 {what}（{}）到 {}\n{}\n", format.name(), p.display(), o.checked),
        None => format!("要导出 {what}（{}），还没写\n", format.name()),
    };
    if !format.per_trajectory() && !o.columns.is_empty() {
        let _ = writeln!(s, "列：{}", o.columns.join("、"));
    }
    if o.unreadable > 0 {
        let _ = writeln!(s, "有 {} 条轨迹读不了，没导出", o.unreadable);
    }
    if !o.flattened.is_empty() {
        let _ = writeln!(s, "这几列是嵌套类型，写成了文本：{}", o.flattened.join("、"));
    }
    if !o.dropped.is_empty() {
        let parts: Vec<String> = o.dropped.iter().map(|(k, n)| format!("{k} {n}")).collect();
        let _ = writeln!(s, "STS 里没有位置、没导出的：{}", parts.join("，"));
    }
    if o.formula_cells > 0 {
        let _ = writeln!(s, "有 {} 个格子以 = + - @ 开头，用表格软件打开时可能被当成公式；照原样写出", o.formula_cells);
    }
    if !redact {
        s += "没有脱敏（--no-redact）\n";
    } else if o.written.is_some() {
        let n = o.changes.iter().filter(|c| !c.skipped).count();
        let k: usize = o.changes.iter().filter(|c| !c.skipped).map(|c| c.count).sum();
        let side = o.written.as_deref().map(sidecar).unwrap_or_default();
        let _ = writeln!(s, "脱敏：规则第 {VERSION} 版，换掉 {n} 个值、{k} 处；每条规则的个数写在 {}", side.display());
    } else {
        s += &crate::redact::dump(&o.changes);
    }
    s
}
