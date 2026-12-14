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

/// The trajectory files under a datasets folder, sorted.
pub fn files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(sets) = fs::read_dir(root) else { return out };
    for set in sets.flatten() {
        let Ok(rows) = fs::read_dir(set.path().join("rows")) else { continue };
        out.extend(rows.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "jsonl")));
    }
    out.sort();
    out
}

/// The rows of a file: Parquet (each row as JSON), JSON Lines, a JSON list, or a
/// datasets-server answer (`{row}` or `{rows: [{row}]}`).
pub fn read_rows(path: &Path) -> Result<Vec<Value>> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if name.ends_with(".parquet") {
        return parquet_rows(path);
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
    let mut rows = Vec::new();
    for f in files {
        rows.extend(read_rows(f)?);
    }
    let file = files.first().context("没有文件")?;
    let Some(first) = rows.first() else { bail!("{} 里没有行", file.display()) };
    let mapping: Mapping = match preset {
        Some(p) => hf::presets()
            .into_iter()
            .find(|m| m.name == p || m.name.ends_with(&format!("/{p}")))
            .with_context(|| format!("没有叫 {p} 的预设"))?,
        None => hf::sniff(first).context("认不出这是哪种数据集：没有一个预设的列都在这些行里，用 --preset 指定")?,
    };
    let name = name.map(str::to_string).unwrap_or_else(|| mapping.name.clone());
    let dir = root(data).join(slug(&name));
    let rows_dir = dir.join("rows");
    // Write to a new folder, then swap it in: a stopped import leaves the old one.
    let tmp = root(data).join(format!(".{}.new", slug(&name)));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(tmp.join("rows"))?;
    let mut n = 0;
    for (i, row) in rows.iter().enumerate() {
        for t in hf::convert(row, &mapping, &name, i as u64) {
            let file = match t.sample {
                Some(s) => format!("{i:08}-{s}.jsonl"),
                None => format!("{i:08}.jsonl"),
            };
            fs::write(tmp.join("rows").join(file), t.to_jsonl())?;
            n += 1;
        }
    }
    let sources: Vec<String> = files.iter().map(|f| f.display().to_string()).collect();
    let about = format!(
        "# Imported by tscope.\nname = {:?}\npreset = {:?}\nsources = {:?}\nrows = {}\ntrajectories = {}\n",
        name,
        mapping.name,
        sources,
        rows.len(),
        n
    );
    fs::write(tmp.join("dataset.toml"), about)?;
    let _ = fs::remove_dir_all(&dir);
    fs::rename(&tmp, &dir)?;
    debug_assert!(rows_dir.is_dir());
    Ok(Imported { name, preset: mapping.name, rows: rows.len(), trajectories: n, dir })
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
