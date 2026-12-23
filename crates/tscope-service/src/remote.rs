//! Datasets from the Hugging Face Hub (05 M3-2, 02 §4.2): list a dataset's files and sizes,
//! download the data files after you agree to the size, resume a download that broke off, and
//! never need the network again once they are here.
//!
//! ```text
//! <index>/downloads/<org>__<name>/manifest.json   the file list the Hub gave (for offline use)
//! <index>/downloads/<org>__<name>/<path>          a finished file
//! <index>/downloads/<org>__<name>/<path>.part     a file still coming (resumed with Range)
//! ```
//!
//! The endpoint is `HF_ENDPOINT` (default `https://huggingface.co`); `HF_TOKEN`, when set, is
//! sent for gated datasets. Proxies come from the usual environment variables.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteFile {
    pub path: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub dataset: String,
    pub revision: String,
    /// The data files (Parquet, JSON Lines, JSON), in path order.
    pub files: Vec<RemoteFile>,
}

impl Manifest {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

pub struct Hub {
    pub endpoint: String,
    token: Option<String>,
    agent: ureq::Agent,
    /// Set to stop a download between two reads ([`Hub::with_stop`]).
    stop: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

/// What a stopped download fails with (the files done stay, the one under way keeps its part).
pub const STOPPED: &str = "停下了，下好的留着，下次接着下";

/// Files that hold rows.
pub fn is_data_file(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    [".parquet", ".jsonl", ".json"].iter().any(|e| p.ends_with(e)) && !p.ends_with("dataset_infos.json")
}

impl Hub {
    pub fn from_env() -> Hub {
        let endpoint = std::env::var("HF_ENDPOINT").unwrap_or_else(|_| "https://huggingface.co".into());
        Hub::new(&endpoint, std::env::var("HF_TOKEN").ok())
    }

    pub fn new(endpoint: &str, token: Option<String>) -> Hub {
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(std::time::Duration::from_secs(20)))
            .user_agent("trajscope")
            .http_status_as_error(false)
            .build();
        Hub { endpoint: endpoint.trim_end_matches('/').to_string(), token, agent: config.into(), stop: None }
    }

    /// The same Hub, whose downloads stop when `stop` is set.
    pub fn with_stop(mut self, stop: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Hub {
        self.stop = Some(stop);
        self
    }

    fn stopped(&self) -> bool {
        self.stop.as_ref().is_some_and(|s| s.load(std::sync::atomic::Ordering::SeqCst))
    }

    fn get(&self, url: &str, range_from: Option<u64>) -> Result<ureq::http::Response<ureq::Body>> {
        let mut req = self.agent.get(url);
        if let Some(t) = &self.token {
            req = req.header("Authorization", format!("Bearer {t}"));
        }
        if let Some(from) = range_from {
            req = req.header("Range", format!("bytes={from}-"));
        }
        let resp = req.call().with_context(|| format!("连不上 {}", self.endpoint))?;
        match resp.status().as_u16() {
            200 | 206 => Ok(resp),
            401 | 403 => bail!("{url}：没有权限（受限的数据集要设置 HF_TOKEN）"),
            404 => bail!("{url}：没有这个数据集或文件"),
            s => bail!("{url}：服务器回了 {s}"),
        }
    }

    /// The dataset's data files and their sizes.
    pub fn manifest(&self, dataset: &str, revision: &str) -> Result<Manifest> {
        let url = format!("{}/api/datasets/{dataset}/tree/{revision}?recursive=true", self.endpoint);
        let body = self.get(&url, None)?.into_body().read_to_string()?;
        #[derive(Deserialize)]
        struct Entry {
            #[serde(rename = "type")]
            kind: String,
            path: String,
            #[serde(default)]
            size: u64,
        }
        let entries: Vec<Entry> = serde_json::from_str(&body).context("Hub 返回的文件列表看不懂")?;
        let mut files: Vec<RemoteFile> = entries
            .into_iter()
            .filter(|e| e.kind == "file" && is_data_file(&e.path))
            .map(|e| RemoteFile { path: e.path, size: e.size })
            .collect();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(Manifest { dataset: dataset.to_string(), revision: revision.to_string(), files })
    }

    /// Download one file into `to`, resuming from `to.part` if an earlier try broke off.
    /// `progress` gets the bytes the file has so far.
    pub fn download(&self, m: &Manifest, f: &RemoteFile, to: &Path, progress: &mut dyn FnMut(u64)) -> Result<()> {
        if fs::metadata(to).is_ok_and(|md| md.len() == f.size) {
            progress(f.size);
            return Ok(());
        }
        if let Some(dir) = to.parent() {
            fs::create_dir_all(dir)?;
        }
        let part = part_path(to);
        let mut have = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        if have > f.size {
            have = 0;
        }
        let url = format!("{}/datasets/{}/resolve/{}/{}", self.endpoint, m.dataset, m.revision, f.path);
        let resp = self.get(&url, (have > 0).then_some(have))?;
        // A server that ignored the Range sends the whole file: start over.
        let resumed = resp.status().as_u16() == 206;
        let mut out = fs::OpenOptions::new().create(true).append(resumed).write(true).truncate(!resumed).open(&part)?;
        if !resumed {
            have = 0;
        }
        let mut body = resp.into_body();
        let mut reader = body.as_reader();
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            if self.stopped() {
                out.sync_all()?;
                bail!(STOPPED);
            }
            let n = reader.read(&mut buf).context("下载中断了，再运行一次会接着下")?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            have += n as u64;
            progress(have);
        }
        out.sync_all()?;
        drop(out);
        if have != f.size {
            bail!("{} 只下到 {have} / {} 字节，再运行一次会接着下", f.path, f.size);
        }
        fs::rename(&part, to)?;
        Ok(())
    }
}

fn part_path(to: &Path) -> PathBuf {
    let mut p = to.as_os_str().to_owned();
    p.push(".part");
    PathBuf::from(p)
}

/// Where a dataset's downloads go.
pub fn dir(data: &Path, dataset: &str) -> PathBuf {
    data.join("downloads").join(dataset.replace('/', "__"))
}

pub fn save_manifest(data: &Path, m: &Manifest) -> Result<()> {
    let d = dir(data, &m.dataset);
    fs::create_dir_all(&d)?;
    fs::write(d.join("manifest.json"), serde_json::to_vec_pretty(m)?)?;
    Ok(())
}

pub fn load_manifest(data: &Path, dataset: &str) -> Option<Manifest> {
    serde_json::from_slice(&fs::read(dir(data, dataset).join("manifest.json")).ok()?).ok()
}

/// Every file of the manifest is downloaded whole.
pub fn complete(data: &Path, m: &Manifest) -> bool {
    let d = dir(data, &m.dataset);
    m.files.iter().all(|f| fs::metadata(d.join(&f.path)).is_ok_and(|md| md.len() == f.size))
}

/// The local paths of a manifest's files.
pub fn local_files(data: &Path, m: &Manifest) -> Vec<PathBuf> {
    let d = dir(data, &m.dataset);
    m.files.iter().map(|f| d.join(&f.path)).collect()
}

/// Free space on the disk that holds `path` (or the nearest folder above it that exists).
pub fn free_space(path: &Path) -> Option<u64> {
    let mut p = path;
    loop {
        if p.exists() {
            return fs4::available_space(p).ok();
        }
        p = p.parent()?;
    }
}

/// `1.2 GB`, `340 MB`, `12 KB`.
pub fn size_text(bytes: u64) -> String {
    match bytes {
        b if b >= 1_000_000_000 => format!("{:.1} GB", b as f64 / 1e9),
        b if b >= 1_000_000 => format!("{:.0} MB", b as f64 / 1e6),
        b if b >= 1_000 => format!("{:.0} KB", b as f64 / 1e3),
        b => format!("{b} 字节"),
    }
}

/// What [`get`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Got {
    /// You did not agree to download.
    Declined,
    /// The files are here (downloaded now or before) and the dataset is imported.
    Ready { files: usize, bytes: u64, downloaded: u64, offline: bool, imported: Option<crate::datasets::Imported> },
}

/// Get a dataset from the Hub into the index: list its files, ask `agree` (given the list and
/// the bytes still to download) when anything is missing, download, import. With every file
/// already here it needs no network: the saved list is used when the Hub cannot be reached.
/// `mapping`: the one to import with (a preset, or one you made); None picks it by the columns.
pub fn get(
    data: &Path,
    hub: &Hub,
    dataset: &str,
    revision: &str,
    mapping: Option<tscope_adapters::hf::Mapping>,
    agree: &mut dyn FnMut(&Manifest, u64) -> bool,
    progress: &mut dyn FnMut(&str, u64, u64),
) -> Result<Got> {
    let (m, offline) = match hub.manifest(dataset, revision) {
        Ok(m) => (m, false),
        Err(e) => match load_manifest(data, dataset) {
            Some(m) if complete(data, &m) => (m, true),
            _ => return Err(e),
        },
    };
    if m.files.is_empty() {
        bail!("{dataset} 里没有数据文件（Parquet、JSONL、JSON）");
    }
    if !offline {
        save_manifest(data, &m)?;
    }
    let d = dir(data, dataset);
    let missing: u64 = m
        .files
        .iter()
        .map(|f| {
            let have = fs::metadata(d.join(&f.path))
                .map(|md| md.len())
                .or_else(|_| fs::metadata(part_path(&d.join(&f.path))).map(|md| md.len()))
                .unwrap_or(0);
            f.size.saturating_sub(have.min(f.size))
        })
        .sum();
    if missing > 0 && !agree(&m, missing) {
        return Ok(Got::Declined);
    }
    for f in &m.files {
        hub.download(&m, f, &d.join(&f.path), &mut |have| progress(&f.path, have, f.size))?;
    }
    let imported = if crate::datasets::is_imported(data, dataset) && missing == 0 {
        None
    } else {
        Some(crate::datasets::import_mapped(data, &local_files(data, &m), mapping, Some(dataset), &[])?)
    };
    Ok(Got::Ready { files: m.files.len(), bytes: m.bytes(), downloaded: missing, offline, imported })
}

// ---------------------------------------------------------------------------------------------
// Looking before downloading (06 M6-8): the first rows of a dataset's first data file, read with
// HTTP Range requests, never the whole file. A Parquet file is read through its footer and only
// the pages the first rows need; a JSON Lines file from its start until enough lines are whole.
// A hard cap on the bytes fetched stops a preview that would read too much, and a server that
// answers a Range request with the whole file is refused, not read on. Ranges come from one
// commit of the dataset (the revision is pinned to its sha first), so pieces never mix versions.
// Nothing fetched here is written to disk or to the index.

/// Bytes a preview may fetch unless told otherwise.
pub const PEEK_CAP: u64 = 8 * 1024 * 1024;
/// Rows a preview reads unless told otherwise.
pub const PEEK_ROWS: usize = 5;
/// The size of one Range request (a Parquet page is read through these windows).
const WINDOW: u64 = 512 * 1024;
/// The footer is read with this much of the file's end.
const TAIL: u64 = 64 * 1024;

/// The first rows of a dataset on the Hub, and what reading them cost.
#[derive(Clone, Debug, PartialEq)]
pub struct Peek {
    pub dataset: String,
    /// The commit the rows come from.
    pub sha: String,
    /// The data files (the listing), and the one the rows come from.
    pub manifest: Manifest,
    pub file: RemoteFile,
    pub rows: Vec<serde_json::Value>,
    /// The rows' columns: a Parquet file's in its order, else in name order.
    pub columns: Vec<String>,
    /// Bytes fetched for the rows (the listing not counted).
    pub fetched: u64,
    /// Rows in all the files, when every one is a Parquet file whose footer says (at most
    /// [`COUNT_FILES`] of them; each footer is one more Range request).
    pub rows_total: Option<u64>,
}

/// Up to this many Parquet files have their rows counted for a preview.
pub const COUNT_FILES: usize = 8;

impl Hub {
    /// The commit a revision (a branch, a tag or a sha) is at now.
    pub fn sha(&self, dataset: &str, revision: &str) -> Result<String> {
        let url = format!("{}/api/datasets/{dataset}/revision/{revision}", self.endpoint);
        let body = self.get(&url, None)?.into_body().read_to_string()?;
        let v: serde_json::Value = serde_json::from_str(&body).context("Hub 返回的版本信息看不懂")?;
        v.get("sha").and_then(|s| s.as_str()).map(str::to_string).context("Hub 没说这个版本是哪个提交")
    }

    /// Bytes `from..to` of a URL, exactly: a server that ignores the Range is refused.
    fn range(&self, url: &str, from: u64, to: u64) -> Result<Vec<u8>> {
        let mut req = self.agent.get(url).header("Range", format!("bytes={from}-{}", to - 1));
        if let Some(t) = &self.token {
            req = req.header("Authorization", format!("Bearer {t}"));
        }
        let resp = req.call().with_context(|| format!("连不上 {}", self.endpoint))?;
        match resp.status().as_u16() {
            206 => {}
            200 => bail!("{url}：服务器不支持按范围读取，预览要整个下载，停下了"),
            401 | 403 => bail!("{url}：没有权限（受限的数据集要设置 HF_TOKEN）"),
            404 => bail!("{url}：没有这个文件"),
            s => bail!("{url}：服务器回了 {s}"),
        }
        let mut out = Vec::with_capacity((to - from) as usize);
        resp.into_body().into_reader().take(to - from).read_to_end(&mut out)?;
        if out.len() as u64 != to - from {
            bail!("{url}：要 {} 字节，只收到 {}", to - from, out.len());
        }
        Ok(out)
    }

    /// The first `rows` rows of the dataset's first data file, fetching at most `cap` bytes.
    pub fn peek(&self, dataset: &str, revision: &str, rows: usize, cap: u64) -> Result<Peek> {
        let sha = self.sha(dataset, revision)?;
        let manifest = self.manifest(dataset, &sha)?;
        let file = manifest
            .files
            .first()
            .cloned()
            .with_context(|| format!("{dataset} 里没有数据文件（Parquet、JSONL、JSON）"))?;
        let url = format!("{}/datasets/{dataset}/resolve/{sha}/{}", self.endpoint, file.path);
        let src = Remote::new(self, &url, file.size, cap);
        let lower = file.path.to_ascii_lowercase();
        let mut columns: Vec<String> = Vec::new();
        let got = if lower.ends_with(".parquet") {
            let (got, names) = src.parquet_rows(rows)?;
            columns = names;
            got
        } else if lower.ends_with(".jsonl") {
            src.jsonl_rows(rows)?
        } else if file.size <= cap {
            let all = src.bytes(0, file.size)?;
            let v: serde_json::Value = serde_json::from_slice(&all).context("不是 JSON")?;
            match v {
                serde_json::Value::Array(a) => a.into_iter().take(rows).collect(),
                other => vec![other],
            }
        } else {
            bail!(
                "{} 是一整个 JSON 文档，要整个读完才能看；它有 {}，超过预览的上限 {}",
                file.path,
                size_text(file.size),
                size_text(cap)
            )
        };
        for r in &got {
            for k in r.as_object().into_iter().flat_map(|o| o.keys()) {
                if !columns.contains(k) {
                    columns.push(k.clone());
                }
            }
        }
        // The rows in all: each Parquet file's footer (the first one's is read already).
        let parquet = |f: &RemoteFile| f.path.to_ascii_lowercase().ends_with(".parquet");
        let mut fetched = 0;
        let rows_total = (manifest.files.len() <= COUNT_FILES && manifest.files.iter().all(parquet))
            .then(|| {
                let mut n = src.parquet_count().ok()?;
                for f in &manifest.files[1..] {
                    let url = format!("{}/datasets/{dataset}/resolve/{sha}/{}", self.endpoint, f.path);
                    let r = Remote::new(self, &url, f.size, cap);
                    let got = r.parquet_count();
                    fetched += r.inner.fetched.load(std::sync::atomic::Ordering::SeqCst);
                    n += got.ok()?;
                }
                Some(n)
            })
            .flatten();
        let fetched = fetched + src.inner.fetched.load(std::sync::atomic::Ordering::SeqCst);
        Ok(Peek { dataset: dataset.to_string(), sha, manifest, file, rows: got, columns, fetched, rows_total })
    }
}

/// A remote file read in windows, each fetched once; the bytes fetched are counted and capped.
#[derive(Clone)]
struct Remote {
    inner: std::sync::Arc<RemoteInner>,
}

struct RemoteInner {
    agent: ureq::Agent,
    token: Option<String>,
    endpoint: String,
    url: String,
    len: u64,
    cap: u64,
    fetched: std::sync::atomic::AtomicU64,
    /// Fetched spans: start → bytes.
    spans: std::sync::Mutex<std::collections::BTreeMap<u64, bytes::Bytes>>,
}

impl Remote {
    fn new(hub: &Hub, url: &str, len: u64, cap: u64) -> Remote {
        Remote {
            inner: std::sync::Arc::new(RemoteInner {
                agent: hub.agent.clone(),
                token: hub.token.clone(),
                endpoint: hub.endpoint.clone(),
                url: url.to_string(),
                len,
                cap,
                fetched: Default::default(),
                spans: Default::default(),
            }),
        }
    }

    /// Bytes `start..end`, from fetched spans or by fetching the windows that hold them.
    fn bytes(&self, start: u64, end: u64) -> Result<bytes::Bytes> {
        let i = &self.inner;
        let end = end.min(i.len);
        if start >= end {
            return Ok(bytes::Bytes::new());
        }
        {
            let spans = i.spans.lock().expect("not poisoned");
            if let Some((s, b)) = spans.range(..=start).next_back()
                && s + b.len() as u64 >= end
            {
                return Ok(b.slice((start - s) as usize..(end - s) as usize));
            }
        }
        let from = start / WINDOW * WINDOW;
        let to = end.div_ceil(WINDOW).saturating_mul(WINDOW).min(i.len);
        let so_far = i.fetched.load(std::sync::atomic::Ordering::SeqCst);
        if so_far + (to - from) > i.cap {
            bail!("预览要读的超过上限 {}（已经读了 {}），停下了", size_text(i.cap), size_text(so_far));
        }
        let hub = Hub { endpoint: i.endpoint.clone(), token: i.token.clone(), agent: i.agent.clone(), stop: None };
        let got = bytes::Bytes::from(hub.range(&i.url, from, to)?);
        i.fetched.fetch_add(to - from, std::sync::atomic::Ordering::SeqCst);
        let out = got.slice((start - from) as usize..(end - from) as usize);
        i.spans.lock().expect("not poisoned").insert(from, got);
        Ok(out)
    }

    /// The footer and the metadata before it, in one request (once).
    fn fetch_tail(&self) -> Result<()> {
        let len = self.inner.len;
        let tail_from = len.saturating_sub(TAIL);
        if self.inner.spans.lock().expect("not poisoned").contains_key(&tail_from) {
            return Ok(());
        }
        let tail = {
            let i = &self.inner;
            let hub = Hub { endpoint: i.endpoint.clone(), token: i.token.clone(), agent: i.agent.clone(), stop: None };
            if len - tail_from > i.cap {
                bail!("预览要读的超过上限 {}", size_text(i.cap));
            }
            hub.range(&i.url, tail_from, len)?
        };
        self.inner.fetched.fetch_add(len - tail_from, std::sync::atomic::Ordering::SeqCst);
        self.inner.spans.lock().expect("not poisoned").insert(tail_from, bytes::Bytes::from(tail));
        Ok(())
    }

    /// The rows a Parquet file says it has (its footer only).
    fn parquet_count(&self) -> Result<u64> {
        use parquet::file::reader::{FileReader, SerializedFileReader};
        self.fetch_tail()?;
        let reader = SerializedFileReader::new(self.clone()).context("读不了这个 Parquet 文件的尾部")?;
        Ok(reader.metadata().file_metadata().num_rows().max(0) as u64)
    }

    /// The first `n` rows, and the columns in the file's order.
    fn parquet_rows(&self, n: usize) -> Result<(Vec<serde_json::Value>, Vec<String>)> {
        use parquet::file::reader::{FileReader, SerializedFileReader};
        self.fetch_tail()?;
        let reader = SerializedFileReader::new(self.clone()).context("读不了这个 Parquet 文件的尾部")?;
        let names =
            reader.metadata().file_metadata().schema().get_fields().iter().map(|f| f.name().to_string()).collect();
        let mut out = Vec::new();
        for row in reader.get_row_iter(None)?.take(n) {
            out.push(row?.to_json_value());
        }
        Ok((out, names))
    }

    fn jsonl_rows(&self, n: usize) -> Result<Vec<serde_json::Value>> {
        let mut text: Vec<u8> = Vec::new();
        let mut at = 0u64;
        loop {
            let lines = text.split(|b| *b == b'\n').filter(|l| l.iter().any(|b| !b.is_ascii_whitespace()));
            let whole = text.iter().filter(|b| **b == b'\n').count() + usize::from(at >= self.inner.len);
            if whole >= n || at >= self.inner.len {
                return lines
                    .take(n.min(whole))
                    .enumerate()
                    .map(|(k, l)| serde_json::from_slice(l).with_context(|| format!("第 {} 行不是 JSON", k + 1)))
                    .collect();
            }
            let next = (at + WINDOW).min(self.inner.len);
            text.extend_from_slice(&self.bytes(at, next)?);
            at = next;
        }
    }
}

impl parquet::file::reader::Length for Remote {
    fn len(&self) -> u64 {
        self.inner.len
    }
}

impl parquet::file::reader::ChunkReader for Remote {
    type T = RemoteRead;

    fn get_read(&self, start: u64) -> parquet::errors::Result<RemoteRead> {
        Ok(RemoteRead { src: self.clone(), at: start })
    }

    fn get_bytes(&self, start: u64, length: usize) -> parquet::errors::Result<bytes::Bytes> {
        self.bytes(start, start + length as u64).map_err(|e| parquet::errors::ParquetError::External(e.into()))
    }
}

/// A reader from an offset on: each read fetches at most one window.
struct RemoteRead {
    src: Remote,
    at: u64,
}

impl Read for RemoteRead {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let end = (self.at + buf.len() as u64).min((self.at / WINDOW + 1) * WINDOW);
        let got = self.src.bytes(self.at, end).map_err(std::io::Error::other)?;
        buf[..got.len()].copy_from_slice(&got);
        self.at += got.len() as u64;
        Ok(got.len())
    }
}
