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
}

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
        Hub { endpoint: endpoint.trim_end_matches('/').to_string(), token, agent: config.into() }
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
pub fn get(
    data: &Path,
    hub: &Hub,
    dataset: &str,
    revision: &str,
    preset: Option<&str>,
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
        Some(crate::datasets::import_files(data, &local_files(data, &m), preset, Some(dataset))?)
    };
    Ok(Got::Ready { files: m.files.len(), bytes: m.bytes(), downloaded: missing, offline, imported })
}
