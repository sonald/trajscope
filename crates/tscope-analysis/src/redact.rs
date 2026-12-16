//! Redaction before anything leaves the machine as a file (05 M6-1, 01 X-3, 02 §10.1).
//!
//! Applied on export only (2026-12-16): what is sent to an LLM or given out over MCP is not
//! redacted. One [`Redactor`] goes over everything one export writes, so the same value gets
//! the same placeholder everywhere in it; the list of changes it keeps is what the preview shows,
//! and skipping one (by its id) skips that value everywhere.
//!
//! It works on strings, never on raw bytes: callers hand in decoded strings, or whole JSON values
//! ([`Redactor::json`] goes over object keys too). Structure, numbers and the order of things are
//! never touched, so step numbers stay what they were.
//!
//! What it finds (rules version [`VERSION`]):
//! - keys and tokens by their known shapes (Anthropic, OpenAI, GitHub, AWS, Hugging Face, Slack,
//!   Google, Stripe), private key blocks, JWTs;
//! - secrets by where they are: a password in a URL, a `token=` style URL parameter, a value
//!   after `Bearer`, and a value given to a name like `API_KEY`, `password` or `secret` (in
//!   `NAME=value`, `name: value` or a JSON key), if it looks random enough (entropy);
//! - the user's name in home paths (`/home/<name>/`, `/Users/<name>/`, `C:\Users\<name>\`) and in
//!   Claude Code's project folder names (`-home-<name>-…`);
//! - email addresses;
//! - account ids under the keys Claude Code uses for them (`userID`, `accountUuid`, …).
//!
//! Not found: people's names in prose, company names, internal host names, IP addresses, and
//! secrets with no known shape that are not given to a telling name. Say so where it is offered.
//!
//! Nothing here prints a value: what it shows of one is [`masked`].

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use sha2::{Digest, Sha256};

/// The rules' version: written next to every export, and part of every change's id.
pub const VERSION: u32 = 1;

/// What the rules do not find: said wherever redaction is offered.
pub const NOT_COVERED: &str = "不会找出：正文里的人名（在 home 路径里出现过的、单独成词的用户名除外）、公司名、内部主机名和 IP 地址；没有固定格式、又没写在“密钥”“密码”一类名字后面的密钥；写在这类名字后面、但不带数字或不到 8 个字符的密码（如 correct-horse-staple、abc123）。";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Keys, tokens, passwords.
    Secret,
    /// A user name (in a path).
    User,
    Email,
    /// An account or organisation id.
    Account,
}

impl Kind {
    pub fn text(self) -> &'static str {
        match self {
            Kind::Secret => "密钥",
            Kind::User => "用户名",
            Kind::Email => "邮箱",
            Kind::Account => "账号 id",
        }
    }
}

/// One rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Rule {
    pub id: &'static str,
    pub kind: Kind,
    /// What it finds, in a few words.
    pub name: &'static str,
}

const fn rule(id: &'static str, kind: Kind, name: &'static str) -> Rule {
    Rule { id, kind, name }
}

/// Every rule, in the order they win when two find the same place.
pub const RULES: &[Rule] = &[
    rule("private_key", Kind::Secret, "私钥"),
    rule("anthropic_key", Kind::Secret, "Anthropic 密钥"),
    rule("openai_key", Kind::Secret, "OpenAI 密钥"),
    rule("github_token", Kind::Secret, "GitHub token"),
    rule("aws_access_key", Kind::Secret, "AWS 访问密钥"),
    rule("hf_token", Kind::Secret, "Hugging Face token"),
    rule("slack_token", Kind::Secret, "Slack token"),
    rule("google_api_key", Kind::Secret, "Google API 密钥"),
    rule("stripe_key", Kind::Secret, "Stripe 密钥"),
    rule("jwt", Kind::Secret, "JWT"),
    rule("url_password", Kind::Secret, "网址里的密码"),
    rule("url_token", Kind::Secret, "网址参数里的 token"),
    rule("bearer", Kind::Secret, "Bearer token"),
    rule("named_secret", Kind::Secret, "给了密钥名字的值"),
    rule("account_id", Kind::Account, "账号 id"),
    rule("home_user", Kind::User, "路径里的用户名"),
    rule("email", Kind::Email, "邮箱"),
    // Last: where it overlaps anything else (an address, a host), the other wins.
    rule("user_word", Kind::User, "正文里的已知用户名"),
];

fn rule_of(id: &str) -> Rule {
    *RULES.iter().find(|r| r.id == id).expect("a known rule")
}

/// Shapes: (rule, pattern, the group that is the secret — 0 for all of it).
static SHAPES: LazyLock<Vec<(&'static str, Regex, usize)>> = LazyLock::new(|| {
    let r = |id, p: &str, g| (id, Regex::new(p).unwrap(), g);
    vec![
        r("private_key", r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----(?s:.*?)(?:-----END [A-Z0-9 ]*PRIVATE KEY-----|\z)", 0),
        r("anthropic_key", r"\bsk-ant-[A-Za-z0-9_-]{20,}", 0),
        r("openai_key", r"\bsk-(?:proj-|svcacct-|admin-)?[A-Za-z0-9_-]{20,}", 0),
        r("github_token", r"\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{22,})", 0),
        r("aws_access_key", r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b", 0),
        r("hf_token", r"\bhf_[A-Za-z0-9]{30,}\b", 0),
        r("slack_token", r"\bxox[abposr]-[A-Za-z0-9-]{10,}", 0),
        r("google_api_key", r"\bAIza[0-9A-Za-z_-]{35}", 0),
        r("stripe_key", r"\b(?:sk|rk)_(?:live|test)_[0-9A-Za-z]{16,}", 0),
        r("jwt", r"\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}", 0),
        r("url_password", r"\b[a-zA-Z][a-zA-Z0-9+.-]*://[^/\s:@]+:([^/\s@]+)@", 1),
        r(
            "url_token",
            r"(?i)[?&](?:token|access_token|refresh_token|id_token|api_key|apikey|key|secret|client_secret|password|auth)=([^&\s#]+)",
            1,
        ),
        r("bearer", r"(?i)\bbearer\s+([A-Za-z0-9._~+/=-]{16,})", 1),
        // NAME=value, NAME: value, "name": "value" — the value, if the name says secret.
        r(
            "named_secret",
            r#"(?i)\b[A-Za-z0-9_.-]*(?:api[_-]?key|secret|passw(?:or)?d|passwd|access[_-]?token|auth[_-]?token|refresh[_-]?token|private[_-]?key|client[_-]?secret|credentials?)[A-Za-z0-9_]*["']?\s*[:=]\s*["']?([^\s"'`,;}{)(]{8,})"#,
            1,
        ),
        r("home_user", r"(?:/home/|/Users/|[A-Za-z]:\\Users\\)([A-Za-z0-9._-]+)", 1),
        // Claude Code's project folder names: the working folder with / turned into -.
        r("home_user", r#"(?:^|[/\s"'=])-(?:home|Users)-([A-Za-z0-9_.]+)-"#, 1),
        r("email", r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}\b", 0),
    ]
});

/// JSON keys whose string value is a secret, whatever it looks like (if random enough).
static SECRET_KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:.*(?:api[_-]?key|secret|secret[_-]?(?:access[_-]?)?key|passw(?:or)?d|passwd|private[_-]?key|credentials?)|(?:access|auth|refresh|id|session|bearer)[_-]?token|token|apikey)$").unwrap()
});

/// JSON keys whose value is an account id.
static ACCOUNT_KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:user_?id|account_?uuid|account_?id|organization_?uuid|organization_?id|org_?id|email_?address)$",
    )
    .unwrap()
});

/// Home folder names that are not a person.
const NOT_USERS: &[&str] =
    &["user", "users", "runner", "root", "ubuntu", "admin", "shared", "public", "guest", "build"];

/// `user1`, `user2`…: what this module writes for a user name.
fn is_placeholder_user(v: &str) -> bool {
    v.strip_prefix("user").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// Endings that make `a@b.<ending>` a file name, a unit or a call, not an address.
const NOT_TLDS: &[&str] = &[
    "md", "json", "jsonl", "txt", "toml", "yaml", "yml", "lock", "log", "csv", "html", "css", "js", "mjs", "ts", "tsx",
    "jsx", "rs", "py", "go", "rb", "java", "kt", "swift", "sh", "png", "jpg", "jpeg", "gif", "svg", "webp", "pdf",
    "zip", "gz", "service", "socket", "timer", "target", "mount", "path", "slice", "scope", "device", "jit", "dde",
    "get", "post", "put", "patch", "delete", "rst", "ipynb", "parquet", "db", "sqlite", "wasm", "so", "dylib", "dll",
    "exe",
];

/// Email domains that are not anyone's.
fn is_example_email(s: &str) -> bool {
    let domain = s.rsplit('@').next().unwrap_or("").to_ascii_lowercase();
    let local = s.split('@').next().unwrap_or("");
    local.eq_ignore_ascii_case("git")
        || local.eq_ignore_ascii_case("noreply")
        || local.eq_ignore_ascii_case("no-reply")
        || ["example.com", "example.org", "example.net", "example", "invalid", "test", "localhost", "local"]
            .iter()
            .any(|d| domain == *d || domain.ends_with(&format!(".{d}")))
        || NOT_TLDS.contains(&domain.rsplit('.').next().unwrap_or(""))
}

/// Shannon entropy in bits per character.
pub fn entropy(s: &str) -> f64 {
    let mut counts: HashMap<char, usize> = HashMap::new();
    let mut n = 0usize;
    for c in s.chars() {
        *counts.entry(c).or_default() += 1;
        n += 1;
    }
    if n == 0 {
        return 0.0;
    }
    counts.values().map(|&k| k as f64 / n as f64).map(|p| -p * p.log2()).sum()
}

/// A value given to a secret-ish name that is a real value, not a placeholder or a word.
fn looks_secret(v: &str) -> bool {
    let v = v.trim();
    if v.len() < 8 || v.starts_with("[REDACTED_") {
        return false;
    }
    let lower = v.to_ascii_lowercase();
    let placeholder = v.starts_with('<')
        || v.starts_with("${")
        || v.starts_with('$')
        || v.starts_with('%')
        || v.starts_with("{{")
        || v.chars().all(|c| c == '*' || c == 'x' || c == 'X' || c == '.' || c == '•')
        || [
            "your",
            "example",
            "changeme",
            "placeholder",
            "redacted",
            "dummy",
            "process.env",
            "os.environ",
            "getenv",
            "none",
            "null",
            "undefined",
            "true",
            "false",
        ]
        .iter()
        .any(|w| lower.starts_with(w));
    if placeholder {
        return false;
    }
    // A word, a path or a call is not a secret: it needs some digits or mixed case, and enough
    // randomness.
    let classes = [
        v.chars().any(|c| c.is_ascii_lowercase()),
        v.chars().any(|c| c.is_ascii_uppercase()),
        v.chars().any(|c| c.is_ascii_digit()),
        v.chars().any(|c| !c.is_ascii_alphanumeric()),
    ]
    .iter()
    .filter(|b| **b)
    .count();
    let has_digit = v.chars().any(|c| c.is_ascii_digit());
    // A path is not a secret; base64 with a / in it may be.
    let path = v.starts_with('/') || v.starts_with("./") || v.starts_with('~') || v.contains("://");
    classes >= 2 && has_digit && entropy(v) >= 3.0 && !path && !v.contains("()")
}

/// A JSON key as it may be shown: a key can be a file path or a value, so only names that look
/// like identifiers are shown.
pub fn shown_field(f: &str) -> &str {
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_.-]{0,40}$").unwrap());
    if NAME.is_match(f) { f } else { "（键）" }
}

/// What may be shown of a value: its first characters, then how long it was.
pub fn masked(v: &str) -> String {
    let n = v.chars().count();
    let shown = if n >= 16 {
        4
    } else if n >= 8 {
        2
    } else {
        1
    };
    let head: String = v.chars().take(shown).collect();
    format!("{head}…（{n} 个字符）")
}

/// One value found, and what it becomes.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    /// Stable for this value and rule (and rules version): skip it with this.
    pub id: String,
    pub rule: &'static str,
    pub kind: Kind,
    /// The rule's few words.
    pub name: &'static str,
    /// What may be shown of the value.
    pub masked: String,
    pub placeholder: String,
    /// How many times it was found.
    pub count: usize,
    /// Where it was found first (as the caller named the place).
    pub first_at: String,
    /// The JSON key it was under the first time, if any (a name, never a value).
    pub field: Option<String>,
    pub skipped: bool,
}

/// A place a rule found in one string.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    rule: &'static str,
    start: usize,
    end: usize,
    /// The value to note instead of the text found (a known user name, as first seen).
    canon: Option<String>,
}

/// Goes over everything one export writes; see the module.
#[derive(Default)]
pub struct Redactor {
    skip: HashSet<String>,
    /// Change ids in the order first found.
    order: Vec<String>,
    changes: HashMap<String, Change>,
    /// Per placeholder prefix, how many there are so far.
    counters: HashMap<&'static str, usize>,
    /// User names found in home paths, with their placeholders: also replaced in Claude Code's
    /// project folder names.
    users: Vec<(String, String)>,
    /// The key of the JSON value being gone over.
    field: Option<String>,
}

fn id_of(rule: &str, value: &str) -> String {
    let mut h = Sha256::new();
    h.update(format!("v{VERSION}\0{rule}\0{value}").as_bytes());
    h.finalize().iter().take(6).map(|b| format!("{b:02x}")).collect()
}

impl Redactor {
    /// `skip`: ids of changes not to make (from a preview).
    pub fn new(skip: impl IntoIterator<Item = String>) -> Self {
        Redactor { skip: skip.into_iter().collect(), ..Redactor::default() }
    }

    /// Everything found so far, in the order first found.
    pub fn changes(&self) -> Vec<Change> {
        self.order.iter().map(|id| &self.changes[id]).filter(|c| c.count > 0).cloned().collect()
    }

    /// The placeholder for this value (the same each time), and whether it is skipped.
    fn note(&mut self, rule: &'static str, value: &str, at: &str) -> Option<String> {
        let id = id_of(rule, value);
        if let Some(c) = self.changes.get_mut(&id) {
            c.count += 1;
            return (!c.skipped).then(|| c.placeholder.clone());
        }
        let r = rule_of(rule);
        // A known user name met as a word: the placeholder its home path got.
        let known = if rule == "user_word" {
            self.users.iter().find(|(u, _)| u == value).map(|(_, p)| p.clone())
        } else {
            None
        };
        let prefix = match r.kind {
            Kind::User => "user",
            Kind::Email => "EMAIL",
            Kind::Account => "ACCOUNT",
            Kind::Secret => "SECRET",
        };
        let mut n = 0;
        if known.is_none() {
            let k = self.counters.entry(prefix).or_default();
            *k += 1;
            n = *k;
        }
        let placeholder = match r.kind {
            _ if known.is_some() => known.clone().unwrap_or_default(),
            // Keeps a path a path: /home/user1/…
            Kind::User => format!("user{n}"),
            _ => format!(
                "[REDACTED_{}_{n}]",
                if r.kind == Kind::Secret { rule.to_ascii_uppercase() } else { prefix.into() }
            ),
        };
        if r.kind == Kind::User && known.is_none() {
            self.users.push((value.to_string(), placeholder.clone()));
        }
        let skipped = self.skip.contains(&id);
        self.order.push(id.clone());
        self.changes.insert(
            id.clone(),
            Change {
                id,
                rule,
                kind: r.kind,
                name: r.name,
                masked: masked(value),
                placeholder: placeholder.clone(),
                count: 1,
                first_at: at.to_string(),
                field: self.field.clone(),
                skipped,
            },
        );
        (!skipped).then_some(placeholder)
    }

    fn find(&self, s: &str) -> Vec<Found> {
        let mut found = Vec::new();
        for (rule, re, group) in SHAPES.iter() {
            for c in re.captures_iter(s) {
                let Some(m) = c.get(*group) else { continue };
                let v = m.as_str();
                // What this module wrote is not found again.
                if v.starts_with("[REDACTED_") {
                    continue;
                }
                let keep = match *rule {
                    "named_secret" | "bearer" => looks_secret(v),
                    "url_token" => v.len() >= 6 && !v.starts_with('$') && !v.starts_with('<') && !v.starts_with('{'),
                    "url_password" => !v.starts_with('$') && !v.starts_with('<') && !v.starts_with('{'),
                    "home_user" => {
                        !NOT_USERS.contains(&v.to_ascii_lowercase().as_str())
                            && !v.starts_with('.')
                            && !is_placeholder_user(v)
                    }
                    "email" => !is_example_email(v),
                    // `sk-` starts plenty of words; a key has digits and both cases.
                    "openai_key" => {
                        v.chars().any(|c| c.is_ascii_digit())
                            && v.chars().any(|c| c.is_ascii_uppercase())
                            && v.chars().any(|c| c.is_ascii_lowercase())
                    }
                    _ => true,
                };
                if keep {
                    found.push(Found { rule, start: m.start(), end: m.end(), canon: None });
                }
            }
        }
        // A user name found before in a home path, met again: in Claude Code's folder names
        // (-home-<name>-…, -home-<name>/…) as a path; standing alone as a word ("alice 的分支",
        // "Alice") as a word, a rule of its own (skipped on its own, and losing to an e-mail
        // address or a host name it is part of). Not inside words, names, versions, hosts:
        // `-`, `.`, `@` next to it say it is part of something else. Short names only in paths:
        // too many words are two letters long.
        let lower = s.to_ascii_lowercase();
        let b = s.as_bytes();
        let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
        for (known, _) in self.users.iter().filter(|(n, _)| n.len() >= 3) {
            let name = known.to_ascii_lowercase();
            let mut from = 0;
            while let Some(i) = lower[from..].find(&name) {
                let start = from + i;
                let end = start + name.len();
                from = end;
                let before = &lower[..start];
                let next = b.get(end).copied();
                let folder = before.ends_with("-home-") || before.ends_with("-users-");
                let ok = if folder {
                    next.is_none_or(|c| !word(c))
                } else {
                    let prev = start.checked_sub(1).map(|j| b[j]);
                    let after_next = b.get(end + 1).copied();
                    prev.is_none_or(|c| !word(c) && !matches!(c, b'-' | b'.' | b'@' | b'/'))
                        && next.is_none_or(|c| {
                            !word(c) && !matches!(c, b'-' | b'@') && !(c == b'.' && after_next.is_some_and(word))
                        })
                };
                if ok {
                    let rule = if folder { "home_user" } else { "user_word" };
                    found.push(Found { rule, start, end, canon: Some(known.clone()) });
                }
            }
        }
        // Where two overlap, the rule listed first wins (secrets before e-mail addresses: a
        // password in a URL looks like one), then the longer.
        let order = |r: &str| RULES.iter().position(|x| x.id == r).unwrap_or(usize::MAX);
        found.sort_by(|a, b| order(a.rule).cmp(&order(b.rule)).then(a.start.cmp(&b.start)).then(b.end.cmp(&a.end)));
        let mut kept: Vec<Found> = Vec::new();
        for f in found {
            if kept.iter().any(|k| f.start < k.end && k.start < f.end) {
                continue;
            }
            kept.push(f);
        }
        kept.sort_by_key(|f| f.start);
        kept
    }

    /// Learn the user names in home paths in `s` without changing anything: an export goes over
    /// everything it will write with this first, so that a name met as a word before its home
    /// path is replaced too. A name learned but never met is not listed.
    pub fn learn(&mut self, s: &str, at: &str) {
        for f in self.find(s) {
            if f.rule == "home_user" && f.canon.is_none() {
                let v = &s[f.start..f.end];
                if !self.users.iter().any(|(u, _)| u == v) {
                    let id = id_of("home_user", v);
                    if !self.changes.contains_key(&id) {
                        // Registered with a count of 0; finding it later counts it.
                        self.note("home_user", v, at);
                        if let Some(c) = self.changes.get_mut(&id) {
                            c.count -= 1;
                        }
                    }
                }
            }
        }
    }

    /// One string, found at `at` (a place name for the preview: "第 12 步的输入" …).
    pub fn text(&mut self, s: &str, at: &str) -> String {
        // Home paths first, so that the user names they show are known for the rest of the
        // same string.
        self.learn(s, at);
        let found = self.find(s);
        if found.is_empty() {
            return s.to_string();
        }
        let mut out = String::with_capacity(s.len());
        let mut last = 0;
        for f in found {
            let v = &s[f.start..f.end];
            out.push_str(&s[last..f.start]);
            match self.note(f.rule, f.canon.as_deref().unwrap_or(v), at) {
                Some(p) => out.push_str(&p),
                None => out.push_str(v),
            }
            last = f.end;
        }
        out.push_str(&s[last..]);
        out
    }

    /// A string that is the value of `key`: the whole value is a secret or an account id when
    /// the key says so; otherwise as [`Redactor::text`].
    pub fn keyed(&mut self, key: &str, s: &str, at: &str) -> String {
        if ACCOUNT_KEY.is_match(key) && s.len() >= 6 && !s.starts_with("[REDACTED_") {
            return self.note("account_id", s, at).unwrap_or_else(|| s.to_string());
        }
        if SECRET_KEY.is_match(key) && !key.to_ascii_lowercase().ends_with("tokens") && looks_secret(s) {
            return self.note("named_secret", s, at).unwrap_or_else(|| s.to_string());
        }
        self.text(s, at)
    }

    /// A JSON document as text, gone over without parsing it into a value: each string literal
    /// (keys too) is decoded, gone over as [`Redactor::json`] would, and written back; every other
    /// byte, the order of keys and the spacing stay as they were. None when it is not JSON.
    pub fn json_text(&mut self, doc: &str, at: &str) -> Option<String> {
        serde_json::from_str::<serde::de::IgnoredAny>(doc).ok()?;
        let b = doc.as_bytes();
        let mut out = String::with_capacity(doc.len());
        // Per open container: is it an object, and the key last seen in it.
        let mut stack: Vec<(bool, Option<String>)> = Vec::new();
        let mut i = 0;
        let mut last = 0;
        while i < b.len() {
            match b[i] {
                b'{' => stack.push((true, None)),
                b'[' => stack.push((false, None)),
                b'}' | b']' => {
                    stack.pop();
                }
                b'"' => {
                    let start = i;
                    i += 1;
                    while i < b.len() && b[i] != b'"' {
                        i += if b[i] == b'\\' { 2 } else { 1 };
                    }
                    let end = i + 1;
                    let lit = &doc[start..end];
                    let s: String = serde_json::from_str(lit).ok()?;
                    let in_object = stack.last().is_some_and(|c| c.0);
                    let is_key = in_object && doc[end..].trim_start().starts_with(':');
                    // The key that names this string: for a value, the nearest object's current
                    // key; for a key, the key its object sits under.
                    let skip = usize::from(is_key);
                    let key = stack.iter().rev().skip(skip).find(|c| c.0).and_then(|c| c.1.clone());
                    let outer = std::mem::replace(&mut self.field, key.clone());
                    let new = match (&key, is_key) {
                        (Some(k), false) => self.keyed(k, &s, at),
                        _ => self.text(&s, at),
                    };
                    self.field = outer;
                    if is_key && let Some(top) = stack.last_mut() {
                        top.1 = Some(s.clone());
                    }
                    if new != s {
                        out.push_str(&doc[last..start]);
                        out.push_str(&serde_json::to_string(&new).ok()?);
                        last = end;
                    }
                    i = end;
                    continue;
                }
                _ => {}
            }
            i += 1;
        }
        out.push_str(&doc[last..]);
        Some(out)
    }

    /// A JSON value, in place: every string, object keys included.
    pub fn json(&mut self, v: &mut serde_json::Value, at: &str) {
        self.json_in(v, None, at);
    }

    fn json_in(&mut self, v: &mut serde_json::Value, key: Option<&str>, at: &str) {
        use serde_json::Value;
        match v {
            Value::String(s) => {
                let new = match key {
                    Some(k) => self.keyed(k, s, at),
                    None => self.text(s, at),
                };
                if new != *s {
                    *s = new;
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| self.json_in(x, key, at)),
            Value::Object(o) => {
                let old = std::mem::take(o);
                for (k, mut x) in old {
                    let outer = self.field.replace(k.clone());
                    self.json_in(&mut x, Some(&k), at);
                    self.field = outer;
                    let k2 = self.text(&k, at);
                    o.insert(k2, x);
                }
            }
            _ => {}
        }
    }
}
