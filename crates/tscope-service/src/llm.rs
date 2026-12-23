//! The LLM features' side in the service (05 M5-5, M5-6): a trajectory written out for the
//! model, the settings, where the key is kept, and asking about one trajectory. The model
//! calls, the manifest and the cache are `tscope_analysis::llm`.
//!
//! Off until the person turns it on (01 LLM-3): with no `llm.toml` in the config folder, or
//! with it off, [`Settings::configured`] is false and the front ends show none of it. The key
//! is read only when something is sent.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use tscope_analysis::llm::{self, Answer, Cache, Http, Job, Kind, Piece, Plan, Provider};
use tscope_model::{EventKind, Trajectory, TurnOrigin};

use crate::reader::{Numbering, numbering};

/// Every event the model may need, in order, each starting with `[#seq]`; tool inputs and
/// outputs in full, read back from the file the way the step detail reads them, without its
/// head-and-tail cut (01 LLM-3: nothing is cut).
pub fn pieces(t: &Trajectory) -> Vec<Piece> {
    let mut outputs: std::collections::HashMap<u32, String> = std::collections::HashMap::new();
    let numbers = numbering(t, crate::is_subagent_path(Path::new(&t.path)), &mut Numbering::default());
    let mut out = Vec::new();
    let (mut turn_at, mut round, mut group) = (u32::MAX, 0u32, None);
    for (i, e) in t.events.iter().enumerate() {
        let turn = numbers.get(i).map_or(0, |n| n.0);
        if turn != turn_at {
            (turn_at, round, group) = (turn, 0, None);
        }
        // A new model call starts a new round; results stay with the call they answer.
        if e.call_group.is_some() && e.call_group != group {
            if group.is_some() {
                round += 1;
            }
            group = e.call_group;
        }
        let s = e.seq;
        let text = match &e.kind {
            EventKind::Prompt { origin: TurnOrigin::Human, text } => format!("[#{s}] 用户：{text}"),
            EventKind::Prompt { origin: TurnOrigin::System, text } => format!("[#{s}] 系统消息：{text}"),
            EventKind::Interrupt => format!("[#{s}] （用户打断了）"),
            EventKind::AgentText { text } => format!("[#{s}] 智能体：{text}"),
            EventKind::Thinking { text, .. } if !text.trim().is_empty() => format!("[#{s}] 智能体思考：{text}"),
            EventKind::ToolCall(c) => {
                let d = crate::detail::step_detail(t, s, 0).ok();
                if let Some(d) = &d {
                    outputs.insert(s, d.output_text.clone());
                }
                let input = d
                    .map(|d| d.input)
                    .filter(|x| !x.is_empty())
                    .or_else(|| c.command.clone())
                    .or_else(|| c.path.clone())
                    .unwrap_or_default();
                format!("[#{s}] 调用 {}：{input}", c.name)
            }
            EventKind::ToolResult { call_seq } => {
                let call = t.event(*call_seq).and_then(|c| match &c.kind {
                    EventKind::ToolCall(c) => c.result.as_ref(),
                    _ => None,
                });
                let mut how = Vec::new();
                if call.is_some_and(|r| r.is_error) {
                    how.push("出错".to_string());
                }
                if let Some(code) = call.and_then(|r| r.exit_code) {
                    how.push(format!("退出码 {code}"));
                }
                let how = if how.is_empty() { String::new() } else { format!("，{}", how.join("，")) };
                let output = outputs.get(call_seq).cloned().unwrap_or_default();
                format!("[#{s}] #{call_seq} 的结果{how}：{output}")
            }
            EventKind::Compaction { .. } => format!("[#{s}] （上下文在这里被压缩）"),
            EventKind::Away { text } => format!("[#{s}] 离开摘要（harness 写的）：{text}"),
            EventKind::Branch { summary, .. } => {
                format!("[#{s}] （回到较早的位置继续）{}", summary.clone().unwrap_or_default())
            }
            EventKind::LocalCommand { text } => format!("[#{s}] 命令：{text}"),
            _ => continue,
        };
        out.push(Piece { turn, round, seq: s, text });
    }
    out
}

/// `llm.toml` in the config folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub enabled: bool,
    pub provider: Provider,
    /// A key was put in the keychain for this service (written by `tscope llm key`; the key
    /// itself is never here). Lets the front ends decide what to show without opening the
    /// keychain.
    #[serde(default)]
    pub key_set: bool,
    /// 设置 › 发送: "第一次在一个项目里用时，先给我看发什么、多少钱".
    #[serde(default = "yes")]
    pub confirm_first: bool,
    /// Projects and datasets where "这个项目以后不用再问" was ticked.
    #[serde(default)]
    pub confirmed: Vec<String>,
    /// When each of them was ticked (设置 › 发送: "12月9日 说了不用再问").
    #[serde(default)]
    pub confirmed_at: std::collections::BTreeMap<String, i64>,
    /// The key names ([`Settings::key_name`]) a key was kept under, so going back to a
    /// service or address finds its key again.
    #[serde(default)]
    pub keys: Vec<String>,
    /// The last settings of the other kind of service, so switching back restores them.
    #[serde(default)]
    pub others: Vec<Provider>,
}

fn yes() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: false,
            provider: Provider::anthropic(llm::DEFAULT_MODEL),
            key_set: false,
            confirm_first: true,
            confirmed: Vec::new(),
            confirmed_at: Default::default(),
            keys: Vec::new(),
            others: Vec::new(),
        }
    }
}

impl Settings {
    pub fn path(config: &Path) -> PathBuf {
        config.join("llm.toml")
    }

    /// The saved settings, or the defaults (off).
    pub fn load(config: &Path) -> Result<Settings> {
        match std::fs::read_to_string(Settings::path(config)) {
            Ok(text) => toml::from_str(&text).context("llm.toml 看不懂"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, config: &Path) -> Result<()> {
        std::fs::create_dir_all(config)?;
        std::fs::write(Settings::path(config), toml::to_string_pretty(self)?)?;
        Ok(())
    }

    /// On, with a key: the front ends show the LLM features. Without it they show none of
    /// them (05 M5-6). Does not open the keychain.
    pub fn ready(&self) -> bool {
        self.enabled && (self.key_set || std::env::var("TSCOPE_LLM_KEY").is_ok_and(|k| !k.is_empty()))
    }

    pub fn configured(config: &Path) -> bool {
        Settings::load(config).is_ok_and(|s| s.ready())
    }

    /// Whether this send needs the person to look at the manifest first.
    pub fn must_confirm(&self, place: &str) -> bool {
        self.confirm_first && !self.confirmed.iter().any(|c| c == place)
    }

    /// "这个项目以后不用再问" in `place`, remembered with when it was said.
    pub fn confirm(&mut self, place: &str) {
        if !self.confirmed.iter().any(|c| c == place) {
            self.confirmed.push(place.to_string());
        }
        self.confirmed_at.insert(place.to_string(), crate::home::now_ms());
    }

    /// 恢复 (设置 › 发送): show the send box in `place` again.
    pub fn unconfirm(&mut self, place: &str) {
        self.confirmed.retain(|c| c != place);
        self.confirmed_at.remove(place);
    }

    /// The name the key is kept under: one per kind of service and address, so a key given
    /// for one address is never sent to another.
    pub fn key_name(&self) -> String {
        match self.provider.kind {
            Kind::Anthropic if self.provider.base_url == llm::ANTHROPIC_URL => "anthropic".into(),
            Kind::Anthropic => format!("anthropic:{}", self.provider.base_url),
            Kind::OpenAi => format!("openai:{}", self.provider.base_url),
        }
    }

    /// Send to another service or address from now on. The key and the projects ticked
    /// "以后不用再问" were for the old one: a key is needed again, and the send box shows
    /// again everywhere. True when the address changed.
    pub fn set_provider(&mut self, p: Provider) -> bool {
        let moved = p.kind != self.provider.kind || p.base_url != self.provider.base_url;
        if self.key_set && !self.keys.contains(&self.key_name()) {
            self.keys.push(self.key_name());
        }
        self.provider = p;
        if moved {
            self.key_set = self.keys.contains(&self.key_name());
            self.confirmed.clear();
            self.confirmed_at.clear();
        }
        moved
    }

    /// 服务: Anthropic (its own address, the default model) or an OpenAI-compatible one (an
    /// address to fill in).
    pub fn use_kind(&mut self, kind: Kind) {
        if kind == self.provider.kind {
            return;
        }
        let back = match self.others.iter().position(|p| p.kind == kind) {
            Some(i) => self.others.remove(i),
            None => match kind {
                Kind::Anthropic => Provider::anthropic(llm::DEFAULT_MODEL),
                Kind::OpenAi => Provider::openai(OPENAI_URL, "", 128_000),
            },
        };
        self.others.push(self.provider.clone());
        self.set_provider(back);
    }

    /// 地址.
    pub fn use_url(&mut self, url: &str) {
        let url = url.trim().trim_end_matches('/');
        if url.is_empty() || url == self.provider.base_url {
            return;
        }
        let mut p = self.provider.clone();
        p.base_url = url.to_string();
        // Fallbacks are a parameter of the Claude API itself, not of a proxy.
        p.fallbacks = p.kind == Kind::Anthropic && url == llm::ANTHROPIC_URL && Provider::anthropic(&p.model).fallbacks;
        self.set_provider(p);
    }

    /// 默认模型. For Anthropic the known prices come with it.
    pub fn use_model(&mut self, model: &str) {
        let model = model.trim();
        if model.is_empty() {
            return;
        }
        let p = &mut self.provider;
        match p.kind {
            Kind::Anthropic => {
                let mut n = Provider::anthropic(model);
                n.base_url = p.base_url.clone();
                n.fallbacks &= n.base_url == llm::ANTHROPIC_URL;
                *p = n;
            }
            Kind::OpenAi => p.model = model.to_string(),
        }
    }

    /// The next of [`ANTHROPIC_MODELS`] (a terminal has no menu).
    pub fn next_model(&mut self) {
        if self.provider.kind != Kind::Anthropic {
            return;
        }
        let i = ANTHROPIC_MODELS.iter().position(|m| *m == self.provider.model).map_or(0, |i| i + 1);
        self.use_model(ANTHROPIC_MODELS[i % ANTHROPIC_MODELS.len()]);
    }

    /// Keep `key` for this service (the keychain, or what `keys` is), and say so here.
    pub fn set_key(&mut self, keys: &dyn Keys, key: &str) -> Result<()> {
        let key = key.trim();
        anyhow::ensure!(!key.is_empty(), "key 是空的");
        keys.set(&self.key_name(), key)?;
        self.key_set = true;
        if !self.keys.contains(&self.key_name()) {
            self.keys.push(self.key_name());
        }
        Ok(())
    }

    /// The key of this service was deleted.
    pub fn forget_key(&mut self) {
        self.key_set = false;
        let name = self.key_name();
        self.keys.retain(|k| *k != name);
    }
}

/// The settings a keyboard can change, in order (the settings page's rows, 05 M5-6).
pub const SETTING_ROWS: [&str; 4] = ["LLM 功能", "服务", "默认模型", "发送前先给我看"];

/// Change the setting on row `row` of [`SETTING_ROWS`] and save: on/off, the other service,
/// the next model, the send box on/off.
pub fn toggle_setting(config: &Path, row: usize) -> Result<()> {
    let mut s = Settings::load(config)?;
    match row {
        0 => s.enabled = !s.enabled,
        1 => s.use_kind(match s.provider.kind {
            Kind::Anthropic => Kind::OpenAi,
            Kind::OpenAi => Kind::Anthropic,
        }),
        2 => s.next_model(),
        3 => s.confirm_first = !s.confirm_first,
        _ => return Ok(()),
    }
    s.save(config)
}

/// The Anthropic models offered in 设置 › 模型.
pub const ANTHROPIC_MODELS: &[&str] = &["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5", "claude-fable-5-2"];

/// Where an OpenAI-compatible service usually listens on this machine (a starting value).
pub const OPENAI_URL: &str = "http://localhost:8000/v1";

/// 设置 › 模型 and 发送 as drawn.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SettingsVm {
    pub enabled: bool,
    /// "anthropic" or "openai".
    pub kind: Kind,
    pub base_url: String,
    pub model: String,
    /// Models to pick from (Anthropic); empty when the model is typed (OpenAI compatible).
    pub models: Vec<String>,
    /// "存在系统钥匙串里" / "用环境变量 TSCOPE_LLM_KEY" / "还没有".
    pub key: String,
    pub key_set: bool,
    pub confirm_first: bool,
    /// Projects ticked "以后不用再问".
    pub confirmed: usize,
    /// The features show in the reader.
    pub ready: bool,
}

pub fn settings_vm(s: &Settings) -> SettingsVm {
    let env = std::env::var("TSCOPE_LLM_KEY").is_ok_and(|k| !k.is_empty());
    SettingsVm {
        enabled: s.enabled,
        kind: s.provider.kind,
        base_url: s.provider.base_url.clone(),
        model: s.provider.model.clone(),
        models: match s.provider.kind {
            Kind::Anthropic => ANTHROPIC_MODELS.iter().map(|m| m.to_string()).collect(),
            Kind::OpenAi => Vec::new(),
        },
        key: if env {
            "用环境变量 TSCOPE_LLM_KEY".into()
        } else if s.key_set {
            "存在系统钥匙串里".into()
        } else {
            "还没有".into()
        },
        key_set: s.key_set,
        confirm_first: s.confirm_first,
        confirmed: s.confirmed.len(),
        ready: s.ready(),
    }
}

/// 测试连接: "连接正常 · claude-opus-5-5", or what went wrong (never the key).
pub fn test_connection(s: &Settings, keys: &dyn Keys, http: &dyn Http) -> std::result::Result<String, String> {
    let key = key(s, keys).map_err(|e| format!("{e:#}"))?;
    llm::ping(http, &s.provider, &key).map(|m| format!("连接正常 · {m}")).map_err(|e| format!("连不上：{e:#}"))
}

/// Where keys are kept.
pub trait Keys {
    fn get(&self, name: &str) -> Result<Option<String>>;
    fn set(&self, name: &str, key: &str) -> Result<()>;
    fn delete(&self, name: &str) -> Result<()>;
}

/// The system keychain (macOS Keychain, Windows Credential Manager, Secret Service).
#[cfg(feature = "keyring")]
pub struct SystemKeys;

#[cfg(feature = "keyring")]
impl Keys for SystemKeys {
    fn get(&self, name: &str) -> Result<Option<String>> {
        match keyring::Entry::new("trajscope", name)?.get_password() {
            Ok(k) => Ok(Some(k)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(anyhow::anyhow!("系统钥匙串打不开：{e}")),
        }
    }
    fn set(&self, name: &str, key: &str) -> Result<()> {
        keyring::Entry::new("trajscope", name)?.set_password(key).context("存不进系统钥匙串")
    }
    fn delete(&self, name: &str) -> Result<()> {
        match keyring::Entry::new("trajscope", name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(anyhow::anyhow!("系统钥匙串打不开：{e}")),
        }
    }
}

/// Keys held in memory (tests, and `TSCOPE_LLM_KEY` for scripts).
#[derive(Default)]
pub struct MemoryKeys(pub std::sync::Mutex<std::collections::HashMap<String, String>>);

impl Keys for MemoryKeys {
    fn get(&self, name: &str) -> Result<Option<String>> {
        Ok(self.0.lock().unwrap().get(name).cloned())
    }
    fn set(&self, name: &str, key: &str) -> Result<()> {
        self.0.lock().unwrap().insert(name.into(), key.into());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<()> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}

/// The key for these settings: `TSCOPE_LLM_KEY` when set, else from `keys`.
pub fn key(settings: &Settings, keys: &dyn Keys) -> Result<String> {
    if let Ok(k) = std::env::var("TSCOPE_LLM_KEY")
        && !k.is_empty()
    {
        return Ok(k);
    }
    keys.get(&settings.key_name())?.context("还没有填 API key（tscope llm key）")
}

/// The project or dataset a trajectory belongs to, for "这个项目以后不用再问".
pub fn place_of(t: &Trajectory) -> String {
    match &t.eval {
        Some(e) => format!("dataset:{}", e.dataset),
        None => t.cwd.clone().unwrap_or_default(),
    }
}

/// Where answers are cached: beside the labels in the index folder, not in the catalog (an
/// index rebuild keeps them).
pub fn cache_path(data: &Path) -> PathBuf {
    data.join("llm-cache.ndjson")
}

/// The prompt of "问这条会话" (05 M5-6); its version is part of the cache key.
pub fn ask_job(question: &str) -> Job {
    Job {
        prompt_version: "ask-1".into(),
        system: "你帮人读懂一条编程智能体的工作记录。回答要具体，指出事件序号；记录里没有的不要猜。".into(),
        question: question.into(),
    }
}

/// What asking `question` about `t` would send (nothing is sent).
pub fn plan(settings: &Settings, t: &Trajectory, question: &str) -> Plan {
    llm::plan(&settings.provider, &ask_job(question), &pieces(t))
}

/// Ask about `t`. The caller has shown the manifest when [`Settings::must_confirm`] said so.
pub fn ask(
    http: &dyn Http,
    settings: &Settings,
    keys: &dyn Keys,
    data: &Path,
    t: &Trajectory,
    question: &str,
    now: i64,
) -> Result<Answer> {
    if !settings.enabled {
        bail!("LLM 功能没有打开（tscope llm on）");
    }
    let key = key(settings, keys)?;
    let mut cache = Cache::open(&cache_path(data))?;
    let a = llm::ask(http, &settings.provider, &key, &mut cache, &ask_job(question), &pieces(t), now)?;
    if !a.cached {
        crate::spend::record(data, crate::spend::Feature::Ask, a.usage.input, a.usage.output, a.cost, now);
    }
    Ok(a)
}

/// An answer for the terminal: each claim with its steps, "没有依据" when it has none.
pub fn dump(a: &Answer) -> String {
    let mut out = format!("模型写的 · {}{}\n", a.model, if a.cached { "（缓存）" } else { "" });
    for c in &a.claims {
        let at = if c.seqs.is_empty() {
            "没有依据".to_string()
        } else {
            c.seqs.iter().map(|s| format!("#{s}")).collect::<Vec<_>>().join(" ")
        };
        out += &format!("- {}  [{at}]\n", c.text);
    }
    let cost = a.cost.map_or("价格未知".into(), |c| format!("${c:.4}"));
    out += &format!("{} 输入 + {} 输出 token，{cost}\n", a.usage.input, a.usage.output);
    out
}
