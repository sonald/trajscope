//! 06 M6-12 主题: the colours both apps draw with, from one file.
//!
//! A theme is a JSON file with the same keys as the `light` and `dark` blocks of
//! `shared/theme.tokens.json` ([`KEYS`]: the surfaces and text, the v4 data colours model, tool,
//! fail and their companions, accent, scrim), plus `name` and `base` ("light" or "dark"). A key it
//! leaves out comes from its base; a value that is not `#rrggbb` is reported and the base's used
//! instead. Type, layout and fonts are not in it (02 §8.3). Built in: 浅色, 深色, 高对比; the
//! user's own go in `<config>/themes/*.json`.
//!
//! Which one: `TSCOPE_THEME` (a name, or `light`/`dark`), else `theme = "…"` in
//! `<config>/appearance.toml`, else none: the desktop app follows the system's light or dark and
//! the terminal app keeps the terminal's own colours.
//!
//! [`problems`] checks what both apps draw: text on each background, at true colour and as the
//! terminal app gets it at 256 colours (the reduction is the one in tui's renderer). At 16
//! colours the terminal app keeps the terminal's palette whatever the theme, so it stays
//! readable there.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

pub const TOKENS: &str = include_str!("../../../shared/theme.tokens.json");
const HIGH_CONTRAST: &str = include_str!("../../../shared/themes/high-contrast.json");

/// The colour keys, in the tokens' order.
pub const KEYS: [&str; 26] = [
    "bg",
    "side",
    "card",
    "sel",
    "line",
    "line2",
    "ink",
    "muted",
    "faint",
    "bad",
    "bad_soft",
    "code",
    "away",
    "track",
    "model",
    "tool",
    "tool2",
    "fail",
    "bgtask",
    "add_bar",
    "del_bar",
    "add_bg",
    "del_bg",
    "accent",
    "accent_hover",
    "scrim",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// What it is called: 浅色, 深色, 高对比, or the file's `name` (else its stem).
    pub name: String,
    /// Other names it answers to: `light`, the file stem.
    pub alias: Option<String>,
    pub dark: bool,
    /// Every key of [`KEYS`]: `#rrggbb` (scrim may be `rgba(…)`).
    pub colors: BTreeMap<String, String>,
    /// What was wrong in the file: an unknown key, a value that is not a colour.
    pub notes: Vec<String>,
    /// Where it came from; none for the built-in ones.
    pub path: Option<PathBuf>,
}

fn tokens() -> Value {
    serde_json::from_str(TOKENS).expect("theme tokens")
}

fn block(v: &Value) -> BTreeMap<String, String> {
    KEYS.iter().map(|k| (k.to_string(), v[*k].as_str().unwrap_or("#FF00FF").to_string())).collect()
}

/// 浅色 and 深色: the tokens as they are.
fn base(dark: bool) -> Theme {
    let t = tokens();
    Theme {
        name: if dark { "深色" } else { "浅色" }.into(),
        alias: Some(if dark { "dark" } else { "light" }.into()),
        dark,
        colors: block(&t[if dark { "dark" } else { "light" }]),
        notes: vec![],
        path: None,
    }
}

/// `#rrggbb` as a number.
pub fn rgb(s: &str) -> Option<u32> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    u32::from_str_radix(h, 16).ok()
}

/// A theme file's text. `stem` names it when it has no `name`.
pub fn parse(text: &str, stem: &str) -> Result<Theme> {
    let v: Value = serde_json::from_str(text).context("主题文件不是 JSON")?;
    let Some(o) = v.as_object() else { bail!("主题文件要是一个 JSON 对象") };
    let dark = match o.get("base").and_then(Value::as_str) {
        None | Some("light") => false,
        Some("dark") => true,
        Some(b) => bail!("base 只能是 light 或 dark，不是 {b}"),
    };
    let mut t = base(dark);
    t.name = o.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(stem).into();
    t.alias = Some(stem.to_string());
    for (k, val) in o {
        if k == "name" || k == "base" || k == "source" {
            continue;
        }
        if !KEYS.contains(&k.as_str()) {
            t.notes.push(format!("不认识 {k}，没用"));
            continue;
        }
        match val.as_str() {
            Some(s) if rgb(s).is_some() || (k == "scrim" && s.starts_with("rgba(")) => {
                t.colors.insert(k.clone(), s.to_string());
            }
            _ => t.notes.push(format!("{k} 要写成 #rrggbb，用了{}的", if dark { "深色" } else { "浅色" })),
        }
    }
    Ok(t)
}

/// 浅色, 深色, 高对比.
pub fn builtin() -> Vec<Theme> {
    let mut hc = parse(HIGH_CONTRAST, "high-contrast").expect("built-in theme");
    hc.path = None;
    vec![base(false), base(true), hc]
}

/// The user's themes in `<config>/themes/*.json`, by file name; a file that can't be read is
/// listed with why.
pub fn user_themes(config: &Path) -> Vec<Result<Theme, (PathBuf, String)>> {
    let Ok(rd) = std::fs::read_dir(config.join("themes")) else { return vec![] };
    let mut files: Vec<PathBuf> =
        rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    files.sort();
    files
        .into_iter()
        .map(|p| {
            let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            std::fs::read_to_string(&p)
                .map_err(anyhow::Error::from)
                .and_then(|text| parse(&text, &stem))
                .map(|mut t| {
                    t.path = Some(p.clone());
                    t
                })
                .map_err(|e| (p, format!("{e:#}")))
        })
        .collect()
}

/// Every theme that can be chosen: the built-in ones, then the user's that read.
pub fn all(config: Option<&Path>) -> Vec<Theme> {
    let mut v = builtin();
    if let Some(c) = config {
        v.extend(user_themes(c).into_iter().flatten());
    }
    v
}

/// The theme called `name` (or answering to it), the user's first.
pub fn find(config: Option<&Path>, name: &str) -> Option<Theme> {
    let n = name.trim().to_lowercase();
    let mut v = all(config);
    v.rotate_left(3);
    v.into_iter().find(|t| t.name.to_lowercase() == n || t.alias.as_deref().is_some_and(|a| a.to_lowercase() == n))
}

fn appearance(config: &Path) -> PathBuf {
    config.join("appearance.toml")
}

/// The name chosen: `TSCOPE_THEME`, else `<config>/appearance.toml`; none means follow the system
/// (the terminal: its own colours).
pub fn chosen_name(config: Option<&Path>) -> Option<String> {
    if let Ok(e) = std::env::var("TSCOPE_THEME") {
        return Some(e).filter(|s| !s.trim().is_empty() && !is_system(s));
    }
    let text = std::fs::read_to_string(appearance(config?)).ok()?;
    let v: toml::Value = toml::from_str(&text).ok()?;
    v.get("theme").and_then(|t| t.as_str()).map(str::to_string).filter(|s| !is_system(s))
}

fn is_system(s: &str) -> bool {
    matches!(s.trim(), "system" | "auto" | "跟随系统")
}

/// The chosen theme, and a line when the chosen name names none.
pub fn chosen(config: Option<&Path>) -> (Option<Theme>, Option<String>) {
    let Some(n) = chosen_name(config) else { return (None, None) };
    match find(config, &n) {
        Some(t) => (Some(t), None),
        None => (None, Some(format!("没有叫 {n} 的主题，按系统的浅色或深色"))),
    }
}

/// Choose `name` (none: follow the system) in `<config>/appearance.toml`. The font size kept
/// there stays.
pub fn choose(config: &Path, name: Option<&str>) -> Result<()> {
    let theme = match name.filter(|n| !is_system(n)) {
        None => None,
        Some(n) => match find(Some(config), n) {
            Some(t) => Some(t.name),
            None => bail!("没有叫 {n} 的主题（tscope theme list 看有哪些）"),
        },
    };
    write_appearance(config, "theme", theme.map(toml::Value::String))
}

/// The body text size chosen in 设置 › 外观 (desktop), if any.
pub fn font_size(config: Option<&Path>) -> Option<u32> {
    let text = std::fs::read_to_string(appearance(config?)).ok()?;
    let v: toml::Value = toml::from_str(&text).ok()?;
    let n = v.get("font_size")?.as_integer()?;
    u32::try_from(n).ok().filter(|n| FONT_SIZES.contains(n))
}

/// The sizes 设置 › 外观 offers for body text.
pub const FONT_SIZES: std::ops::RangeInclusive<u32> = 12..=22;

/// Keep the body text size (none: the default) in `<config>/appearance.toml`.
pub fn set_font_size(config: &Path, n: Option<u32>) -> Result<()> {
    if let Some(n) = n
        && !FONT_SIZES.contains(&n)
    {
        bail!("字号要在 {} 到 {} 之间", FONT_SIZES.start(), FONT_SIZES.end());
    }
    write_appearance(config, "font_size", n.map(|n| toml::Value::Integer(n.into())))
}

/// Set or remove one key of `<config>/appearance.toml`, keeping the others; no keys left: no file.
fn write_appearance(config: &Path, key: &str, value: Option<toml::Value>) -> Result<()> {
    let path = appearance(config);
    let mut table: toml::map::Map<String, toml::Value> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| toml::from_str::<toml::Value>(&t).ok())
        .and_then(|v| v.as_table().cloned())
        .unwrap_or_default();
    match value {
        Some(v) => {
            table.insert(key.to_string(), v);
        }
        None => {
            table.remove(key);
        }
    }
    if table.is_empty() {
        if path.exists() {
            std::fs::remove_file(&path)?;
        }
        return Ok(());
    }
    std::fs::create_dir_all(config)?;
    let tmp = path.with_extension("toml.part");
    let body = toml::to_string(&toml::Value::Table(table))?;
    std::fs::write(&tmp, format!("# 外观：用哪个主题（tscope theme use 或 设置 › 外观）、正文字号。\n{body}"))?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

// ---- contrast ----

fn channel(c: u32) -> f64 {
    let s = c as f64 / 255.0;
    if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
}

fn luminance(c: u32) -> f64 {
    0.2126 * channel((c >> 16) & 0xff) + 0.7152 * channel((c >> 8) & 0xff) + 0.0722 * channel(c & 0xff)
}

/// WCAG contrast ratio, 1 to 21.
pub fn contrast(a: u32, b: u32) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

const CUBE: [u32; 6] = [0, 95, 135, 175, 215, 255];

fn level(v: u32) -> usize {
    // The first of equally near levels, as tui's loop keeps it.
    let mut best = 0;
    for (i, c) in CUBE.iter().enumerate().skip(1) {
        if c.abs_diff(v) < CUBE[best].abs_diff(v) {
            best = i;
        }
    }
    best
}

/// The 256-colour index tui's renderer writes for `#rrggbb` (node_modules/tui/dist/cells/
/// renderer.js, `rgbTo256`), and that index's colour.
pub fn to256(c: u32) -> (u32, u32) {
    let (r, g, b) = ((c >> 16) & 0xff, (c >> 8) & 0xff, c & 0xff);
    let (lr, lg, lb) = (level(r), level(g), level(b));
    let cube_index = 16 + 36 * lr as u32 + 6 * lg as u32 + lb as u32;
    let d = |x: u32, y: u32| (x as i64 - y as i64).pow(2);
    let cube_dist = d(CUBE[lr], r) + d(CUBE[lg], g) + d(CUBE[lb], b);
    let avg = (r + g + b) as f64 / 3.0;
    let gray = (((avg - 8.0) / 10.0).round()).clamp(0.0, 23.0) as u32;
    let lv = 8 + gray * 10;
    let gray_dist = d(lv, r) + d(lv, g) + d(lv, b);
    if gray_dist < cube_dist {
        (232 + gray, (lv << 16) | (lv << 8) | lv)
    } else {
        (cube_index, (CUBE[lr] << 16) | (CUBE[lg] << 8) | CUBE[lb])
    }
}

/// Text on a background, the least contrast it needs, what the pair is, and whether the terminal
/// app draws it (it uses ink, muted, accent and bad on bg, and ink on sel for the cursor).
const PAIRS: [(&str, &str, f64, &str, bool); 12] = [
    ("ink", "bg", 4.5, "正文和底色", true),
    ("ink", "side", 4.5, "正文和侧栏", false),
    ("ink", "card", 4.5, "正文和卡片", false),
    ("ink", "sel", 4.5, "正文和选中", true),
    ("ink", "code", 4.5, "正文和代码底", false),
    ("muted", "bg", 4.5, "次要文字和底色", true),
    ("muted", "card", 4.5, "次要文字和卡片", false),
    ("faint", "bg", 4.5, "更淡的文字和底色", false),
    ("accent", "bg", 4.5, "强调色和底色", true),
    ("bad", "bg", 4.5, "失败的红和底色", true),
    ("bad", "bad_soft", 4.5, "失败的红和它的底", false),
    ("muted", "sel", 3.0, "次要文字和选中", false),
];

/// What can't be read: each pair under its least contrast at true colour (the desktop app), and
/// the terminal app's pairs at 256 colours; and a selection that looks like the background there.
pub fn problems(t: &Theme) -> Vec<String> {
    let c = |k: &str| t.colors.get(k).and_then(|s| rgb(s)).unwrap_or(0xFF00FF);
    let mut out = vec![];
    for (depth, reduce) in [("真彩", false), ("256 色", true)] {
        let get = |k: &str| if reduce { to256(c(k)).1 } else { c(k) };
        for (fg, bg, min, what, term) in PAIRS {
            if reduce && !term {
                continue;
            }
            let r = contrast(get(fg), get(bg));
            if r + 1e-9 < min {
                out.push(format!("{depth}下{what}（{fg} / {bg}）对比 {r:.1}，要 {min}"));
            }
        }
        if reduce && to256(c("sel")).0 == to256(c("bg")).0 {
            out.push("256 色下选中（sel）和底色（bg）成了同一个颜色".into());
        }
    }
    out
}

/// For the terminal app: the chosen theme's colours; with none chosen, the built-in light and
/// dark for it to pick from by the terminal's background (02 §8.3).
pub fn vm(t: Option<&Theme>) -> Value {
    match t {
        Some(t) => json!({"name": t.name, "dark": t.dark, "colors": t.colors}),
        None => json!({"follow": true, "light": base(false).colors, "dark": base(true).colors}),
    }
}
