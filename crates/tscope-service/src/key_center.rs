//! 设置 › 快捷键 (design/v4 b3-keys, IMPLEMENT.md 快捷键中心): every key of both apps in one
//! table, grouped by page, the label keys as a group of their own. Enter on a row, then the new
//! key; a key that already does something there is said on the spot, and Enter swaps the two.
//! Delete puts a row back to its default, R (twice) the whole table.
//!
//! Both apps keep one [`Center`] and draw its [`CenterVm`]: they pass it the keys as the table
//! translates them, except while it waits for a new key ([`Center::raw`]), when it gets the key
//! as pressed. Page keys are saved to `keys.json` in the config folder, label keys to the label
//! table in the index folder (where they have always been).

use std::path::Path;

use serde::Serialize;
use tscope_store::labels::{Code, Labels, default_codebook};

use crate::keymap::{Conflict, Keymap, label, terminal_cannot};

/// The groups: by the scope id's first part; a few roots join the page they belong to.
const JOIN: [(&str, &str); 7] = [
    ("global", "nav"),
    ("list", "nav"),
    ("tasks", "datasets"),
    ("group", "datasets"),
    ("compare", "datasets"),
    ("hub", "datasets"),
    ("mapping", "datasets"),
];

const ORDER: [(&str, &str); 12] = [
    ("nav", "换页和列表"),
    ("first", "第一次打开"),
    ("home", "主页"),
    ("sessions", "会话"),
    ("datasets", "数据集"),
    ("stats", "统计"),
    ("tql", "用一句话问"),
    ("judges", "判定列"),
    ("review", "审查"),
    ("settings", "设置"),
    ("reader", "阅读器"),
    ("export", "导出"),
];

/// Inside a group, the scopes in the order of the pages (the table file is read alphabetically).
const ROOTS: [&str; 18] = [
    "global", "list", "first", "home", "sessions", "datasets", "tasks", "group", "compare", "hub", "mapping", "stats",
    "tql", "judges", "review", "settings", "reader", "export",
];

/// The group of the label keys.
pub const LABELS: &str = "labels";

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub scopes: Vec<String>,
}

pub fn groups(km: &Keymap) -> Vec<Group> {
    let mut out: Vec<Group> = ORDER
        .iter()
        .map(|(id, name)| Group { id: id.to_string(), name: name.to_string(), scopes: Vec::new() })
        .collect();
    let mut scopes: Vec<&str> = km.scopes().iter().map(|s| s.id.as_str()).collect();
    let rank = |id: &str| {
        let root = id.split('.').next().unwrap_or("");
        (ROOTS.iter().position(|r| *r == root).unwrap_or(ROOTS.len()), id.matches('.').count(), id.to_string())
    };
    scopes.sort_by_key(|id| rank(id));
    for id in scopes {
        let root = id.split('.').next().unwrap_or("");
        let g = JOIN.iter().find(|(r, _)| *r == root).map_or(root, |(_, g)| *g);
        match out.iter_mut().find(|x| x.id == g) {
            Some(x) => x.scopes.push(id.to_string()),
            None => {
                let name = km.scope(id).map(|s| s.name.clone()).unwrap_or_else(|| id.to_string());
                out.push(Group { id: g.to_string(), name, scopes: vec![id.to_string()] });
            }
        }
    }
    out.retain(|g| !g.scopes.is_empty());
    out.push(Group { id: LABELS.into(), name: "标注键".into(), scopes: Vec::new() });
    out
}

/// 设置's 快捷键 row: "181 个动作 · 改过 2 个 · 标注键 4 个".
pub fn summary(km: &Keymap, book: &[Code]) -> String {
    let n: usize = km.scopes().iter().map(|s| s.actions.len()).sum();
    let defaults = default_codebook();
    let labels = book.iter().filter(|c| defaults.iter().any(|d| d.code == c.code && d.key != c.key)).count();
    let changed = km.changed().len() + labels;
    let changed = if changed == 0 { "都是默认的".to_string() } else { format!("改过 {changed} 个") };
    format!("{n} 个动作 · {changed} · 标注键 {} 个", book.len())
}

/// One row of the table.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    /// An action id (`reader.next_turn`), `label:<code>`, or `fixed:<n>`.
    pub id: String,
    /// The group's name (search results show it).
    pub group: String,
    /// The scope's name when it is not the group's own (a heading when it changes): "回放中".
    pub sub: String,
    pub name: String,
    /// Its keys now, written for the page (`Enter`, `Ctrl+E`, `j`).
    pub keys: Vec<String>,
    pub changed: bool,
    /// "默认 End" when changed.
    pub was: String,
    /// Can't be changed here (the table's own keys, Ctrl+C, …).
    pub fixed: bool,
}

/// The table's own keys and the ones the apps keep to themselves can't be changed.
pub fn is_fixed(id: &str) -> bool {
    id.starts_with("settings.keys.") || id.starts_with("fixed:")
}

/// Why the action a new key clashes with can't take the row's key in a swap (None: it can):
/// typing, a fixed key, or the way into 设置 given a key the terminal app never gets.
fn swap_blocked(other: &str, old: &str) -> Option<String> {
    if other == "输入框里打字" {
        return Some("输入框里打的字对换不了".into());
    }
    if is_fixed(other) {
        return Some("那个键是固定的，对换不了".into());
    }
    if other == "global.settings"
        && let Some(why) = terminal_cannot(old)
    {
        return Some(format!("进设置的键两端都要按得到，换成 {} 终端版收不到（{why}）", label(old)));
    }
    None
}

fn group_rows(km: &Keymap, g: &Group, book: &[Code]) -> Vec<Row> {
    if g.id == LABELS {
        let defaults = default_codebook();
        return book
            .iter()
            .map(|c| {
                let def = defaults.iter().find(|d| d.code == c.code).map(|d| d.key.clone());
                let up = c.key.to_uppercase();
                let mut keys = vec![label(&c.key)];
                if up != c.key {
                    keys.push(up);
                }
                Row {
                    id: format!("label:{}", c.code),
                    group: g.name.clone(),
                    sub: String::new(),
                    name: c.name.clone(),
                    keys,
                    changed: def.as_ref().is_some_and(|d| *d != c.key),
                    was: def.filter(|d| *d != c.key).map(|d| format!("默认 {d}")).unwrap_or_default(),
                    fixed: false,
                }
            })
            .collect();
    }
    let mut out = Vec::new();
    for (i, sid) in g.scopes.iter().enumerate() {
        let Some(s) = km.scope(sid) else { continue };
        let sub = if i == 0 { String::new() } else { s.name.clone() };
        for a in &s.actions {
            let changed = km.changed().contains_key(&a.id);
            out.push(Row {
                id: a.id.clone(),
                group: g.name.clone(),
                sub: sub.clone(),
                name: a.name.clone(),
                keys: km.keys(&a.id).iter().map(|k| label(k)).collect(),
                changed,
                was: if changed { format!("默认 {}", label(&a.defaults[0])) } else { String::new() },
                fixed: is_fixed(&a.id),
            });
        }
    }
    if g.id == "nav" {
        for (n, (k, what)) in km.fixed.iter().enumerate() {
            out.push(Row {
                id: format!("fixed:{n}"),
                group: g.name.clone(),
                sub: "固定的".into(),
                name: what.clone(),
                keys: vec![label(k)],
                changed: false,
                was: String::new(),
                fixed: true,
            });
        }
    }
    out
}

/// A query matches a row: one character is a key (`c`, `M`, `?`); more is a name, a page or a key.
fn matches(r: &Row, q: &str) -> bool {
    let q = q.trim();
    if q.is_empty() {
        return true;
    }
    if q.chars().count() == 1 {
        return r
            .keys
            .iter()
            .any(|k| k == q || k.eq_ignore_ascii_case(q) && !q.chars().all(|c| c.is_ascii_alphabetic()));
    }
    let q = q.to_lowercase();
    [&r.name, &r.sub, &r.group].iter().any(|t| t.to_lowercase().contains(&q))
        || r.keys.iter().any(|k| k.to_lowercase().contains(&q))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Browse,
    /// The search box has the keys.
    Search,
    /// Waiting for the new key.
    Capture,
    /// The new key does something there already.
    Conflict {
        key: String,
        with: Vec<Conflict>,
    },
    /// R once: R again puts every key back.
    ResetAll,
}

/// What a key did.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Used,
    /// A key changed (and was saved): the app takes the table again.
    Changed,
    /// Back to the 设置 page.
    Leave,
    /// 全部快捷键.
    Help,
    /// Not the table's: the page keys (h s d t p r ,) may take it.
    Unused,
}

/// Where the table and the labels are kept.
pub struct Ctx<'a> {
    pub km: &'a mut Keymap,
    /// The config folder (`keys.json`); None: changes last until the app closes.
    pub config: Option<&'a Path>,
    /// The index folder (the label table).
    pub data: &'a Path,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Center {
    pub group: usize,
    pub row: usize,
    pub query: String,
    pub stage: Stage,
    /// The line under the table: (went wrong, what).
    pub note: Option<(bool, String)>,
}

impl Default for Center {
    fn default() -> Self {
        Center::new()
    }
}

/// Keys that are only a modifier held down (the desktop sees them; they are not a key).
fn modifier(k: &str) -> bool {
    matches!(k, "shift" | "control" | "ctrl" | "alt" | "platform" | "function" | "capslock" | "meta" | "super" | "fn")
}

fn extra_of(book: &[Code]) -> Vec<(String, String, String)> {
    crate::labels::key_extra(book)
}

fn refs(v: &[(String, String, String)]) -> Vec<(&str, &str, &str)> {
    v.iter().map(|(a, b, c)| (a.as_str(), b.as_str(), c.as_str())).collect()
}

impl Center {
    pub fn new() -> Center {
        Center { group: 0, row: 0, query: String::new(), stage: Stage::Browse, note: None }
    }

    /// Opened on a group (the reader's, say).
    pub fn on_group(km: &Keymap, id: &str) -> Center {
        let mut c = Center::new();
        c.group = groups(km).iter().position(|g| g.id == id).unwrap_or(0);
        c
    }

    /// The scope its keys are looked up in.
    pub fn scope(&self) -> &'static str {
        match self.stage {
            Stage::Browse | Stage::ResetAll => "settings.keys",
            Stage::Search => "settings.keys.search",
            Stage::Capture => "settings.keys.capture",
            Stage::Conflict { .. } => "settings.keys.conflict",
        }
    }

    /// It wants the key as pressed, not through the table (it is waiting for a new key).
    pub fn raw(&self) -> bool {
        matches!(self.stage, Stage::Capture | Stage::Conflict { .. })
    }

    /// Typed text is the search.
    pub fn typing(&self) -> bool {
        self.stage == Stage::Search
    }

    /// The rows shown: the group's, or what the search found in every group.
    pub fn rows(&self, km: &Keymap, book: &[Code]) -> Vec<Row> {
        let gs = groups(km);
        if self.query.trim().is_empty() {
            return gs.get(self.group).map(|g| group_rows(km, g, book)).unwrap_or_default();
        }
        gs.iter().flat_map(|g| group_rows(km, g, book)).filter(|r| matches(r, &self.query)).collect()
    }

    pub fn type_text(&mut self, text: &str) {
        self.query.push_str(text);
        self.row = 0;
    }

    /// The desktop's search box changed.
    pub fn set_query(&mut self, q: &str) {
        if self.query != q {
            self.query = q.to_string();
            self.row = 0;
        }
    }

    /// A key: as the table translates it, or (while [`Center::raw`]) as pressed.
    pub fn key(&mut self, k: &str, cx: &mut Ctx) -> Out {
        let book = crate::labels::codebook(cx.data);
        let n = self.rows(cx.km, &book).len();
        match self.stage.clone() {
            Stage::Capture => {
                if modifier(k) {
                    return Out::Used;
                }
                if k == "escape" {
                    self.stage = Stage::Browse;
                    self.note = None;
                    return Out::Used;
                }
                self.try_key(k, &book, cx)
            }
            Stage::Conflict { key, with } => match k {
                _ if modifier(k) => Out::Used,
                "escape" => {
                    self.stage = Stage::Browse;
                    self.note = None;
                    Out::Used
                }
                "enter" => self.swap(&key, &with, &book, cx),
                _ => self.try_key(k, &book, cx),
            },
            Stage::Search => {
                match k {
                    "down" => self.row = (self.row + 1).min(n.saturating_sub(1)),
                    "up" => self.row = self.row.saturating_sub(1),
                    "enter" => self.stage = Stage::Browse,
                    "escape" => {
                        self.query.clear();
                        self.row = 0;
                        self.stage = Stage::Browse;
                    }
                    "backspace" => {
                        self.query.pop();
                        self.row = 0;
                    }
                    _ => {}
                }
                Out::Used
            }
            Stage::ResetAll if k == "R" => {
                let n = cx.km.changed().len();
                cx.km.reset_all();
                self.stage = Stage::Browse;
                let clash = cx.km.conflicts(&refs(&extra_of(&book)));
                self.note = Some(match self.save(cx) {
                    Err(e) => (true, e),
                    Ok(()) if clash.is_empty() => (false, format!("{n} 个键都回到了默认（标注键没动）")),
                    Ok(()) => (true, format!("{n} 个键都回到了默认；{}", self.clash_text(&clash[0], cx.km))),
                });
                Out::Changed
            }
            Stage::ResetAll | Stage::Browse => {
                if self.stage == Stage::ResetAll {
                    self.stage = Stage::Browse;
                    self.note = None;
                }
                self.browse(k, n, &book, cx)
            }
        }
    }

    fn browse(&mut self, k: &str, n: usize, book: &[Code], cx: &mut Ctx) -> Out {
        let gs = groups(cx.km).len();
        match k {
            "j" => self.row = (self.row + 1).min(n.saturating_sub(1)),
            "k" => self.row = self.row.saturating_sub(1),
            "tab" | "shift+tab" => {
                self.group = if k == "tab" { (self.group + 1) % gs } else { (self.group + gs - 1) % gs };
                self.row = 0;
                self.query.clear();
                self.note = None;
            }
            "/" => {
                self.stage = Stage::Search;
                self.note = None;
            }
            "enter" => {
                let rows = self.rows(cx.km, book);
                let Some(r) = rows.get(self.row) else { return Out::Used };
                if r.fixed {
                    self.note = Some((true, format!("「{}」的键是固定的，不能改", r.name)));
                } else {
                    self.stage = Stage::Capture;
                    self.note = None;
                }
            }
            "delete" => return self.reset_row(book, cx),
            "R" => {
                let n = cx.km.changed().len();
                if n == 0 {
                    self.note = Some((false, "没有改过的键，都是默认的".into()));
                } else {
                    self.stage = Stage::ResetAll;
                    self.note =
                        Some((false, format!("再按一次 R：改过的 {n} 个键都回到默认（标注键不动）；按别的键就不了")));
                }
            }
            "?" => return Out::Help,
            "escape" if !self.query.is_empty() => {
                self.query.clear();
                self.row = 0;
            }
            "escape" | "backspace" => return Out::Leave,
            _ => return Out::Unused,
        }
        Out::Used
    }

    fn save(&self, cx: &Ctx) -> Result<(), String> {
        match cx.config {
            Some(c) => cx.km.save(c).map(|_| ()).map_err(|e| format!("keys.json 存不下：{e:#}")),
            None => Err("没有配置目录（TSCOPE_CONFIG_DIR），改的键只在这次打开时有效".into()),
        }
    }

    fn save_book(book: &[Code], cx: &Ctx) -> Result<(), String> {
        Labels::open(cx.data).and_then(|l| l.set_codebook(book)).map_err(|e| format!("标注表存不下：{e:#}"))
    }

    /// Who a conflict is with, for the page: 「复制」, 「审查 · 撤销」, 标注「通过」.
    fn who(&self, with: &str, us: &str, km: &Keymap) -> String {
        if let Some(name) = with.strip_prefix("标注 整条") {
            return format!("整条标注「{name}」（标注键的大写）");
        }
        if let Some(name) = with.strip_prefix("标注 ") {
            return format!("标注「{name}」");
        }
        if with == "输入框里打字" {
            return "输入框里打的字".into();
        }
        let Some(a) = km.action(with) else { return with.to_string() };
        let scope = with.rsplit_once('.').map_or("", |s| s.0);
        let same = us.rsplit_once('.').is_some_and(|u| u.0 == scope);
        match km.scope(scope) {
            Some(s) if !same => format!("「{} · {}」", s.name, a.name),
            _ => format!("「{}」", a.name),
        }
    }

    fn clash_text(&self, c: &Conflict, km: &Keymap) -> String {
        format!("{} 同时是{}和{}的键", label(&c.key), self.who(&c.action, "", km), self.who(&c.with, "", km))
    }

    /// The other side of a conflict (not the row being changed).
    fn other<'a>(c: &'a Conflict, us: &[String]) -> &'a str {
        if us.contains(&c.action) { &c.with } else { &c.action }
    }

    /// Who the row clashes with, once each; a label's capital is the label (it follows it).
    fn others(with: &[Conflict], us: &[String]) -> Vec<String> {
        let mut out: Vec<String> = with
            .iter()
            .map(|c| {
                let o = Self::other(c, us);
                o.strip_prefix("标注 整条").map_or_else(|| o.to_string(), |n| format!("标注 {n}"))
            })
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// The names the row goes by in conflicts: its action id, or its label's two names.
    fn us(row: &Row, book: &[Code]) -> Vec<String> {
        match row.id.strip_prefix("label:").and_then(|c| book.iter().find(|b| b.code == c)) {
            Some(c) => vec![format!("标注 {}", c.name), format!("标注 整条{}", c.name)],
            None => vec![row.id.clone()],
        }
    }

    fn try_key(&mut self, key: &str, book: &[Code], cx: &mut Ctx) -> Out {
        let rows = self.rows(cx.km, book);
        let Some(row) = rows.get(self.row).cloned() else {
            self.stage = Stage::Browse;
            return Out::Used;
        };
        if key == "ctrl+c" {
            self.note = Some((true, "Ctrl+C 在终端版是退出，不能给别的动作；换一个键".into()));
            return Out::Used;
        }
        if let Some(code) = row.id.strip_prefix("label:") {
            if !(key.chars().count() == 1 && key.chars().all(|c| c.is_ascii_lowercase())) {
                self.note = Some((true, format!("标注键要是一个小写字母（它的大写给整条用），{} 不行", label(key))));
                return Out::Used;
            }
            let mut cand = book.to_vec();
            let Some(c) = cand.iter_mut().find(|c| c.code == code) else { return Out::Used };
            if c.key == key {
                self.stage = Stage::Browse;
                self.note = Some((false, format!("{} 还是 {key}", row.name)));
                return Out::Used;
            }
            c.key = key.to_string();
            let with = self.label_conflicts(book, &cand, cx.km);
            if !with.is_empty() {
                self.stage = Stage::Conflict { key: key.to_string(), with };
                self.note = None;
                return Out::Used;
            }
            self.stage = Stage::Browse;
            self.note = Some(match Self::save_book(&cand, cx) {
                Ok(()) => (false, format!("标注「{}」改成了 {key}，整条是 {}", row.name, key.to_uppercase())),
                Err(e) => (true, e),
            });
            return Out::Changed;
        }
        if row.id == "global.settings"
            && let Some(why) = terminal_cannot(key)
        {
            self.note = Some((true, format!("进设置的键两端都要按得到：{why}；换一个键")));
            return Out::Used;
        }
        let now = cx.km.keys(&row.id).to_vec();
        if now.first().map(String::as_str) == Some(key) {
            self.stage = Stage::Browse;
            self.note = Some((false, format!("{} 还是 {}", row.name, label(key))));
            return Out::Used;
        }
        let mut new = vec![key.to_string()];
        new.extend(now.iter().skip(1).filter(|k| *k != key).cloned());
        let extra = extra_of(book);
        let new_refs: Vec<&str> = new.iter().map(String::as_str).collect();
        match cx.km.bind(&row.id, &new_refs, &refs(&extra)) {
            Ok(()) => {
                self.stage = Stage::Browse;
                self.note = Some(match self.save(cx) {
                    Ok(()) => (false, Self::said(&row.name, key, &new[1..])),
                    Err(e) => (true, e),
                });
                Out::Changed
            }
            Err(with) => {
                self.stage = Stage::Conflict { key: key.to_string(), with };
                self.note = None;
                Out::Used
            }
        }
    }

    /// "下一回合改成了 c", and what the terminal can't send.
    fn said(name: &str, key: &str, rest: &[String]) -> String {
        let mut s = format!("{name}改成了 {}", label(key));
        if let Some(why) = terminal_cannot(key) {
            s += &format!("；终端版收不到这个键（{why}）");
            s += &match rest.first() {
                Some(k) => format!("，终端里还能用 {}", label(k)),
                None => "，终端里就按不到这个动作了".into(),
            };
        }
        s
    }

    /// What a label's new key would clash with: another label's key, or a page key beside it.
    fn label_conflicts(&self, before: &[Code], after: &[Code], km: &Keymap) -> Vec<Conflict> {
        let mut out = Vec::new();
        for (i, a) in after.iter().enumerate() {
            for b in &after[i + 1..] {
                if a.key == b.key && !before.iter().any(|x| x.code == a.code && x.key == a.key) {
                    out.push(Conflict {
                        key: a.key.clone(),
                        action: format!("标注 {}", a.name),
                        with: format!("标注 {}", b.name),
                    });
                } else if a.key == b.key {
                    out.push(Conflict {
                        key: b.key.clone(),
                        action: format!("标注 {}", b.name),
                        with: format!("标注 {}", a.name),
                    });
                }
            }
        }
        let had = km.conflicts(&refs(&extra_of(before)));
        out.extend(km.conflicts(&refs(&extra_of(after))).into_iter().filter(|c| !had.contains(c)));
        out
    }

    /// Enter on a conflict: the row gets the new key, the one it clashed with gets the row's old.
    fn swap(&mut self, key: &str, with: &[Conflict], book: &[Code], cx: &mut Ctx) -> Out {
        let rows = self.rows(cx.km, book);
        let Some(row) = rows.get(self.row).cloned() else { return Out::Used };
        let us = Self::us(&row, book);
        let others = Self::others(with, &us);
        let cant = |s: &mut Center, why: String| {
            s.note = Some((true, format!("{why}；换一个键，或 Esc 放弃")));
            Out::Used
        };
        if others.len() != 1 {
            return cant(self, "它和不止一个键冲突，对换不了".into());
        }
        let other = others[0].clone();
        let label_code = |name: &str| book.iter().find(|c| format!("标注 {}", c.name) == name).map(|c| c.code.clone());
        // The row's key now (what the other side gets).
        let (old, mut cand) = match row.id.strip_prefix("label:") {
            Some(code) => {
                (book.iter().find(|c| c.code == code).map(|c| c.key.clone()).unwrap_or_default(), book.to_vec())
            }
            None => (cx.km.keys(&row.id).first().cloned().unwrap_or_default(), book.to_vec()),
        };
        if let Some(why) = swap_blocked(&other, &old) {
            return cant(self, why);
        }
        let mut binds: Vec<(String, Vec<String>)> = Vec::new();
        // The row's side.
        match row.id.strip_prefix("label:") {
            Some(code) => {
                if let Some(c) = cand.iter_mut().find(|c| c.code == code) {
                    c.key = key.to_string();
                }
            }
            None => {
                let mut new = vec![key.to_string()];
                new.extend(cx.km.keys(&row.id).iter().skip(1).filter(|k| *k != key).cloned());
                binds.push((row.id.clone(), new));
            }
        }
        // The other side.
        let other_name = match label_code(&other) {
            Some(code) => {
                if !(old.chars().count() == 1 && old.chars().all(|c| c.is_ascii_lowercase())) {
                    let w = self.who(&other, &row.id, cx.km);
                    return cant(self, format!("{w}的键要是一个小写字母，{} 给不了它", label(&old)));
                }
                if let Some(c) = cand.iter_mut().find(|c| c.code == code) {
                    c.key = old.clone();
                }
                self.who(&other, &row.id, cx.km)
            }
            None => {
                let theirs: Vec<String> = cx.km.keys(&other).to_vec();
                let mut new: Vec<String> = Vec::new();
                for k in theirs {
                    let k = if k == key { old.clone() } else { k };
                    if !new.contains(&k) {
                        new.push(k);
                    }
                }
                binds.push((other.clone(), new));
                self.who(&other, &row.id, cx.km)
            }
        };
        let extra = extra_of(&cand);
        let changes: Vec<(&str, Vec<String>)> = binds.iter().map(|(a, k)| (a.as_str(), k.clone())).collect();
        let before = cx.km.clone();
        if let Err(c) = cx.km.bind_many(&changes, &refs(&extra)) {
            let t = self.clash_text(&c[0], cx.km);
            return cant(self, format!("对换以后{t}"));
        }
        let left = self.label_conflicts(book, &cand, cx.km);
        let left: Vec<&Conflict> = left.iter().filter(|c| !with.contains(c)).collect();
        if let Some(c) = left.first() {
            *cx.km = before;
            let t = self.clash_text(c, cx.km);
            return cant(self, format!("对换以后{t}"));
        }
        let mut errs = Vec::new();
        if cand != book
            && let Err(e) = Self::save_book(&cand, cx)
        {
            errs.push(e);
        }
        if !binds.is_empty()
            && let Err(e) = self.save(cx)
        {
            errs.push(e);
        }
        self.stage = Stage::Browse;
        self.note = Some(if errs.is_empty() {
            (false, format!("{}改成了 {}，{}改成了 {}", row.name, label(key), other_name, label(&old)))
        } else {
            (true, errs.join("；"))
        });
        Out::Changed
    }

    /// Delete: the row back to its default key.
    fn reset_row(&mut self, book: &[Code], cx: &mut Ctx) -> Out {
        let rows = self.rows(cx.km, book);
        let Some(row) = rows.get(self.row).cloned() else { return Out::Used };
        if row.fixed {
            self.note = Some((true, format!("「{}」的键是固定的", row.name)));
            return Out::Used;
        }
        if !row.changed {
            self.note = Some((false, format!("{}本来就是默认的键", row.name)));
            return Out::Used;
        }
        if let Some(code) = row.id.strip_prefix("label:") {
            let Some(def) = default_codebook().into_iter().find(|c| c.code == code) else {
                self.note = Some((false, "你自己加的标注没有默认键".into()));
                return Out::Used;
            };
            let mut cand = book.to_vec();
            if let Some(c) = cand.iter_mut().find(|c| c.code == code) {
                c.key = def.key.clone();
            }
            let with = self.label_conflicts(book, &cand, cx.km);
            if let Some(c) = with.first() {
                let us = Self::us(&row, book);
                let w = self.who(Self::other(c, &us), &row.id, cx.km);
                self.note = Some((true, format!("默认的 {} 现在是{w}的键，先改那一个", def.key)));
                return Out::Used;
            }
            self.note = Some(match Self::save_book(&cand, cx) {
                Ok(()) => (false, format!("标注「{}」回到默认 {}", row.name, def.key)),
                Err(e) => (true, e),
            });
            return Out::Changed;
        }
        match cx.km.bind(&row.id, &[], &refs(&extra_of(book))) {
            Ok(()) => {
                let k = cx.km.hint(&row.id);
                self.note = Some(match self.save(cx) {
                    Ok(()) => (false, format!("{}回到默认 {k}", row.name)),
                    Err(e) => (true, e),
                });
                Out::Changed
            }
            Err(c) => {
                let w = self.who(Self::other(&c[0], std::slice::from_ref(&row.id)), &row.id, cx.km);
                self.note = Some((true, format!("默认的 {} 现在是{w}的键，先改那一个", label(&c[0].key))));
                Out::Used
            }
        }
    }

    /// What the app draws.
    pub fn vm(&self, km: &Keymap, book: &[Code]) -> CenterVm {
        let gs = groups(km);
        let groups_vm: Vec<GroupVm> = gs
            .iter()
            .map(|g| {
                let rows = group_rows(km, g, book);
                GroupVm {
                    id: g.id.clone(),
                    name: g.name.clone(),
                    count: rows.len(),
                    changed: rows.iter().filter(|r| r.changed).count(),
                }
            })
            .collect();
        let rows = self.rows(km, book);
        let changed = groups_vm.iter().map(|g| g.changed).sum::<usize>();
        let searching = !self.query.trim().is_empty();
        let g = gs.get(self.group);
        let (heading, heading_sub) = if searching {
            (format!("搜「{}」", self.query.trim()), format!("找到 {} 个", rows.len()))
        } else if g.is_some_and(|g| g.id == LABELS) {
            ("标注键".into(), format!("{} 个标注；在阅读器里标一步，大写标整条，审查队列里也用大写", rows.len()))
        } else {
            let more: Vec<String> = {
                let mut seen: Vec<String> = Vec::new();
                for r in &rows {
                    if !r.sub.is_empty() && !seen.contains(&r.sub) {
                        seen.push(r.sub.clone());
                    }
                }
                seen
            };
            let sub = if more.is_empty() {
                format!("{} 个动作", rows.len())
            } else {
                format!("{} 个动作，分 {} 节", rows.len(), more.len() + 1)
            };
            (g.map(|g| g.name.clone()).unwrap_or_default(), sub)
        };
        let row = rows.get(self.row);
        let (mut pressed, mut old, mut conflict, mut conflict_sub) = (None, None, None, None);
        if let (Stage::Conflict { key, with }, Some(r)) = (&self.stage, row) {
            let us = Self::us(r, book);
            let o = with.first().map(|c| Self::other(c, &us).to_string()).unwrap_or_default();
            let was = r.keys.first().cloned().unwrap_or_default();
            pressed = Some(label(key));
            old = Some(was.clone());
            let w = self.who(&o, &r.id, km);
            conflict = Some(if o == "输入框里打字" {
                format!("{} 在这里是打字（光标在输入框里），不能当键", label(key))
            } else {
                format!("{} 已经是{w}的键", label(key))
            });
            let others = Self::others(with, &us);
            let now = match r.id.strip_prefix("label:") {
                Some(code) => book.iter().find(|c| c.code == code).map(|c| c.key.clone()).unwrap_or_default(),
                None => km.keys(&r.id).first().cloned().unwrap_or_default(),
            };
            let swappable = others.len() == 1 && swap_blocked(&others[0], &now).is_none();
            conflict_sub = Some(if swappable {
                format!(
                    "Enter 两个对换：{}用 {}，{w}改用 {was}　·　或者按另一个键　·　Esc 放弃，还是 {was}",
                    r.name,
                    label(key)
                )
            } else {
                format!("换一个键，或 Esc 放弃（还是 {was}）")
            });
        }
        let stage = match self.stage {
            Stage::Browse => "browse",
            Stage::Search => "search",
            Stage::Capture => "capture",
            Stage::Conflict { .. } => "conflict",
            Stage::ResetAll => "reset_all",
        };
        let hints: Vec<(String, String)> = match self.stage {
            Stage::Browse | Stage::ResetAll => km.hints(&[
                ("settings.keys.down/settings.keys.up", "选"),
                ("settings.keys.next_group", "换一组"),
                ("settings.keys.edit", "改这个键"),
                ("settings.keys.reset", "恢复默认"),
                ("settings.keys.reset_all", "全部恢复默认"),
                ("settings.keys.search", "搜"),
                ("settings.keys.back", if searching { "清掉搜索" } else { "回设置" }),
            ]),
            Stage::Search => {
                let mut h = vec![("".to_string(), "打字只是打字".to_string())];
                h.extend(km.hints(&[
                    ("settings.keys.search.down/settings.keys.search.up", "选"),
                    ("settings.keys.search.done", "到列表里"),
                    ("settings.keys.search.clear", "清掉搜索"),
                ]));
                h
            }
            Stage::Capture => {
                vec![("".into(), "按新键".into()), (km.hint("settings.keys.capture.cancel"), "放弃".into())]
            }
            Stage::Conflict { .. } => vec![
                (km.hint("settings.keys.conflict.swap"), "两个对换".into()),
                ("".into(), "或者按另一个键".into()),
                (km.hint("settings.keys.conflict.give_up"), "放弃".into()),
            ],
        };
        let help = hints
            .iter()
            .map(|(k, w)| if k.is_empty() { w.clone() } else { format!("{k} {w}") })
            .collect::<Vec<_>>()
            .join("   ");
        CenterVm {
            sub: format!("所有按键在一张表里，两端一起生效 · 改过 {changed} 个"),
            groups: groups_vm,
            group: self.group,
            query: self.query.clone(),
            stage,
            heading,
            heading_sub,
            row: self.row.min(rows.len().saturating_sub(1)),
            rows,
            pressed,
            old,
            conflict,
            conflict_sub,
            note: self.note.as_ref().map(|(bad, text)| NoteVm { bad: *bad, text: text.clone() }),
            hints,
            help,
            searching,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GroupVm {
    pub id: String,
    pub name: String,
    pub count: usize,
    /// Keys changed in it.
    pub changed: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NoteVm {
    pub bad: bool,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CenterVm {
    /// "所有按键在一张表里，两端一起生效 · 改过 1 个".
    pub sub: String,
    pub groups: Vec<GroupVm>,
    pub group: usize,
    pub query: String,
    /// "browse", "search", "capture", "conflict", "reset_all".
    pub stage: &'static str,
    /// "阅读器", or "搜「复制」".
    pub heading: String,
    /// "44 个动作，分 14 节".
    pub heading_sub: String,
    pub rows: Vec<Row>,
    pub row: usize,
    /// In a conflict: the key pressed and the row's key now.
    pub pressed: Option<String>,
    pub old: Option<String>,
    /// "c 已经是「复制」的键".
    pub conflict: Option<String>,
    /// "Enter 两个对换：…　·　Esc 放弃，还是 ]".
    pub conflict_sub: Option<String>,
    pub note: Option<NoteVm>,
    /// The foot: (keys, what); keys empty for a plain line.
    pub hints: Vec<(String, String)>,
    /// The same as one line (the terminal's foot).
    pub help: String,
    /// A search is on (the rows are what it found).
    pub searching: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Keymap) {
        (tempfile::tempdir().unwrap(), Keymap::builtin())
    }

    fn press(c: &mut Center, km: &mut Keymap, dir: &Path, keys: &[&str]) -> Out {
        let (config, data) = (dir.join("config"), dir.join("index"));
        let mut out = Out::Used;
        for k in keys {
            let mut cx = Ctx { km, config: Some(&config), data: &data };
            // As the apps do: through the table, except while it waits for a new key.
            let k = if c.raw() { k.to_string() } else { cx.km.translate(&[c.scope()], k).unwrap_or_default() };
            out = c.key(&k, &mut cx);
        }
        out
    }

    fn row_at(c: &mut Center, km: &Keymap, dir: &Path, id: &str) {
        let book = crate::labels::codebook(&dir.join("index"));
        c.row = c.rows(km, &book).iter().position(|r| r.id == id).unwrap();
    }

    #[test]
    fn groups_cover_every_action_once() {
        let km = Keymap::builtin();
        let gs = groups(&km);
        let names: Vec<&str> = gs.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names.first(), Some(&"换页和列表"));
        assert_eq!(names.last(), Some(&"标注键"));
        let all: usize = km.scopes().iter().map(|s| s.actions.len()).sum();
        let book = default_codebook();
        let rows: usize = gs
            .iter()
            .map(|g| {
                group_rows(&km, g, &book)
                    .iter()
                    .filter(|r| !r.id.starts_with("fixed:") && !r.id.starts_with("label:"))
                    .count()
            })
            .sum();
        assert_eq!(rows, all);
        let reader = gs.iter().find(|g| g.id == "reader").unwrap();
        assert_eq!(reader.scopes[0], "reader");
        let ds = gs.iter().find(|g| g.id == "datasets").unwrap();
        assert_eq!(&ds.scopes[..4], ["datasets", "tasks", "group", "compare"]);
        // The table's own keys are fixed.
        let set = group_rows(&km, gs.iter().find(|g| g.id == "settings").unwrap(), &book);
        assert!(set.iter().filter(|r| r.id.starts_with("settings.keys.")).all(|r| r.fixed));
        assert!(set.iter().filter(|r| r.id == "settings.rebuild").all(|r| !r.fixed));
    }

    #[test]
    fn a_new_key_a_conflict_a_swap_and_back_to_the_defaults() {
        let (dir, mut km) = setup();
        let mut c = Center::on_group(&km, "reader");
        row_at(&mut c, &km, dir.path(), "reader.next_turn");
        // c is 复制's: said on the spot; Enter swaps.
        press(&mut c, &mut km, dir.path(), &["enter"]);
        assert_eq!(c.stage, Stage::Capture);
        assert!(c.raw());
        press(&mut c, &mut km, dir.path(), &["shift", "c"]);
        let book = default_codebook();
        let vm = c.vm(&km, &book);
        assert_eq!(vm.stage, "conflict");
        assert_eq!(vm.conflict.as_deref(), Some("c 已经是「复制」的键"));
        assert!(
            vm.conflict_sub.as_deref().unwrap().starts_with("Enter 两个对换：下一回合用 c，「复制」改用 ]"),
            "{vm:?}"
        );
        let o = press(&mut c, &mut km, dir.path(), &["enter"]);
        assert_eq!(o, Out::Changed, "{:?} {:?}", c.note, c.stage);
        assert_eq!(km.keys("reader.next_turn"), ["c"]);
        assert_eq!(km.keys("reader.copy_menu"), ["]"]);
        assert!(c.note.as_ref().unwrap().1.contains("下一回合改成了 c"));
        // Saved: the other app reads the same.
        let (back, _) = Keymap::load(Some(&dir.path().join("config")));
        assert_eq!(back.keys("reader.copy_menu"), ["]"]);
        assert_eq!(c.vm(&km, &book).sub, "所有按键在一张表里，两端一起生效 · 改过 2 个");

        // A free key just takes; the alternates stay (j and ↓).
        let mut c = Center::on_group(&km, "nav");
        row_at(&mut c, &km, dir.path(), "list.down");
        press(&mut c, &mut km, dir.path(), &["enter", "J"]);
        assert_eq!(km.keys("list.down"), ["J", "down"]);
        // A key the terminal can't tell apart: taken, and said.
        row_at(&mut c, &km, dir.path(), "list.up");
        press(&mut c, &mut km, dir.path(), &["enter", "ctrl+i"]);
        assert_eq!(km.keys("list.up"), ["ctrl+i", "up"]);
        assert!(c.note.as_ref().unwrap().1.contains("终端版收不到这个键"), "{:?}", c.note);
        // Esc while waiting: nothing changes.
        row_at(&mut c, &km, dir.path(), "global.home");
        press(&mut c, &mut km, dir.path(), &["enter", "escape"]);
        assert_eq!((km.keys("global.home"), &c.stage), (&["h".to_string()][..], &Stage::Browse));
        // The way into 设置 has to work in both apps.
        row_at(&mut c, &km, dir.path(), "global.settings");
        press(&mut c, &mut km, dir.path(), &["enter", "ctrl+m"]);
        assert_eq!(km.keys("global.settings"), [","]);
        assert!(c.note.as_ref().unwrap().1.starts_with("进设置的键两端都要按得到"));
        press(&mut c, &mut km, dir.path(), &["escape"]);

        // Delete: one row back; R twice: all of them.
        row_at(&mut c, &km, dir.path(), "list.down");
        press(&mut c, &mut km, dir.path(), &["delete"]);
        assert_eq!(km.keys("list.down"), ["j", "down"]);
        press(&mut c, &mut km, dir.path(), &["R"]);
        assert_eq!(c.stage, Stage::ResetAll);
        assert_eq!(press(&mut c, &mut km, dir.path(), &["R"]), Out::Changed);
        assert!(km.changed().is_empty());
        assert!(!dir.path().join("config/keys.json").exists());
    }

    #[test]
    fn fixed_keys_and_a_typing_box_are_refused() {
        let (dir, mut km) = setup();
        let mut c = Center::on_group(&km, "settings");
        row_at(&mut c, &km, dir.path(), "settings.keys.reset_all");
        press(&mut c, &mut km, dir.path(), &["enter"]);
        assert_eq!(c.stage, Stage::Browse);
        assert!(c.note.as_ref().unwrap().1.contains("固定"));
        // Ctrl+C is the terminal's.
        row_at(&mut c, &km, dir.path(), "settings.rebuild");
        press(&mut c, &mut km, dir.path(), &["enter", "ctrl+c"]);
        assert_eq!(c.stage, Stage::Capture);
        assert!(c.note.as_ref().unwrap().1.starts_with("Ctrl+C"));
        press(&mut c, &mut km, dir.path(), &["escape"]);
        // The way into 设置 is not given a key the terminal app never gets.
        let mut c = Center::on_group(&km, "nav");
        row_at(&mut c, &km, dir.path(), "global.settings");
        press(&mut c, &mut km, dir.path(), &["enter", "ctrl+i"]);
        assert_eq!(c.stage, Stage::Capture);
        assert!(c.note.as_ref().unwrap().1.contains("两端都要按得到"), "{:?}", c.note);
        press(&mut c, &mut km, dir.path(), &["escape"]);
        assert_eq!(km.keys("global.settings"), [",".to_string()]);
        // Nor by a swap: 上一个 on Ctrl+I, then , for it; Enter can't give , 's place Ctrl+I.
        row_at(&mut c, &km, dir.path(), "list.up");
        press(&mut c, &mut km, dir.path(), &["enter", "ctrl+i", "enter", ","]);
        assert!(matches!(c.stage, Stage::Conflict { .. }), "{:?}", c.stage);
        assert!(!c.vm(&km, &default_codebook()).conflict_sub.unwrap().starts_with("Enter 两个对换"));
        press(&mut c, &mut km, dir.path(), &["enter"]);
        assert!(c.note.as_ref().unwrap().1.contains("两端都要按得到"), "{:?}", c.note);
        assert_eq!(km.keys("global.settings"), [",".to_string()]);
        press(&mut c, &mut km, dir.path(), &["escape", "delete"]);
        // A fixed key does not move in a swap either: R is the table's 全部恢复默认.
        row_at(&mut c, &km, dir.path(), "global.datasets");
        press(&mut c, &mut km, dir.path(), &["enter", "R"]);
        assert!(matches!(c.stage, Stage::Conflict { .. }), "{:?}", c.stage);
        press(&mut c, &mut km, dir.path(), &["enter"]);
        assert!(c.note.as_ref().unwrap().1.contains("固定"), "{:?}", c.note);
        assert_eq!(km.keys("settings.keys.reset_all"), ["R".to_string()]);
        assert_eq!(km.keys("global.datasets"), ["d".to_string()]);
        press(&mut c, &mut km, dir.path(), &["escape"]);
        // A letter in a text box is typing: a conflict that can't be swapped.
        let mut c = Center::on_group(&km, "sessions");
        row_at(&mut c, &km, dir.path(), "sessions.clear");
        press(&mut c, &mut km, dir.path(), &["enter", "q"]);
        let vm = c.vm(&km, &default_codebook());
        assert_eq!(vm.conflict.as_deref(), Some("q 在这里是打字（光标在输入框里），不能当键"));
        press(&mut c, &mut km, dir.path(), &["enter"]);
        assert!(matches!(c.stage, Stage::Conflict { .. }));
        assert!(km.changed().is_empty());
    }

    #[test]
    fn label_keys_live_in_the_label_table_and_meet_the_page_keys() {
        let (dir, mut km) = setup();
        let data = dir.path().join("index");
        let mut c = Center::on_group(&km, LABELS);
        row_at(&mut c, &km, dir.path(), "label:pass");
        // y is free in the reader: the label table has it now, and its capital.
        press(&mut c, &mut km, dir.path(), &["enter", "y"]);
        let book = crate::labels::codebook(&data);
        assert_eq!(book.iter().find(|b| b.code == "pass").unwrap().key, "y");
        assert!(km.changed().is_empty());
        let rows = c.rows(&km, &book);
        assert_eq!(rows[0].keys, ["y", "Y"]);
        assert_eq!(rows[0].was, "默认 g");
        // A capital is refused; c is the reader's 复制: swapped, 复制 gets y.
        press(&mut c, &mut km, dir.path(), &["enter", "C"]);
        assert!(c.note.as_ref().unwrap().1.starts_with("标注键要是一个小写字母"));
        press(&mut c, &mut km, dir.path(), &["c"]);
        let vm = c.vm(&km, &book);
        assert_eq!(vm.conflict.as_deref(), Some("c 已经是「阅读器 · 复制」的键"));
        assert_eq!(press(&mut c, &mut km, dir.path(), &["enter"]), Out::Changed);
        let book = crate::labels::codebook(&data);
        assert_eq!(book.iter().find(|b| b.code == "pass").unwrap().key, "c");
        assert_eq!(km.keys("reader.copy_menu"), ["y"]);
        // Two labels on one key: swapped too.
        press(&mut c, &mut km, dir.path(), &["enter", "b"]);
        press(&mut c, &mut km, dir.path(), &["enter"]);
        let book = crate::labels::codebook(&data);
        let key = |code: &str| book.iter().find(|b| b.code == code).unwrap().key.clone();
        assert_eq!((key("pass"), key("fail")), ("b".to_string(), "c".to_string()));
        // Delete: back to g (free again).
        press(&mut c, &mut km, dir.path(), &["delete"]);
        let book = crate::labels::codebook(&data);
        assert_eq!(book.iter().find(|b| b.code == "pass").unwrap().key, "g");
    }

    #[test]
    fn search_finds_by_name_page_or_key() {
        let (dir, mut km) = setup();
        let mut c = Center::new();
        press(&mut c, &mut km, dir.path(), &["/"]);
        assert!(c.typing());
        c.type_text("复制");
        let book = default_codebook();
        let vm = c.vm(&km, &book);
        assert!(vm.rows.iter().any(|r| r.id == "reader.copy_menu"), "{:?}", vm.rows);
        assert_eq!(vm.heading, "搜「复制」");
        c.set_query("M");
        let ids: Vec<String> = c.rows(&km, &book).into_iter().map(|r| r.id).collect();
        assert!(ids.contains(&"reader.note_all".to_string()) && ids.contains(&"review.note".to_string()));
        assert!(!ids.contains(&"reader.note".to_string()));
        // Enter: into the list; Esc there clears the search; again: back to 设置.
        press(&mut c, &mut km, dir.path(), &["enter"]);
        assert_eq!(c.stage, Stage::Browse);
        assert_eq!(press(&mut c, &mut km, dir.path(), &["escape"]), Out::Used);
        assert!(c.query.is_empty());
        assert_eq!(press(&mut c, &mut km, dir.path(), &["escape"]), Out::Leave);
        // A page key is not the table's.
        assert_eq!(press(&mut c, &mut km, dir.path(), &["h"]), Out::Unused);
    }
}
