//! 06 M6-10 拖入任意文件 (01 ING-6): what a dropped file or folder is, by what is in it (not by
//! its name), so the right reader opens it.
//!
//! - a session: Claude Code (and its subagent files), Codex, pi, or a trajectory imported from
//!   a dataset: the reader;
//! - rows of a dataset that a preset or one of your mappings recognises (JSON Lines, a JSON list,
//!   Parquet, or a folder of them): imported, then its task table;
//! - a folder of sessions: added as a folder to look in, and indexed;
//! - anything else in JSON or JSON Lines: read as records, each shown as a tree, marked 未识别
//!   ([`tscope_adapters::generic`]);
//! - other files (not JSON): not opened, and said why.

use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;
use tscope_adapters::{claude_code, codex, dataset, pi};
use tscope_model::Harness;

/// How much of a file is read to tell what it is.
const HEAD: u64 = 256 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A session file: Claude Code, Codex, pi, or a dataset's trajectory.
    Session(Harness),
    /// Rows of a dataset (a file, or a folder of them); the preset or mapping that recognises
    /// them.
    Rows { preset: String },
    /// A folder of sessions of this harness.
    Folder(Harness),
    /// JSON or JSON Lines nothing recognises: read as records (未识别); why.
    Unknown(String),
    /// Not something to open; why.
    No(String),
}

impl Kind {
    /// What it is, in a few words: "Claude Code 会话", "数据集的行（认作 verifiers/episodes）".
    pub fn label(&self) -> String {
        match self {
            Kind::Session(h) => format!("{} 会话", harness_name(*h)),
            Kind::Rows { preset } => format!("数据集的行（认作 {preset}）"),
            Kind::Folder(h) => format!("{} 会话的文件夹", harness_name(*h)),
            Kind::Unknown(why) => format!("未识别：{why}"),
            Kind::No(why) => format!("打不开：{why}"),
        }
    }

    /// Whether the reader opens it ([`crate::open`]).
    pub fn reads(&self) -> bool {
        matches!(self, Kind::Session(_) | Kind::Unknown(_))
    }
}

fn harness_name(h: Harness) -> &'static str {
    match h {
        Harness::ClaudeCode => "Claude Code",
        Harness::Codex => "Codex",
        Harness::Pi => "pi",
        Harness::Dataset => "数据集的轨迹",
        Harness::Other => "未识别",
    }
}

fn head(path: &Path) -> Vec<u8> {
    let mut v = Vec::new();
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.take(HEAD).read_to_end(&mut v);
    }
    v
}

/// The first row of a data file, read cheaply: the first line of JSON Lines, the first row
/// group's first row of Parquet, the first item of a (small) JSON list.
pub fn first_row(path: &Path) -> Option<Value> {
    let name = path.file_name()?.to_str()?;
    if name.ends_with(".parquet") {
        use parquet::file::reader::{FileReader, SerializedFileReader};
        let reader = SerializedFileReader::new(std::fs::File::open(path).ok()?).ok()?;
        let mut rows = reader.get_row_iter(None).ok()?;
        return rows.next()?.ok().map(|r| r.to_json_value());
    }
    if name.ends_with(".jsonl.zst") {
        let mut first = None;
        let _ = crate::datasets::read_rows(path).map(|r| first = r.into_iter().next());
        return first;
    }
    let bytes = head(path);
    let text = String::from_utf8_lossy(&bytes);
    let t = text.trim_start();
    if t.starts_with('[') {
        // A list: its first item, when the whole file is small enough to read.
        let size = std::fs::metadata(path).ok()?.len();
        if size > 8 << 20 {
            return None;
        }
        return crate::datasets::read_rows(path).ok()?.into_iter().next();
    }
    t.lines().find(|l| !l.trim().is_empty()).and_then(|l| serde_json::from_str(l).ok())
}

/// What `path` is. `config` has your mappings, recognised before the presets.
pub fn sniff(path: &Path, config: Option<&Path>) -> Kind {
    if path.is_dir() {
        return folder(path, config);
    }
    if !path.is_file() {
        return Kind::No("找不到这个文件".into());
    }
    let h = head(path);
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if codex::is_rollout(path) || codex::sniff(&h) {
        return Kind::Session(Harness::Codex);
    }
    if name.ends_with(".parquet") {
        return rows_or(
            path,
            config,
            Kind::No("Parquet 文件，但认不出是哪种数据集（可以写一份映射：tscope dataset peek）".into()),
        );
    }
    if pi::sniff(&h) {
        return Kind::Session(Harness::Pi);
    }
    if dataset::sniff(&h) {
        return Kind::Session(Harness::Dataset);
    }
    if claude_code::looks_like(&h) {
        return Kind::Session(Harness::ClaudeCode);
    }
    let first = h.iter().find(|b| !b.is_ascii_whitespace()).copied();
    match first {
        // A session file that is still empty: Claude Code writes them so.
        None if name.ends_with(".jsonl") => Kind::Session(Harness::ClaudeCode),
        None => Kind::No("文件是空的".into()),
        Some(b'{' | b'[') => rows_or(path, config, Kind::Unknown("认不出是哪种会话或数据集".into())),
        Some(_) if name.ends_with(".jsonl.zst") => {
            rows_or(path, config, Kind::No("压缩的 JSON Lines，认不出是什么".into()))
        }
        Some(_) => Kind::No("不是 JSON、JSON Lines 或 Parquet".into()),
    }
}

fn rows_or(path: &Path, config: Option<&Path>, otherwise: Kind) -> Kind {
    let presets = crate::datasets::presets(config);
    match first_row(path).and_then(|r| crate::datasets::sniff(&presets, &r)) {
        Some(m) => Kind::Rows { preset: m.name },
        None => otherwise,
    }
}

fn folder(dir: &Path, config: Option<&Path>) -> Kind {
    if let Some(h) = crate::sources::detect(dir) {
        return Kind::Folder(h);
    }
    let files: Vec<PathBuf> = crate::datasets::files_in(dir).unwrap_or_default();
    match files.first() {
        Some(f) => rows_or(f, config, Kind::No("文件夹里的数据文件认不出是哪种数据集".into())),
        None => Kind::No("文件夹里没有认得的会话，也没有 Parquet 或 JSON Lines 文件".into()),
    }
}

/// The path in what a terminal pastes when a file is dropped on it: the first line, without
/// the quotes or backslashes a shell would need, or a `file://` URL. None: not a path.
pub fn pasted_path(text: &str) -> Option<PathBuf> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let quoted =
        [('\'', '\''), ('"', '"')].iter().find_map(|&(a, b)| line.strip_prefix(a).and_then(|l| l.strip_suffix(b)));
    let path = if let Some(inner) = quoted {
        inner.to_string()
    } else if let Some(url) = line.strip_prefix("file://") {
        let url = url.strip_prefix("localhost").unwrap_or(url);
        percent_decode(url)?
    } else {
        // `/a\ b` as a shell escapes a space.
        let mut out = String::new();
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => out.extend(chars.next()),
                c => out.push(c),
            }
        }
        out
    };
    let path = match path.strip_prefix("~/") {
        Some(rest) => std::env::var_os("HOME").map(PathBuf::from)?.join(rest),
        None => PathBuf::from(path),
    };
    path.is_absolute().then_some(path)
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            out.push(u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}
