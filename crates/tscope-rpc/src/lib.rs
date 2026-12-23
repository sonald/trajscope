//! `tscope serve --stdio` (05 M4-1, 02 §7.2): JSON-RPC 2.0, one message per line (NDJSON), in
//! front of a [`Shell`]. The terminal app sends keys and text and draws what comes back.
//!
//! Methods (params → result):
//! - `hello` → `{name, version, protocol}`
//! - `state` → the page's view model ([`Shell::vm`])
//! - `key {key}` → `{used, state}`: a key by name (`j`, `enter`, `backspace`, `shift+tab`…)
//! - `type {text}` → `{state}`: typed text, for the page's text box
//! - `open {path}` → `{state}`: a session or a dataset sample in the reader
//! - `rows {from, count}` → `{total, from, rows}`: the reader's conversation rows, at most 100
//! - `goto {screen}` → `{state}`: `home`, `sessions`, `datasets`, `stats`
//! - `filter {everything}` → `{state}`: the session list's filter; `everything: true` keeps all
//!
//! The state has `export` (05 M6-2) while the export sheet shows (Ctrl+E on the session list,
//! the task table and the review queue): it then takes every key.
//!
//! Every response is at most 1 MiB encoded (02 §7.2); long texts in the state are cut at 256
//! KiB and a rows window shrinks until it fits.

use std::io::{BufRead, Write};

use serde_json::{Value, json};
use tscope_service::shell::{Screen, Shell};

pub const PROTOCOL: u32 = 1;
/// The most one response may be, encoded.
pub const MAX_RESPONSE: usize = 1024 * 1024;

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// Answer one request (a parsed JSON-RPC message).
pub fn handle(shell: &mut Shell, req: &Value) -> Value {
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let Some(method) = req.get("method").and_then(Value::as_str) else {
        return error(&id, -32600, "不是 JSON-RPC 请求：没有 method");
    };
    // Answers that came back from requests running on their own (05 M5-6).
    shell.poll();
    let p = req.get("params").cloned().unwrap_or(Value::Null);
    let s = |k: &str| p.get(k).and_then(Value::as_str).map(str::to_string);
    let n = |k: &str, d: u64| p.get(k).and_then(Value::as_u64).unwrap_or(d) as usize;
    let result = match method {
        "hello" => json!({"name": "tscope", "version": env!("CARGO_PKG_VERSION"), "protocol": PROTOCOL}),
        "state" => shell.vm(),
        "key" => {
            let Some(k) = s("key") else { return error(&id, -32602, "key 要一个 key") };
            let used = shell.key(&k);
            json!({"used": used, "state": shell.vm()})
        }
        "type" => {
            let Some(t) = s("text") else { return error(&id, -32602, "type 要一个 text") };
            shell.type_text(&t);
            json!({"state": shell.vm()})
        }
        "open" => {
            let Some(path) = s("path") else { return error(&id, -32602, "open 要一个 path") };
            shell.open(std::path::Path::new(&path));
            json!({"state": shell.vm()})
        }
        // A path pasted into the terminal, as a terminal pastes a dropped file's (06 M6-10).
        "drop" => {
            let Some(text) = s("text") else { return error(&id, -32602, "drop 要一个 text") };
            match tscope_service::sniff::pasted_path(&text) {
                Some(path) => {
                    shell.open_dropped(&path);
                }
                None => shell.notice = Some("粘贴的不是一个文件的路径".into()),
            }
            json!({"state": shell.vm()})
        }
        "goto" => {
            match s("screen").as_deref() {
                Some("home") => shell.enter_home(),
                Some("sessions") => shell.enter_sessions(),
                Some("datasets") => shell.enter_datasets(),
                Some("stats") => shell.enter_stats(),
                other => return error(&id, -32602, &format!("没有 {other:?} 这一页")),
            }
            json!({"state": shell.vm()})
        }
        "filter" => {
            if p.get("everything").and_then(Value::as_bool) == Some(true) {
                shell.set_filter(tscope_service::filter::Filter::everything());
            }
            json!({"state": shell.vm()})
        }
        "strip" => shell.strip(n("columns", 200)),
        "raw_rows" => shell.raw_rows(n("from", 1) as u32, n("count", 50) as u32, n("cells", 40)),
        "rows" => {
            // Shrink the window until the answer fits.
            let (from, mut count) = (n("from", 0), n("count", 100).min(100));
            loop {
                let r = shell.rows(from, count);
                if count <= 1 || r.to_string().len() <= MAX_RESPONSE - 1024 {
                    break r;
                }
                count /= 2;
            }
        }
        other => return error(&id, -32601, &format!("没有 {other} 这个方法")),
    };
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

/// Serve requests from `input` until it ends, one response line for each request line.
pub fn serve(shell: &mut Shell, input: impl BufRead, mut output: impl Write) -> anyhow::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let resp = match serde_json::from_str::<Value>(&line) {
            Ok(req) => handle(shell, &req),
            Err(e) => error(&Value::Null, -32700, &format!("不是 JSON：{e}")),
        };
        let mut text = resp.to_string();
        if text.len() > MAX_RESPONSE {
            text = error(&resp["id"], -32000, "回答超过 1 MiB").to_string();
        }
        text.push('\n');
        output.write_all(text.as_bytes())?;
        output.flush()?;
    }
    Ok(())
}

/// Which page a shell is on (for front ends and tests).
pub fn screen(shell: &Shell) -> Screen {
    shell.screen
}
