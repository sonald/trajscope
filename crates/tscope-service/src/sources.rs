//! Where sessions come from (01 ING-1, board Home-first): each harness's default folder, and
//! folders you added. Added folders live in `sources.toml` in the config folder, not in the
//! index, so deleting the index keeps them.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use tscope_adapters::{claude_code, codex, pi};
use tscope_model::Harness;

/// One folder to read sessions from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub harness: Harness,
    pub root: PathBuf,
    /// Added by you, rather than a harness's default folder.
    #[serde(default)]
    pub added: bool,
}

impl Source {
    /// How the folder is written on screen: under the home folder as `~/…`.
    pub fn shown_path(&self, home: Option<&Path>) -> String {
        match home.and_then(|h| self.root.strip_prefix(h).ok()) {
            Some(rel) => format!("~/{}", rel.display()),
            None => self.root.display().to_string(),
        }
    }

    /// The session files in the folder (a Claude Code session's subagent files included),
    /// sorted. In a folder you added only files that sniff as this harness count.
    pub fn files(&self) -> Vec<PathBuf> {
        match self.harness {
            Harness::ClaudeCode => {
                let mut out = Vec::new();
                for f in claude_code::discover(&self.root) {
                    if self.added && !claude_code::is_session_file(&f) {
                        continue;
                    }
                    out.extend(claude_code::subagent_files(&f));
                    out.push(f);
                }
                out
            }
            Harness::Codex => codex::discover(&self.root),
            Harness::Pi => pi::discover(&self.root).into_iter().filter(|f| pi::is_session(f)).collect(),
            Harness::Dataset => crate::datasets::files(&self.root),
            Harness::Other => Vec::new(),
        }
    }

    /// The tag the index files this source's files under.
    pub fn tag(&self) -> &'static str {
        tag(self.harness)
    }
}

pub fn tag(h: Harness) -> &'static str {
    match h {
        Harness::ClaudeCode => crate::index::CLAUDE,
        Harness::Codex => crate::index::CODEX,
        Harness::Pi => crate::index::PI,
        Harness::Dataset => crate::index::DATASET,
        Harness::Other => "other",
    }
}

/// The name shown for a harness.
pub fn label(h: Harness) -> &'static str {
    match h {
        Harness::ClaudeCode => "Claude Code",
        Harness::Codex => "Codex",
        Harness::Pi => "pi",
        Harness::Dataset => "数据集",
        Harness::Other => "未识别",
    }
}

/// Each harness's default folder under a home folder.
pub fn defaults(home: &Path) -> Vec<Source> {
    vec![
        Source { harness: Harness::ClaudeCode, root: home.join(".claude/projects"), added: false },
        Source { harness: Harness::Codex, root: home.join(".codex"), added: false },
        Source { harness: Harness::Pi, root: home.join(".pi/agent/sessions"), added: false },
    ]
}

/// Which harness wrote the sessions in a folder: the one most of its files sniff as. `None`
/// when no file does.
pub fn detect(dir: &Path) -> Option<Harness> {
    let counts = [
        (Harness::ClaudeCode, claude_code::discover(dir).iter().filter(|f| claude_code::is_session_file(f)).count()),
        (Harness::Codex, codex::discover(dir).len()),
        (Harness::Pi, pi::discover(dir).iter().filter(|f| pi::is_session(f)).count()),
    ];
    counts.into_iter().filter(|(_, n)| *n > 0).max_by_key(|(_, n)| *n).map(|(h, _)| h)
}

/// The config folder: `$TSCOPE_CONFIG_DIR`, else `$XDG_CONFIG_HOME/trajscope`, else
/// `~/.config/trajscope` (macOS: `~/Library/Application Support/trajscope`).
pub fn config_root() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("TSCOPE_CONFIG_DIR") {
        return Some(PathBuf::from(d));
    }
    if let Some(d) = std::env::var_os("XDG_CONFIG_HOME").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d).join("trajscope"));
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    if cfg!(target_os = "macos") {
        Some(home.join("Library/Application Support/trajscope"))
    } else {
        Some(home.join(".config/trajscope"))
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Config {
    #[serde(default)]
    added: Vec<Source>,
}

/// The defaults under `home`, then the folders added in `config` (a folder at most once).
pub fn load(home: &Path, config: &Path) -> Vec<Source> {
    let mut all = defaults(home);
    for s in read_config(config).added {
        if !all.iter().any(|x| x.root == s.root) {
            all.push(Source { added: true, ..s });
        }
    }
    all
}

fn read_config(config: &Path) -> Config {
    fs::read_to_string(config.join("sources.toml")).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
}

/// 移除 a folder you added (设置 › 来源): it is no longer read. True when it was there.
pub fn remove(config: &Path, root: &Path) -> Result<bool> {
    let mut c = read_config(config);
    let before = c.added.len();
    c.added.retain(|s| s.root != root);
    if c.added.len() == before {
        return Ok(false);
    }
    let tmp = config.join("sources.toml.tmp");
    fs::write(&tmp, toml::to_string(&c)?)?;
    fs::rename(&tmp, config.join("sources.toml"))?;
    Ok(true)
}

/// Add a folder: find which harness wrote it and remember it. Fails when no session in it
/// is recognised. Adding a folder that is already there returns it again.
pub fn add(config: &Path, dir: &Path) -> Result<Source> {
    let dir = fs::canonicalize(dir).with_context(|| format!("找不到 {}", dir.display()))?;
    let Some(harness) = detect(&dir) else {
        bail!("{} 里没有认得的会话文件（Claude Code、Codex、pi）", dir.display());
    };
    add_as(config, &dir, harness)
}

/// Like [`add`], when which harness wrote the folder is known already (a dropped folder,
/// sniffed): the folder is not walked again.
pub fn add_as(config: &Path, dir: &Path, harness: Harness) -> Result<Source> {
    let dir = fs::canonicalize(dir).with_context(|| format!("找不到 {}", dir.display()))?;
    let source = Source { harness, root: dir, added: true };
    let mut c = read_config(config);
    if !c.added.iter().any(|s| s.root == source.root) {
        c.added.push(source.clone());
        fs::create_dir_all(config)?;
        let tmp = config.join("sources.toml.tmp");
        fs::write(&tmp, toml::to_string(&c)?)?;
        fs::rename(&tmp, config.join("sources.toml"))?;
    }
    Ok(source)
}
