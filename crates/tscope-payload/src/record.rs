//! Reading one record back from its source file and flattening it for the 原文 page (05 M1-5).
//!
//! The reader keeps only a [`Span`]-like pointer per event; the bytes are read on demand with
//! a positioned read, then parsed with the span-preserving parser copied from SJV.

use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;

use crate::json::{parse_json, ChildLocator, JsonKind, NodeId, ParsedJson};
use crate::jsonl_entry::{inspect_entry, EntryStatus};
use crate::semantic_detection::{detect, Detection, NestedBudget};

/// Read `len` bytes at `offset` without moving any shared cursor. For a zstd-compressed file
/// (`.zst`, Codex rollouts) the offset is into the decompressed bytes, which are kept for the
/// last few files read.
pub fn read_at(path: &Path, offset: u64, len: u32) -> io::Result<Vec<u8>> {
    if is_zstd(path) {
        let whole = decompressed(path)?;
        let (a, b) = (offset as usize, offset as usize + len as usize);
        return whole
            .get(a..b)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "past the end of the decompressed file"));
    }
    let file = File::open(path)?;
    let mut buf = vec![0u8; len as usize];
    file.read_exact_at(&mut buf, offset)?;
    Ok(buf)
}

pub fn is_zstd(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "zst")
}

/// The whole file, decompressed if it is zstd. Compressed files are read through a small
/// cache keyed by path, size and modification time.
pub fn read_source(path: &Path) -> io::Result<std::sync::Arc<Vec<u8>>> {
    if is_zstd(path) {
        decompressed(path)
    } else {
        Ok(std::sync::Arc::new(std::fs::read(path)?))
    }
}

fn decompressed(path: &Path) -> io::Result<std::sync::Arc<Vec<u8>>> {
    use std::sync::{Arc, Mutex};
    type Key = (std::path::PathBuf, u64, Option<std::time::SystemTime>);
    static CACHE: Mutex<Vec<(Key, Arc<Vec<u8>>)>> = Mutex::new(Vec::new());
    let meta = std::fs::metadata(path)?;
    let key: Key = (path.to_path_buf(), meta.len(), meta.modified().ok());
    if let Some((_, v)) = CACHE.lock().unwrap().iter().find(|(k, _)| *k == key) {
        return Ok(v.clone());
    }
    let bytes = Arc::new(decode_zstd(&std::fs::read(path)?)?);
    let mut c = CACHE.lock().unwrap();
    c.retain(|(k, _)| k.0 != key.0);
    c.push((key, bytes.clone()));
    if c.len() > 4 {
        c.remove(0);
    }
    Ok(bytes)
}

/// Decompress every frame. A file still being written can end in a partial frame: what
/// decodes is kept, the rest is dropped.
fn decode_zstd(compressed: &[u8]) -> io::Result<Vec<u8>> {
    use std::io::Read;
    let mut out = Vec::new();
    let mut d = zstd::stream::read::Decoder::new(compressed)?;
    match d.read_to_end(&mut out) {
        Ok(_) => Ok(out),
        Err(_) if !out.is_empty() => Ok(out),
        Err(e) => Err(e),
    }
}

/// What the step and 原文 panes need from one record: read it back, check it, flatten it.
/// This is the path `benches/step_payload.rs` times (05 M1-5: p95 at most 1 ms).
pub fn step_payload(path: &Path, offset: u64, len: u32) -> io::Result<(&'static str, Vec<RawNode>, bool)> {
    let bytes = read_at(path, offset, len)?;
    let status = status_label(&bytes);
    let (rows, cut) = record_tree(&bytes, 2000, 120).unwrap_or_default();
    Ok((status, rows, cut))
}

/// Status of one JSONL line, as shown on the 原文 page.
pub fn status_label(bytes: &[u8]) -> &'static str {
    match inspect_entry(bytes) {
        EntryStatus::Valid => "有效",
        EntryStatus::InvalidUtf8 => "UTF-8 损坏",
        EntryStatus::InvalidJson(_) => "JSON 损坏",
        EntryStatus::Oversized => "过大",
    }
}

/// One row of the flattened record tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawNode {
    pub depth: u16,
    /// Object key, or `[i]` for array items (0-based, like the pointer); empty for the root.
    pub label: String,
    pub kind: &'static str,
    /// RFC 6901 JSON Pointer; array indices count from 0 (03 §8 C5).
    pub pointer: String,
    /// Scalars: the decoded value cut to `preview_chars`; containers: `{n}` or `[n]`.
    pub preview: String,
    /// Byte range of this value inside the line.
    pub start: usize,
    pub end: usize,
    /// For strings of 256 bytes or more: what SJV's detector thinks they are.
    pub detected: Option<&'static str>,
}

/// Flatten a record into rows, depth first, stopping after `max_nodes` rows.
/// Returns the rows and whether the tree was cut.
pub fn record_tree(bytes: &[u8], max_nodes: usize, preview_chars: usize) -> Result<(Vec<RawNode>, bool), String> {
    let parsed = parse_json(bytes).map_err(|e| e.kind.message().to_string())?;
    let mut out = Vec::new();
    let mut cut = false;
    walk(&parsed, parsed.root(), 0, String::new(), String::new(), &mut out, max_nodes, preview_chars, &mut cut);
    Ok((out, cut))
}

#[allow(clippy::too_many_arguments)]
fn walk(
    p: &ParsedJson<'_>,
    id: NodeId,
    depth: u16,
    label: String,
    pointer: String,
    out: &mut Vec<RawNode>,
    max: usize,
    preview_chars: usize,
    cut: &mut bool,
) {
    if out.len() >= max {
        *cut = true;
        return;
    }
    let node = p.node(id);
    let (kind, preview, detected) = match node.kind {
        JsonKind::Object => ("object", format!("{{{}}}", node.children.len()), None),
        JsonKind::Array => ("array", format!("[{}]", node.children.len()), None),
        JsonKind::String => {
            let decoded = p.decoded_string_for_node(node);
            let (text, more) = decoded.map(|d| d.prefix_chars(preview_chars)).unwrap_or_default();
            let detected = if node.span.end - node.span.start >= 256 {
                decoded.map(|d| {
                    let key = match &node.locator {
                        ChildLocator::ObjectKey { key, .. } => Some(key.as_str()),
                        _ => None,
                    };
                    match detect(&d.to_cow(), key, NestedBudget::default()) {
                        Detection::PlainText(_) => "文本",
                        Detection::Markdown => "Markdown",
                        Detection::NestedJson { .. } => "嵌套 JSON",
                        Detection::Code => "代码",
                        Detection::Html => "HTML",
                    }
                })
            } else {
                None
            };
            ("string", if more { format!("{text}…") } else { text }, detected)
        }
        JsonKind::Number => ("number", String::from_utf8_lossy(p.raw_lexeme(id)).into_owned(), None),
        JsonKind::True => ("bool", "true".into(), None),
        JsonKind::False => ("bool", "false".into(), None),
        JsonKind::Null => ("null", "null".into(), None),
    };
    out.push(RawNode {
        depth,
        label,
        kind,
        pointer: pointer.clone(),
        preview,
        start: node.span.start,
        end: node.span.end,
        detected,
    });
    for &child in &node.children {
        let (child_label, seg) = match &p.node(child).locator {
            ChildLocator::ArrayIndex(i) => (format!("[{i}]"), i.to_string()),
            ChildLocator::ObjectKey { key, .. } => (key.clone(), key.replace('~', "~0").replace('/', "~1")),
            ChildLocator::Root => (String::new(), String::new()),
        };
        walk(p, child, depth + 1, child_label, format!("{pointer}/{seg}"), out, max, preview_chars, cut);
        if *cut {
            return;
        }
    }
}

/// Byte range of the value at a JSON Pointer (RFC 6901, indices from 0) inside one line: the
/// value exactly as written in the file, escapes and all (03 §8 C2: copy source bytes).
pub fn locate(bytes: &[u8], pointer: &str) -> Option<(usize, usize)> {
    let parsed = parse_json(bytes).ok()?;
    let mut id = parsed.root();
    if !pointer.is_empty() {
        for seg in pointer.strip_prefix('/')?.split('/') {
            let seg = seg.replace("~1", "/").replace("~0", "~");
            id = *parsed.node(id).children.iter().find(|&&c| match &parsed.node(c).locator {
                ChildLocator::ArrayIndex(i) => seg.parse() == Ok(*i),
                ChildLocator::ObjectKey { key, .. } => *key == seg,
                ChildLocator::Root => false,
            })?;
        }
    }
    let span = parsed.node(id).span;
    Some((span.start, span.end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointers_count_from_zero_and_escape_keys() {
        let line = br#"{"message":{"content":[{"type":"text","text":"hi"}]},"a/b":1}"#;
        let (rows, cut) = record_tree(line, 100, 40).unwrap();
        assert!(!cut);
        let ptrs: Vec<&str> = rows.iter().map(|r| r.pointer.as_str()).collect();
        assert_eq!(
            ptrs,
            [
                "",
                "/message",
                "/message/content",
                "/message/content/0",
                "/message/content/0/type",
                "/message/content/0/text",
                "/a~1b"
            ]
        );
        assert_eq!(rows[3].label, "[0]");
        assert_eq!(rows[2].preview, "[1]");
        assert_eq!(rows[5].preview, "hi");
        assert_eq!(&line[rows[5].start..rows[5].end], br#""hi""#);
    }

    #[test]
    fn locate_gives_the_bytes_as_written() {
        let line = br#"{"m":{"c":[{"t":"a\nb","u":"\u4e2d"}]},"a/b":[1, 2]}"#;
        let at = |p: &str| locate(line, p).map(|(s, e)| std::str::from_utf8(&line[s..e]).unwrap().to_string());
        assert_eq!(at("/m/c/0/t").as_deref(), Some(r#""a\nb""#));
        assert_eq!(at("/m/c/0/u").as_deref(), Some(r#""\u4e2d""#));
        assert_eq!(at("/a~1b").as_deref(), Some("[1, 2]"));
        assert_eq!(at("").map(|s| s.len()), Some(line.len()));
        assert_eq!(at("/m/c/1"), None);
        assert_eq!(at("/nope"), None);
    }

    #[test]
    fn tree_is_cut_at_max_nodes() {
        let line = br#"{"a":[1,2,3,4,5,6,7,8,9]}"#;
        let (rows, cut) = record_tree(line, 4, 40).unwrap();
        assert!(cut);
        assert_eq!(rows.len(), 4);
    }

    #[test]
    fn status_labels() {
        assert_eq!(status_label(br#"{"a":1}"#), "有效");
        assert_eq!(status_label(br#"{"a":"#), "JSON 损坏");
        assert_eq!(status_label(b"{\"a\":\"\xff\"}"), "UTF-8 损坏");
    }

    #[test]
    fn read_at_reads_one_line() {
        let dir = std::env::temp_dir().join(format!("tscope-payload-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("x.jsonl");
        std::fs::write(&p, b"{\"a\":1}\n{\"b\":2}\n").unwrap();
        assert_eq!(read_at(&p, 8, 7).unwrap(), b"{\"b\":2}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
