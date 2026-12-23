//! 设置 (design/v4 b3-settings): one page in two columns, the same in both apps. On the left
//! 模型 (and what it cost this month); on the right 来源, 发送, 外观; then 快捷键. `1`–`5` go to
//! a section, `j`/`k` over its rows, Enter (or space) changes the row: a switch flips, a choice
//! moves on, a text row opens its box (typing is only typing there, Esc leaves it).
//!
//! The front ends keep their own boxes and the work that waits (测试连接, 重建索引); what is on
//! the page, the rows, and what a row does are here.

use std::path::Path;

use anyhow::Result;
use serde::Serialize;

use crate::index::SourceState;
use crate::llm::{Settings, SettingsVm, settings_vm, toggle_setting};
use crate::spend::Month;
use crate::theme;
use tscope_analysis::llm::Kind;

/// The sections: number (its key), id, title, the line beside it.
pub const SECTIONS: [(u8, &str, &str, &str); 5] = [
    (1, "sources", "来源", "只读，不改动原文件"),
    (2, "model", "模型", "用你自己的 key；关掉时什么都不会发出去"),
    (3, "send", "发送", "发给模型之前"),
    (4, "look", "外观", "蓝 = 模型、青 = 工具、红 = 没通过，每一套都一样"),
    (5, "keys", "快捷键", "所有按键在一张表里，两端一起生效"),
];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SectionVm {
    pub n: u8,
    pub id: &'static str,
    pub title: &'static str,
    pub sub: &'static str,
}

/// A folder sessions are read from.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SourceLine {
    /// "Claude Code", or "我加的目录".
    pub name: String,
    /// "~/.claude/projects".
    pub path: String,
    /// "412 个会话", "没找到", "412 个会话 · 建索引 180 / 412".
    pub count: String,
    /// Added in 设置 (can be removed).
    pub added: bool,
}

pub fn source_line(s: &SourceState, home: Option<&Path>) -> SourceLine {
    let count = if !s.scanned {
        "正在查找…".to_string()
    } else if !s.exists || s.sessions == 0 {
        "没找到".to_string()
    } else if !s.finished && s.total > 0 {
        format!("{} 个会话 · 建索引 {} / {}", s.sessions, s.done, s.total)
    } else {
        format!("{} 个会话", s.sessions)
    };
    SourceLine {
        name: if s.source.added { "我加的目录".into() } else { crate::sources::label(s.source.harness).into() },
        path: s.source.shown_path(home),
        count,
        added: s.source.added,
    }
}

/// A project (or dataset) where you said not to ask again before sending.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlaceLine {
    pub place: String,
    /// "shop-api", "数据集 swe-mini", "用一句话问".
    pub name: String,
    /// "12月9日 说了不用再问".
    pub when: String,
}

fn place_name(place: &str) -> String {
    if let Some(d) = place.strip_prefix("dataset:") {
        return format!("数据集 {d}");
    }
    if let Some(t) = place.strip_prefix("tql:") {
        return t.to_string();
    }
    Path::new(place).file_name().map_or_else(|| place.to_string(), |n| n.to_string_lossy().into_owned())
}

/// One of the colour sets to choose from.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Choice {
    /// A theme's name, or "system".
    pub id: String,
    /// "浅色", "深色", "跟系统".
    pub label: String,
    pub on: bool,
    /// Its swatch: light, dark, or (none) half and half.
    pub dark: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Look {
    pub choices: Vec<Choice>,
    /// Body text size on the desktop.
    pub font_size: u32,
    pub font_note: &'static str,
    pub terminal: &'static str,
}

/// A row the keyboard moves over: "source:0", "on", "service", "url", "key", "model", "test",
/// "confirm", "place:0", "colors", "font", "keys".
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub id: String,
    pub section: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Page {
    pub sections: Vec<SectionVm>,
    pub sources: Vec<SourceLine>,
    /// None: no config folder, nothing can be saved.
    pub model: Option<SettingsVm>,
    pub spend: Month,
    pub places: Vec<PlaceLine>,
    pub look: Look,
    pub rows: Vec<Row>,
}

/// The page. `sources` as the front end knows them (the desktop: its index job; the terminal:
/// listed when the page opened); `default_font`: the body size when none is chosen.
pub fn page(
    sources: Vec<SourceLine>,
    config: Option<&Path>,
    data: &Path,
    now: i64,
    tz_offset_min: i32,
    default_font: u32,
) -> Page {
    let settings = config.map(|c| Settings::load(c).unwrap_or_default());
    let places: Vec<PlaceLine> = settings
        .as_ref()
        .map(|s| {
            s.confirmed
                .iter()
                .map(|p| PlaceLine {
                    place: p.clone(),
                    name: place_name(p),
                    when: match s.confirmed_at.get(p) {
                        Some(&at) => {
                            let (_, m, d) = crate::home::civil(at, tz_offset_min);
                            format!("{m}月{d}日 说了不用再问")
                        }
                        None => "说了不用再问".into(),
                    },
                })
                .collect()
        })
        .unwrap_or_default();
    let chosen = theme::chosen_name(config);
    let found = chosen.as_deref().and_then(|n| theme::find(config, n));
    let mut choices: Vec<Choice> = theme::builtin()
        .into_iter()
        .take(2)
        .map(|t| Choice {
            on: found.as_ref().is_some_and(|f| f.name == t.name),
            id: t.name.clone(),
            label: t.name.clone(),
            dark: Some(t.dark),
        })
        .collect();
    choices.push(Choice { id: "system".into(), label: "跟系统".into(), on: found.is_none(), dark: None });
    // Another theme chosen (高对比, your own): shown too, so what is in use is on the page.
    if let Some(f) = &found
        && !choices.iter().any(|c| c.on)
    {
        choices.push(Choice { id: f.name.clone(), label: f.name.clone(), on: true, dark: Some(f.dark) });
    }
    let look = Look {
        choices,
        font_size: theme::font_size(config).unwrap_or(default_font),
        font_note: "正文；行高跟着变",
        terminal: "按终端背景自动选浅色或深色；字号由终端决定",
    };
    let mut rows: Vec<Row> = (0..sources.len()).map(|i| Row { id: format!("source:{i}"), section: 1 }).collect();
    if settings.is_some() {
        for id in ["on", "service", "url", "key", "model", "test"] {
            rows.push(Row { id: id.into(), section: 2 });
        }
        rows.push(Row { id: "confirm".into(), section: 3 });
        rows.extend((0..places.len()).map(|i| Row { id: format!("place:{i}"), section: 3 }));
    }
    rows.push(Row { id: "colors".into(), section: 4 });
    rows.push(Row { id: "font".into(), section: 4 });
    rows.push(Row { id: "keys".into(), section: 5 });
    Page {
        sections: SECTIONS.iter().map(|&(n, id, title, sub)| SectionVm { n, id, title, sub }).collect(),
        sources,
        model: settings.as_ref().map(settings_vm),
        spend: crate::spend::month(data, now, tz_offset_min),
        places,
        look,
        rows,
    }
}

impl Page {
    /// Where the page opens: on 模型 when it is there.
    pub fn first_row(&self) -> usize {
        self.rows.iter().position(|r| r.id == "on").unwrap_or(0)
    }

    /// The first row of section `n` (`1`–`5`).
    pub fn section_row(&self, n: u8) -> Option<usize> {
        self.rows.iter().position(|r| r.section == n)
    }

    pub fn row(&self, i: usize) -> &str {
        self.rows.get(i).map_or("", |r| r.id.as_str())
    }
}

/// What Enter (or space) on a row did.
#[derive(Clone, Debug, PartialEq)]
pub enum Pressed {
    /// Changed and saved.
    Saved,
    /// Open the box of "url", "key", "model" or "font" (typing goes there).
    Edit(&'static str),
    /// 测试连接: the front end sends one short request, off the key path.
    Test,
    /// The colours changed: draw with the new ones.
    Theme,
    /// 快捷键: open the table.
    Keys,
    /// Nothing to change here; a line to show, maybe.
    Nothing(Option<String>),
}

/// Enter on row `row`.
pub fn press(config: Option<&Path>, page: &Page, row: usize) -> Result<Pressed> {
    let id = page.row(row);
    if id == "keys" {
        return Ok(Pressed::Keys);
    }
    let Some(config) = config else { return Ok(Pressed::Nothing(None)) };
    Ok(match id {
        "on" => {
            toggle_setting(config, 0)?;
            Pressed::Saved
        }
        "service" => {
            toggle_setting(config, 1)?;
            Pressed::Saved
        }
        "url" => Pressed::Edit("url"),
        "key" => Pressed::Edit("key"),
        "model" if page.model.as_ref().is_some_and(|m| m.kind == Kind::Anthropic) => {
            toggle_setting(config, 2)?;
            Pressed::Saved
        }
        "model" => Pressed::Edit("model"),
        "test" => Pressed::Test,
        "confirm" => {
            toggle_setting(config, 3)?;
            Pressed::Saved
        }
        "colors" => {
            let at = page.look.choices.iter().position(|c| c.on).unwrap_or(0);
            // Round the three drawn ones (another theme in use goes back to 浅色).
            let next = &page.look.choices[if at + 1 >= 3 { 0 } else { at + 1 }];
            theme::choose(config, (next.id != "system").then_some(next.id.as_str()))?;
            Pressed::Theme
        }
        "font" => Pressed::Edit("font"),
        id if id.starts_with("place:") => {
            let Some(p) = id[6..].parse::<usize>().ok().and_then(|i| page.places.get(i)) else {
                return Ok(Pressed::Nothing(None));
            };
            let mut s = Settings::load(config)?;
            s.unconfirm(&p.place);
            s.save(config)?;
            Pressed::Saved
        }
        "keys" => Pressed::Keys,
        _ => Pressed::Nothing(None),
    })
}

/// What a text box holds when it opens.
pub fn edit_start(config: Option<&Path>, field: &str, page: &Page) -> String {
    let s = config.map(|c| Settings::load(c).unwrap_or_default()).unwrap_or_default();
    match field {
        "url" => s.provider.base_url,
        "model" => s.provider.model,
        "font" => page.look.font_size.to_string(),
        _ => String::new(),
    }
}

/// Enter in a box: save what was typed. The key itself is the front end's (it goes to the
/// keychain off the key path).
pub fn edit_save(config: &Path, field: &str, text: &str) -> Result<()> {
    let text = text.trim();
    match field {
        "url" | "model" => {
            let mut s = Settings::load(config)?;
            if field == "url" {
                s.use_url(text);
            } else {
                s.use_model(text);
            }
            s.save(config)
        }
        "font" if text.is_empty() => theme::set_font_size(config, None),
        "font" => match text.parse::<u32>() {
            Ok(n) => theme::set_font_size(config, Some(n)),
            Err(_) => anyhow::bail!("字号要写一个数，{} 到 {}", theme::FONT_SIZES.start(), theme::FONT_SIZES.end()),
        },
        _ => Ok(()),
    }
}

/// What the first Delete on a source row says, or why it can't be removed.
pub fn remove_ask(line: &SourceLine, key: &str) -> Result<String, String> {
    if !line.added {
        return Err(format!("{} 的目录是默认的，不能移除", line.name));
    }
    Ok(format!("再按一次 {key} 移除 {}（只从索引里拿掉，文件不动）", line.path))
}

/// 移除 a folder you added: no longer read, its sessions out of the index; the files stay.
pub fn remove_source(config: &Path, data: &Path, source: &crate::sources::Source, shown: &str) -> Result<String> {
    crate::sources::remove(config, &source.root)?;
    let n = crate::index::forget_source(data, source)?;
    Ok(format!("移除了 {shown}（索引里拿掉 {n} 个文件；文件没动）"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_sections_and_presses() {
        let dir = tempfile::tempdir().unwrap();
        let (config, data) = (dir.path().join("config"), dir.path().join("index"));
        let p = page(Vec::new(), Some(&config), &data, 0, 0, 15);
        let ids: Vec<&str> = p.rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["on", "service", "url", "key", "model", "test", "confirm", "colors", "font", "keys"]);
        assert_eq!((p.first_row(), p.section_row(4), p.section_row(1)), (0, Some(7), None));
        let labels: Vec<(&str, bool)> = p.look.choices.iter().map(|c| (c.label.as_str(), c.on)).collect();
        assert_eq!(labels, [("浅色", false), ("深色", false), ("跟系统", true)]);
        assert_eq!(p.look.font_size, 15);

        // A switch flips and is saved; a text row opens its box.
        assert_eq!(press(Some(&config), &p, 0).unwrap(), Pressed::Saved);
        assert!(Settings::load(&config).unwrap().enabled);
        assert_eq!(press(Some(&config), &p, 2).unwrap(), Pressed::Edit("url"));
        edit_save(&config, "url", " http://127.0.0.1:18765 ").unwrap();
        assert_eq!(Settings::load(&config).unwrap().provider.base_url, "http://127.0.0.1:18765");

        // The colours go round 浅色 → 深色 → 跟系统; the font size stays beside them.
        edit_save(&config, "font", "17").unwrap();
        assert!(edit_save(&config, "font", "40").is_err());
        for want in ["浅色", "深色", "跟系统"] {
            let p = page(Vec::new(), Some(&config), &data, 0, 0, 15);
            assert_eq!(press(Some(&config), &p, 7).unwrap(), Pressed::Theme);
            let p = page(Vec::new(), Some(&config), &data, 0, 0, 15);
            assert_eq!(p.look.choices.iter().find(|c| c.on).unwrap().label, want);
            assert_eq!(p.look.font_size, 17);
        }

        // A project ticked "以后不用再问" is listed with its day, and 恢复 takes it off.
        let mut s = Settings::load(&config).unwrap();
        s.confirm("/work/shop-api");
        s.confirmed.push("dataset:swe-mini".into());
        s.save(&config).unwrap();
        let p = page(Vec::new(), Some(&config), &data, 0, 8 * 60, 15);
        let places: Vec<(&str, &str)> = p.places.iter().map(|l| (l.name.as_str(), l.when.as_str())).collect();
        assert_eq!(places[1], ("数据集 swe-mini", "说了不用再问"));
        assert_eq!(places[0].0, "shop-api");
        assert!(places[0].1.ends_with("日 说了不用再问"));
        let at = p.rows.iter().position(|r| r.id == "place:1").unwrap();
        assert_eq!(press(Some(&config), &p, at).unwrap(), Pressed::Saved);
        assert_eq!(Settings::load(&config).unwrap().confirmed, ["/work/shop-api"]);

        // No config folder: nothing to save, so no model rows.
        let p = page(Vec::new(), None, &data, 0, 0, 15);
        assert!(p.model.is_none() && p.rows.len() == 3);
    }
}
