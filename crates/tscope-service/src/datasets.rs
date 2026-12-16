//! Datasets on this machine (05 M3-1): a file of rows (Parquet, JSONL, or a datasets-server
//! JSON answer) is turned, through its mapping, into one normalised file per trajectory under
//! `<index>/datasets/<name>/`, which the index reads like a session folder. The rows' own file
//! is not changed or copied.
//!
//! ```text
//! <index>/datasets/<name>/dataset.toml     where it came from, which preset, how many rows
//! <index>/datasets/<name>/rows/00000000.jsonl          row 0
//! <index>/datasets/<name>/rows/00000003-1.jsonl        row 3, sample 1 (multi_sample)
//! ```

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::Value;
use tscope_adapters::hf::{self, Mapping};
use tscope_model::Harness;

use crate::sources::Source;

/// Where imported datasets live.
pub fn root(data: &Path) -> PathBuf {
    data.join("datasets")
}

/// The index reads the imported datasets as one more source.
pub fn source(data: &Path) -> Source {
    Source { harness: Harness::Dataset, root: root(data), added: false }
}

/// What the index reads for a datasets folder: one entry per dataset, its `dataset.toml`
/// (re-importing rewrites it); its trajectories all go into one pair of segments.
pub fn files(root: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(root)
        .map(|rd| rd.flatten().map(|e| e.path().join("dataset.toml")).filter(|p| p.is_file()).collect())
        .unwrap_or_default();
    out.sort();
    out
}

/// A dataset's trajectory files (beside its `dataset.toml`), sorted.
pub fn row_files(toml: &Path) -> Vec<PathBuf> {
    let Some(dir) = toml.parent() else { return Vec::new() };
    let mut out: Vec<PathBuf> = fs::read_dir(dir.join("rows"))
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "jsonl")).collect())
        .unwrap_or_default();
    out.sort();
    out
}

/// The file itself, or a folder's Parquet / JSON Lines / JSON files in step order (`9.jsonl`
/// before `10.jsonl`; `completions_00010.parquet` by its number). A prime-rl trace folder
/// (`traces/`, with `stream/` in it) gives its stream's chunks, sealed (`.jsonl.zst`) or not.
pub fn files_in(path: &Path) -> Result<Vec<PathBuf>> {
    if !path.is_dir() {
        return Ok(vec![path.to_path_buf()]);
    }
    let stream = path.join("stream");
    let path = if stream.is_dir() { stream.as_path() } else { path };
    let v = data_files(path)?;
    if v.is_empty() {
        bail!("{} 里没有 Parquet 或 JSON Lines 文件", path.display());
    }
    Ok(v)
}

/// A folder's data files in step order. While prime-rl seals a chunk, its plain file and the
/// compressed twin are both there for a moment: the plain one is read (as prime-rl does).
fn data_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .with_context(|| format!("读不了 {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                    !n.starts_with('.') && [".parquet", ".jsonl", ".json", ".jsonl.zst"].iter().any(|x| n.ends_with(x))
                })
        })
        .collect();
    let number = |p: &PathBuf| -> u64 {
        let n = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let n = n.split('.').next().unwrap_or_default();
        let digits: String =
            n.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
        digits.parse().unwrap_or(u64::MAX)
    };
    v.sort_by(|a, b| number(a).cmp(&number(b)).then(a.cmp(b)));
    let plain: std::collections::HashSet<PathBuf> =
        v.iter().filter(|p| p.extension().is_some_and(|e| e == "jsonl")).cloned().collect();
    v.retain(|p| !(p.extension().is_some_and(|e| e == "zst") && plain.contains(&p.with_extension(""))));
    Ok(v)
}

/// Each row of a file in turn, without holding them all: Parquet and JSON Lines (also
/// zstd-compressed, `.jsonl.zst`) are read a row at a time; a JSON document (a list, or a
/// datasets-server answer) whole.
pub fn for_each_row(path: &Path, f: &mut dyn FnMut(Value) -> Result<()>) -> Result<()> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if name.ends_with(".jsonl.zst") {
        use std::io::BufRead;
        let file = fs::File::open(path).with_context(|| format!("读不了 {}", path.display()))?;
        let reader = std::io::BufReader::new(zstd::Decoder::new(file)?);
        for (i, line) in reader.lines().enumerate() {
            let line = line.with_context(|| format!("{} 解压不了", path.display()))?;
            if line.trim().is_empty() {
                continue;
            }
            f(serde_json::from_str(&line).with_context(|| format!("第 {} 行不是 JSON", i + 1))?)?;
        }
        return Ok(());
    }
    if name.ends_with(".parquet") {
        use parquet::file::reader::{FileReader, SerializedFileReader};
        let reader = SerializedFileReader::new(fs::File::open(path)?)?;
        for row in reader.get_row_iter(None)? {
            f(row?.to_json_value())?;
        }
        return Ok(());
    }
    if name.ends_with(".jsonl") {
        use std::io::BufRead;
        let reader =
            std::io::BufReader::new(fs::File::open(path).with_context(|| format!("读不了 {}", path.display()))?);
        for (i, line) in reader.lines().enumerate() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            f(serde_json::from_str(&line).with_context(|| format!("第 {} 行不是 JSON", i + 1))?)?;
        }
        return Ok(());
    }
    for row in read_rows(path)? {
        f(row)?;
    }
    Ok(())
}

/// The rows of a file: Parquet (each row as JSON), JSON Lines, a JSON list, or a
/// datasets-server answer (`{row}` or `{rows: [{row}]}`).
pub fn read_rows(path: &Path) -> Result<Vec<Value>> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if name.ends_with(".parquet") {
        return parquet_rows(path);
    }
    if name.ends_with(".jsonl.zst") {
        let mut rows = Vec::new();
        for_each_row(path, &mut |r| {
            rows.push(r);
            Ok(())
        })?;
        return Ok(rows);
    }
    let bytes = fs::read(path).with_context(|| format!("读不了 {}", path.display()))?;
    if name.ends_with(".jsonl") {
        return bytes
            .split(|b| *b == b'\n')
            .filter(|l| l.iter().any(|b| !b.is_ascii_whitespace()))
            .enumerate()
            .map(|(i, l)| serde_json::from_slice(l).with_context(|| format!("第 {} 行不是 JSON", i + 1)))
            .collect();
    }
    let v: Value = serde_json::from_slice(&bytes).context("不是 JSON")?;
    Ok(match v {
        Value::Array(rows) => rows,
        Value::Object(ref o) if o.contains_key("rows") => o["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| r.get("row").cloned().unwrap_or_else(|| r.clone()))
            .collect(),
        Value::Object(ref o) if o.contains_key("row") => vec![o["row"].clone()],
        other => vec![other],
    })
}

fn parquet_rows(path: &Path) -> Result<Vec<Value>> {
    use parquet::file::reader::{FileReader, SerializedFileReader};
    let reader = SerializedFileReader::new(fs::File::open(path)?)?;
    let mut out = Vec::new();
    for row in reader.get_row_iter(None)? {
        out.push(row?.to_json_value());
    }
    Ok(out)
}

/// What [`import`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Imported {
    pub name: String,
    pub preset: String,
    pub rows: usize,
    pub trajectories: usize,
    /// Rows that gave no trajectory (an Episode with no trace).
    pub empty: usize,
    pub dir: PathBuf,
}

/// Whether a dataset of this name is imported.
pub fn is_imported(data: &Path, name: &str) -> bool {
    root(data).join(slug(name)).join("dataset.toml").is_file()
}

/// A folder name for a dataset (`org/name` → `org__name`).
pub fn slug(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' })
        .collect::<String>()
        .replace("__", "_")
        .replace('_', "__")
        .trim_matches('_')
        .to_string()
}

/// Turn a file of rows into trajectory files under `<data>/datasets/<name>/`. The preset is the
/// one named, else the one whose columns the first row has. Importing again replaces it.
pub fn import(data: &Path, file: &Path, preset: Option<&str>, name: Option<&str>) -> Result<Imported> {
    import_files(data, &[file.to_path_buf()], preset, name)
}

/// Like [`import`], for a dataset in several files (shards): their rows in file order, counted
/// on from one file to the next.
pub fn import_files(data: &Path, files: &[PathBuf], preset: Option<&str>, name: Option<&str>) -> Result<Imported> {
    import_with(data, files, preset, name, &[])
}

/// Like [`import_files`], with endings (`exit_status` values) that are problems of the
/// environment, added to the mapping's (06 M6-15).
pub fn import_with(
    data: &Path,
    files: &[PathBuf],
    preset: Option<&str>,
    name: Option<&str>,
    infra: &[String],
) -> Result<Imported> {
    let file = files.first().context("没有文件")?;
    let named: Option<Mapping> = match preset {
        Some(p) => Some(
            hf::presets()
                .into_iter()
                .find(|m| m.name == p || m.name.ends_with(&format!("/{p}")))
                .with_context(|| format!("没有叫 {p} 的预设"))?,
        ),
        None => None,
    };
    // Write to a new folder, then swap it in: a stopped import leaves the old one. The folder's
    // name needs the dataset's, which can need the first row's preset: known after it.
    let tmp = root(data).join(format!(".import-{}.new", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(tmp.join("rows"))?;
    let mut mapping: Option<Mapping> = named;
    let mut the_name: Option<String> = name.map(str::to_string);
    let (mut rows, mut n, mut empty) = (0u64, 0usize, 0usize);
    let updates = trace_updates(files)?;
    // task → its samples' files, in sample order (for `sample::siblings`).
    let mut tasks: std::collections::BTreeMap<String, Vec<(u64, String)>> = Default::default();
    for f in files {
        for_each_row(f, &mut |row| {
            if mapping.is_none() {
                mapping = Some(
                    hf::sniff(&row).context("认不出这是哪种数据集：没有一个预设的列都在这些行里，用 --preset 指定")?,
                );
            }
            let m = mapping.as_mut().expect("set above");
            for e in infra {
                if !m.fields.infra.contains(e) {
                    m.fields.infra.push(e.clone());
                }
            }
            let m = &*m;
            let name = the_name.get_or_insert_with(|| m.name.clone()).clone();
            let mut row = row;
            if !updates.is_empty()
                && let Some(traces) = row.get_mut("traces").and_then(Value::as_array_mut)
            {
                for t in traces {
                    if let Some(info) = t.get("id").and_then(Value::as_str).and_then(|id| updates.get(id)) {
                        let old = t.get("info").cloned().unwrap_or(Value::Null);
                        t["info"] = merged(old, info.clone());
                    }
                }
            }
            let made = hf::convert(&row, m, &name, rows);
            if made.is_empty() {
                empty += 1;
            }
            for t in made {
                let file = match t.sample {
                    Some(s) => format!("{rows:08}-{s}.jsonl"),
                    None => format!("{rows:08}.jsonl"),
                };
                let head = &t.records[0];
                if let Some(task) = head.get("task_id").and_then(Value::as_str) {
                    let order = head.get("sample").and_then(Value::as_u64).unwrap_or(rows);
                    tasks.entry(task.to_string()).or_default().push((order, file.clone()));
                }
                fs::write(tmp.join("rows").join(&file), t.to_jsonl())?;
                n += 1;
            }
            rows += 1;
            Ok(())
        })?;
    }
    let (Some(mapping), Some(name)) = (mapping, the_name) else {
        let _ = fs::remove_dir_all(&tmp);
        bail!("{} 里没有行", file.display())
    };
    let index: serde_json::Map<String, Value> = tasks
        .into_iter()
        .map(|(k, mut v)| {
            v.sort();
            (k, Value::from(v.into_iter().map(|x| x.1).collect::<Vec<_>>()))
        })
        .collect();
    fs::write(tmp.join("tasks.json"), serde_json::to_vec(&index)?)?;
    let sources: Vec<String> = files.iter().map(|f| f.display().to_string()).collect();
    let about = format!(
        "# Imported by tscope.\nname = {:?}\npreset = {:?}\nsources = {:?}\nrows = {}\ntrajectories = {}\ninfra = {:?}\n",
        name, mapping.name, sources, rows, n, mapping.fields.infra
    );
    fs::write(tmp.join("dataset.toml"), about)?;
    let dir = root(data).join(slug(&name));
    let _ = fs::remove_dir_all(&dir);
    fs::rename(&tmp, &dir)?;
    Ok(Imported { name, preset: mapping.name, rows: rows as usize, trajectories: n, empty, dir })
}

/// prime-rl's updates to the traces of these stream chunks, by trace id: each producer's
/// `annotations/<producer>.index.jsonl` (the updates' scalars; without it, the producer's own
/// stream `annotations/<producer>/NNNNN.jsonl[.zst]`), folded in write order with the newest
/// winning, as prime-rl's own reader does. Empty when the files are not a trace stream.
fn trace_updates(files: &[PathBuf]) -> Result<std::collections::HashMap<String, Value>> {
    let mut out: std::collections::HashMap<String, Value> = Default::default();
    let mut dirs: Vec<PathBuf> = files
        .iter()
        .filter_map(|f| f.parent().filter(|d| d.file_name().is_some_and(|n| n == "stream"))?.parent())
        .map(|d| d.join("annotations"))
        .filter(|d| d.is_dir())
        .collect();
    dirs.dedup();
    for dir in dirs {
        let mut indexes: Vec<PathBuf> = fs::read_dir(&dir)?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.to_str().is_some_and(|n| n.ends_with(".index.jsonl")))
            .collect();
        // A producer's updates: its index (the scalars), else its stream (same keys).
        let mut producers: Vec<PathBuf> = fs::read_dir(&dir)?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_dir()
                    && !indexes.contains(
                        &dir.join(format!("{}.index.jsonl", p.file_name().unwrap_or_default().to_string_lossy())),
                    )
            })
            .collect();
        indexes.append(&mut producers);
        indexes.sort();
        for source in indexes {
            let files = if source.is_dir() { data_files(&source)? } else { vec![source] };
            for file in files {
                for_each_row(&file, &mut |u| {
                    if let (Some(id), Some(info)) = (u.get("trace_id").and_then(Value::as_str), u.get("info")) {
                        let old = out.remove(id).unwrap_or(Value::Null);
                        out.insert(id.to_string(), merged(old, info.clone()));
                    }
                    Ok(())
                })?;
            }
        }
    }
    Ok(out)
}

/// `new` over `old`, objects merged key by key (prime-rl's `_deep_merge`).
fn merged(old: Value, new: Value) -> Value {
    match (old, new) {
        (Value::Object(mut o), Value::Object(n)) => {
            for (k, v) in n {
                let prev = o.remove(&k).unwrap_or(Value::Null);
                o.insert(k, merged(prev, v));
            }
            Value::Object(o)
        }
        (_, n) => n,
    }
}

/// The file of `hf:<dataset>#<row>[#<sample>]` in the index at `data`.
pub fn locate(data: &Path, locator: &str) -> Option<PathBuf> {
    let rest = locator.strip_prefix("hf:")?;
    let mut parts = rest.rsplitn(3, '#').collect::<Vec<_>>();
    parts.reverse();
    let (name, row, sample) = match parts.as_slice() {
        [name, row] => (*name, row.parse::<u64>().ok()?, None),
        [name, row, sample] => match (row.parse::<u64>(), sample.parse::<u64>()) {
            (Ok(r), Ok(s)) => (*name, r, Some(s)),
            // `#` inside the name: only a row.
            _ => return None,
        },
        _ => return None,
    };
    let file = match sample {
        Some(s) => format!("{row:08}-{s}.jsonl"),
        None => format!("{row:08}.jsonl"),
    };
    let p = root(data).join(slug(name)).join("rows").join(file);
    p.is_file().then_some(p)
}

/// A dataset imported into the index, as its `dataset.toml` says.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct Listed {
    pub name: String,
    pub preset: String,
    pub rows: usize,
    pub trajectories: usize,
}

/// The datasets imported into the index at `data`, by name (cheap: no index is opened).
pub fn listed(data: &Path) -> Vec<Listed> {
    let mut out: Vec<Listed> = fs::read_dir(root(data))
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| fs::read_to_string(e.path().join("dataset.toml")).ok())
                .filter_map(|t| toml::from_str::<Listed>(&t).ok())
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}
