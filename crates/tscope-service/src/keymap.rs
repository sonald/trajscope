//! 快捷键表 (design/v4/IMPLEMENT.md 快捷键中心): every key of both front ends, by scope, from
//! `shared/keys.toml`, with the keys you changed (`keys.json` in the config folder) on top.
//!
//! A front end names the scopes it is in now (the page, the box that has focus, the dialog
//! on top, innermost first) and [`Keymap::translate`] turns the key pressed into the action's
//! standard key (its first default), which is what the handlers match on. A default key that
//! you moved to another key no longer does anything there; keys the table does not know (typed
//! text, label keys) pass through unchanged.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Serialize;

pub const BUILTIN: &str = include_str!("../../../shared/keys.toml");

/// The file in the config folder with the keys you changed.
pub const FILE: &str = "keys.json";

#[derive(Clone, Debug, Serialize)]
pub struct ActionDef {
    /// `scope.name`, e.g. `reader.next_turn`.
    pub id: String,
    pub name: String,
    pub defaults: Vec<String>,
    /// Covers the outer scope's same key on purpose.
    pub over: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Scope {
    pub id: String,
    pub name: String,
    pub parent: Option<String>,
    /// A text box has the keys: typed characters are text.
    pub typing: bool,
    pub actions: Vec<ActionDef>,
}

/// Two actions that a key would reach in the same place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Conflict {
    pub key: String,
    /// The action being checked, and the one it collides with.
    pub action: String,
    pub with: String,
}

#[derive(Clone, Debug)]
pub struct Keymap {
    scopes: Vec<Scope>,
    index: HashMap<String, usize>,
    /// Keys you set, by action id; only the ones that differ from the defaults.
    user: BTreeMap<String, Vec<String>>,
    /// Keys that cannot be changed, and what they do.
    pub fixed: Vec<(String, String)>,
}

/// A key's name as both front ends give it: the terminal's `" "` is `space`.
pub fn normalize(k: &str) -> String {
    match k {
        " " => "space".into(),
        "esc" => "escape".into(),
        "return" => "enter".into(),
        _ => k.to_string(),
    }
}

/// Why a terminal cannot send this key apart from another, if it cannot.
pub fn terminal_cannot(k: &str) -> Option<&'static str> {
    match k {
        "ctrl+i" => Some("终端里 Ctrl+I 就是 Tab"),
        "ctrl+m" => Some("终端里 Ctrl+M 就是 Enter"),
        "ctrl+h" | "ctrl+backspace" => Some("很多终端里这个键就是 Backspace"),
        "ctrl+j" | "shift+enter" | "ctrl+enter" | "alt+enter" => Some("很多终端里这个键就是换行"),
        "ctrl+[" => Some("终端里 Ctrl+[ 就是 Esc"),
        _ if k.starts_with("alt+") || k.starts_with("ctrl+shift+") || k.starts_with("ctrl+alt+") => {
            Some("终端版现在分不出这个组合键")
        }
        _ => None,
    }
}

/// How a key is written in hints, help and settings: `Enter`, `Esc`, `↑`, `Ctrl+E`, `j`.
pub fn label(k: &str) -> String {
    let named = |s: &str| -> Option<&'static str> {
        Some(match s {
            "enter" => "Enter",
            "escape" => "Esc",
            "tab" => "Tab",
            "shift+tab" => "Shift+Tab",
            "backspace" => "Backspace",
            "delete" => "Delete",
            "up" => "↑",
            "down" => "↓",
            "left" => "←",
            "right" => "→",
            "home" => "Home",
            "end" => "End",
            "pageup" => "PgUp",
            "pagedown" => "PgDn",
            "space" => "Space",
            _ => return None,
        })
    };
    if let Some(n) = named(k) {
        return n.into();
    }
    if let Some(rest) = k.strip_prefix("ctrl+") {
        let rest = named(rest).map(str::to_string).unwrap_or_else(|| rest.to_uppercase());
        return format!("Ctrl+{rest}");
    }
    if let Some(n) = k.strip_prefix('f').filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
        return format!("F{n}");
    }
    k.to_string()
}

/// A key that types a character (it can't be a key in a text box).
pub fn types_text(k: &str) -> bool {
    k == "space" || k.chars().count() == 1
}

impl Keymap {
    /// The built-in table. It is checked by the tests; a broken one is a build error there.
    pub fn builtin() -> Keymap {
        Keymap::parse(BUILTIN).expect("shared/keys.toml")
    }

    pub fn parse(text: &str) -> Result<Keymap, String> {
        let v: toml::Value = toml::from_str(text).map_err(|e| e.to_string())?;
        let table = v.get("scope").and_then(|t| t.as_table()).ok_or("keys.toml: no [scope] tables")?;
        let mut scopes = Vec::new();
        for (id, s) in table {
            let name = s.get("name").and_then(|n| n.as_str()).ok_or_else(|| format!("{id}: no name"))?;
            let parent = s.get("parent").and_then(|p| p.as_str()).map(str::to_string);
            let typing = s.get("typing").and_then(|t| t.as_bool()).unwrap_or(false);
            let mut actions = Vec::new();
            if let Some(acts) = s.get("actions").and_then(|a| a.as_table()) {
                for (aid, a) in acts {
                    let keys = a
                        .get("keys")
                        .and_then(|k| k.as_array())
                        .ok_or_else(|| format!("{id}.{aid}: no keys"))?
                        .iter()
                        .map(|k| k.as_str().map(normalize).ok_or_else(|| format!("{id}.{aid}: a key is not a string")))
                        .collect::<Result<Vec<_>, _>>()?;
                    if keys.is_empty() {
                        return Err(format!("{id}.{aid}: no keys"));
                    }
                    actions.push(ActionDef {
                        id: format!("{id}.{aid}"),
                        name: a.get("name").and_then(|n| n.as_str()).unwrap_or(aid).to_string(),
                        defaults: keys,
                        over: a.get("over").and_then(|o| o.as_bool()).unwrap_or(false),
                    });
                }
            }
            scopes.push(Scope { id: id.clone(), name: name.to_string(), parent, typing, actions });
        }
        let index: HashMap<String, usize> = scopes.iter().enumerate().map(|(i, s)| (s.id.clone(), i)).collect();
        for s in &scopes {
            if let Some(p) = &s.parent
                && !index.contains_key(p)
            {
                return Err(format!("{}: parent {p} is not a scope", s.id));
            }
        }
        let fixed = v
            .get("fixed")
            .and_then(|f| f.as_table())
            .map(|t| t.iter().map(|(k, d)| (k.clone(), d.as_str().unwrap_or_default().to_string())).collect())
            .unwrap_or_default();
        Ok(Keymap { scopes, index, user: BTreeMap::new(), fixed })
    }

    /// The table with the keys you changed, from `config/keys.json`. A file that can't be read
    /// is reported and left out; actions it names that the table does not have are skipped.
    pub fn load(config: Option<&Path>) -> (Keymap, Option<String>) {
        let mut km = Keymap::builtin();
        let Some(path) = config.map(|c| c.join(FILE)) else { return (km, None) };
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (km, None),
            Err(e) => return (km, Some(format!("读不了 {}：{e}", path.display()))),
        };
        let parsed: Result<BTreeMap<String, Vec<String>>, _> =
            serde_json::from_str::<serde_json::Value>(&text).map_err(|e| e.to_string()).and_then(|v| {
                serde_json::from_value(v.get("keys").cloned().unwrap_or_default()).map_err(|e| e.to_string())
            });
        match parsed {
            Ok(user) => {
                for (action, keys) in user {
                    if km.action(&action).is_some() {
                        km.user.insert(action, keys.iter().map(|k| normalize(k)).collect());
                    }
                }
                (km, None)
            }
            Err(e) => (km, Some(format!("{} 的格式不对，用默认的按键：{e}", path.display()))),
        }
    }

    /// When `config/keys.json` was last written (None: there is none): a front end reads the
    /// table again when this changes, so a key changed in the other app works here too.
    pub fn stamp(config: Option<&Path>) -> Option<std::time::SystemTime> {
        std::fs::metadata(config?.join(FILE)).and_then(|m| m.modified()).ok()
    }

    /// Write the keys you changed to `config/keys.json` (nothing changed: the file goes).
    pub fn save(&self, config: &Path) -> Result<PathBuf> {
        let path = config.join(FILE);
        if self.user.is_empty() {
            match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => return Ok(path),
            }
        }
        std::fs::create_dir_all(config).with_context(|| format!("建不了 {}", config.display()))?;
        let body = serde_json::json!({ "version": 1, "keys": self.user });
        let tmp = path.with_extension("json.part");
        std::fs::write(&tmp, serde_json::to_string_pretty(&body)? + "\n")?;
        std::fs::rename(&tmp, &path)?;
        Ok(path)
    }

    pub fn scopes(&self) -> &[Scope] {
        &self.scopes
    }

    pub fn scope(&self, id: &str) -> Option<&Scope> {
        self.index.get(id).map(|&i| &self.scopes[i])
    }

    pub fn action(&self, id: &str) -> Option<&ActionDef> {
        let (scope, _) = id.rsplit_once('.')?;
        self.scope(scope)?.actions.iter().find(|a| a.id == id)
    }

    /// The keys an action has now: yours, else its defaults.
    pub fn keys(&self, action: &str) -> &[String] {
        if let Some(k) = self.user.get(action) {
            return k;
        }
        self.action(action).map_or(&[], |a| &a.defaults)
    }

    /// The first key of an action, written for a hint (`Enter`, `j`).
    pub fn hint(&self, action: &str) -> String {
        self.keys(action).first().map(|k| label(k)).unwrap_or_default()
    }

    /// A hint line's keys, each as the table has it now: `"reader.down/reader.up"` → `j/k`,
    /// `"reader.prev_turn reader.next_turn"` → `[ ]`, `"reader.show_overview–reader.show_raw"`
    /// → `1–4`. Returns `[keys, what]` pairs.
    pub fn hints(&self, items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(actions, what)| {
                let mut keys = String::new();
                let mut word = String::new();
                for c in actions.chars().chain(std::iter::once('\0')) {
                    if matches!(c, '/' | ' ' | '–' | '\0') {
                        if !word.is_empty() {
                            let k = self.hint(&word);
                            keys.push_str(if k == "Space" { "空格" } else { &k });
                            word.clear();
                        }
                        if c != '\0' {
                            keys.push(c);
                        }
                    } else {
                        word.push(c);
                    }
                }
                (keys, what.to_string())
            })
            .collect()
    }

    pub fn changed(&self) -> &BTreeMap<String, Vec<String>> {
        &self.user
    }

    /// The scopes named and every scope outside them, innermost first, each once.
    fn chain(&self, scopes: &[&str]) -> Vec<&Scope> {
        let mut out: Vec<&Scope> = Vec::new();
        for id in scopes {
            let mut at = self.scope(id);
            while let Some(s) = at {
                if !out.iter().any(|o| o.id == s.id) {
                    out.push(s);
                }
                at = s.parent.as_deref().and_then(|p| self.scope(p));
            }
        }
        out
    }

    /// Every key the scopes (and the ones around them) have now.
    pub fn keys_in(&self, scopes: &[&str]) -> Vec<String> {
        self.chain(scopes).iter().flat_map(|s| &s.actions).flat_map(|a| self.keys(&a.id).to_vec()).collect()
    }

    /// The key a handler should see for `key` pressed in `scopes`: the standard key of the
    /// action it is bound to; None when it was an action's default that you moved elsewhere.
    pub fn translate(&self, scopes: &[&str], key: &str) -> Option<String> {
        let key = normalize(key);
        let chain = self.chain(scopes);
        for s in &chain {
            for a in &s.actions {
                if self.keys(&a.id).contains(&key) {
                    return Some(a.defaults[0].clone());
                }
            }
        }
        let moved = chain.iter().flat_map(|s| &s.actions).any(|a| a.defaults.contains(&key));
        // In a text box a moved letter is still a letter.
        let typing = chain.first().is_some_and(|s| s.typing) && types_text(&key);
        if moved && !typing { None } else { Some(key) }
    }

    /// What the scopes' keys do, for help and hints: (key labels, action name), outermost last.
    pub fn help(&self, scopes: &[&str]) -> Vec<(String, Vec<(String, String)>)> {
        self.chain(scopes)
            .iter()
            .map(|s| {
                let rows = s
                    .actions
                    .iter()
                    .map(|a| {
                        (self.keys(&a.id).iter().map(|k| label(k)).collect::<Vec<_>>().join(" / "), a.name.clone())
                    })
                    .collect();
                (s.name.clone(), rows)
            })
            .collect()
    }

    /// Every place a key reaches two actions: twice in one scope, or a scope's key that an outer
    /// scope has too (unless the inner action covers it on purpose); a letter in a text box.
    /// `extra` adds keys of the scopes' own that are not in the table (the label keys).
    pub fn conflicts(&self, extra: &[(&str, &str, &str)]) -> Vec<Conflict> {
        let keys_of = |s: &Scope| -> Vec<(String, String, bool)> {
            let mut v: Vec<(String, String, bool)> = s
                .actions
                .iter()
                .flat_map(|a| self.keys(&a.id).iter().map(move |k| (k.clone(), a.id.clone(), a.over)))
                .collect();
            v.extend(
                extra
                    .iter()
                    .filter(|(sc, _, _)| *sc == s.id)
                    .map(|(_, k, name)| (normalize(k), format!("标注 {name}"), false)),
            );
            v
        };
        let mut out = Vec::new();
        for s in &self.scopes {
            let own = keys_of(s);
            for (i, (k, id, over)) in own.iter().enumerate() {
                if s.typing && types_text(k) {
                    out.push(Conflict { key: k.clone(), action: id.clone(), with: "输入框里打字".into() });
                }
                for (k2, id2, _) in &own[i + 1..] {
                    if k2 == k && id2 != id {
                        out.push(Conflict { key: k.clone(), action: id.clone(), with: id2.clone() });
                    }
                }
                if *over {
                    continue;
                }
                for outer in self.chain(&[s.id.as_str()]).iter().skip(1) {
                    for (k2, id2, _) in keys_of(outer) {
                        if k2 == *k {
                            out.push(Conflict { key: k.clone(), action: id.clone(), with: id2 });
                        }
                    }
                }
            }
        }
        out
    }

    /// Give an action these keys (empty: back to its defaults). Refused, and nothing changed,
    /// when one of them would reach another action in the same place.
    pub fn bind(&mut self, action: &str, keys: &[&str], extra: &[(&str, &str, &str)]) -> Result<(), Vec<Conflict>> {
        let Some(a) = self.action(action) else {
            return Err(vec![Conflict {
                key: String::new(), action: action.into(), with: "没有这个动作".into()
            }]);
        };
        let keys: Vec<String> = keys.iter().map(|k| normalize(k)).collect();
        let before = self.user.clone();
        let mine = |c: &Conflict| c.action == action || c.with == action;
        let had: Vec<Conflict> = self.conflicts(extra).into_iter().filter(mine).collect();
        if keys.is_empty() || keys == a.defaults {
            self.user.remove(action);
        } else {
            self.user.insert(action.into(), keys);
        }
        let now: Vec<Conflict> = self.conflicts(extra).into_iter().filter(|c| mine(c) && !had.contains(c)).collect();
        if now.is_empty() {
            Ok(())
        } else {
            self.user = before;
            Err(now)
        }
    }

    /// Give several actions their keys at once (a swap): all or nothing, refused when one of the
    /// keys would reach another action in the same place. An empty list: back to the defaults.
    pub fn bind_many(
        &mut self,
        changes: &[(&str, Vec<String>)],
        extra: &[(&str, &str, &str)],
    ) -> Result<(), Vec<Conflict>> {
        let before = self.user.clone();
        let touched = |c: &Conflict| changes.iter().any(|(a, _)| c.action == *a || c.with == *a);
        let had: Vec<Conflict> = self.conflicts(extra).into_iter().filter(touched).collect();
        for (action, keys) in changes {
            let Some(a) = self.action(action) else {
                self.user = before;
                return Err(vec![Conflict {
                    key: String::new(),
                    action: action.to_string(),
                    with: "没有这个动作".into(),
                }]);
            };
            let keys: Vec<String> = keys.iter().map(|k| normalize(k)).collect();
            if keys.is_empty() || keys == a.defaults {
                self.user.remove(*action);
            } else {
                self.user.insert(action.to_string(), keys);
            }
        }
        let now: Vec<Conflict> = self.conflicts(extra).into_iter().filter(|c| touched(c) && !had.contains(c)).collect();
        if now.is_empty() {
            Ok(())
        } else {
            self.user = before;
            Err(now)
        }
    }

    /// Every action back to its default keys.
    pub fn reset_all(&mut self) {
        self.user.clear();
    }

    /// The whole table for a front end to show (the 快捷键 section) or to make hints from:
    /// scope by scope, each action with its keys now.
    pub fn view(&self) -> serde_json::Value {
        serde_json::json!({
            "scopes": self.scopes.iter().map(|s| serde_json::json!({
                "id": s.id,
                "name": s.name,
                "typing": s.typing,
                "actions": s.actions.iter().map(|a| serde_json::json!({
                    "id": a.id,
                    "name": a.name,
                    "keys": self.keys(&a.id),
                    "labels": self.keys(&a.id).iter().map(|k| label(k)).collect::<Vec<_>>(),
                    "changed": self.user.contains_key(&a.id),
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "fixed": self.fixed.iter().map(|(k, d)| serde_json::json!({"key": k, "name": d})).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_have_no_conflicts() {
        let km = Keymap::builtin();
        assert!(km.scopes().len() > 30);
        let c = km.conflicts(&[]);
        assert!(c.is_empty(), "{c:#?}");
        // The default label keys sit beside the reader's keys without a clash.
        let labels =
            [("reader", "g", "好"), ("reader", "b", "坏"), ("reader", "u", "首个失败"), ("reader", "i", "环境问题")];
        let c = km.conflicts(&labels);
        assert!(c.is_empty(), "{c:#?}");
        // Their capitals too, in the reader (the whole trajectory) and in the review queue.
        let extra = crate::labels::key_extra(&tscope_store::labels::default_codebook());
        let extra: Vec<(&str, &str, &str)> =
            extra.iter().map(|(s, k, n)| (s.as_str(), k.as_str(), n.as_str())).collect();
        assert!(extra.contains(&("review", "B", "失败")));
        let c = km.conflicts(&extra);
        assert!(c.is_empty(), "{c:#?}");
        // A code on m: in the reader its capital meets 给整条写笔记; the queue gives it to the note.
        let mut book = tscope_store::labels::default_codebook();
        book.push(tscope_store::labels::Code { code: "mine".into(), name: "我的".into(), key: "m".into() });
        let taken = km.keys_in(&["review"]);
        let (keys, yielded) = crate::labels::queue_keys(&book, &taken);
        assert_eq!(keys.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["G", "B", "I"]);
        assert_eq!(yielded.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["我的"]);
    }

    #[test]
    fn a_key_is_its_actions_standard_key_and_a_moved_one_does_nothing() {
        let mut km = Keymap::builtin();
        assert_eq!(km.translate(&["tasks"], "down").as_deref(), Some("j"));
        assert_eq!(km.translate(&["tasks"], "h").as_deref(), Some("h"));
        assert_eq!(km.translate(&["reader.replay"], " ").as_deref(), Some("space"));
        // Swap j and k in lists.
        km.bind("list.down", &["k", "down"], &[]).unwrap_err();
        km.bind("list.up", &["J"], &[]).unwrap();
        km.bind("list.down", &["k", "down"], &[]).unwrap();
        km.bind("list.up", &["j", "up"], &[]).unwrap();
        assert_eq!(km.translate(&["tasks"], "k").as_deref(), Some("j"));
        assert_eq!(km.translate(&["tasks"], "j").as_deref(), Some("k"));
        // Moved away and not taken by another action: nothing.
        km.bind("reader.copy_menu", &["y"], &[]).unwrap();
        assert_eq!(km.translate(&["reader"], "c"), None);
        assert_eq!(km.translate(&["reader"], "y").as_deref(), Some("c"));
        // In a text box a letter stays a letter.
        km.bind("sessions.clear", &["ctrl+u"], &[]).unwrap();
        assert_eq!(km.translate(&["sessions"], "escape"), None);
        assert_eq!(km.translate(&["sessions"], "x").as_deref(), Some("x"));
        // Keys the table does not know pass through (typed text, label keys).
        assert_eq!(km.translate(&["reader"], "g").as_deref(), Some("g"));
    }

    #[test]
    fn a_key_taken_in_the_same_place_is_refused_and_nothing_changes() {
        let mut km = Keymap::builtin();
        let e = km.bind("reader.copy_menu", &["]"], &[]).unwrap_err();
        assert_eq!(e[0].key, "]");
        assert_eq!(km.keys("reader.copy_menu"), ["c"]);
        // A page key against the page switches around it.
        assert!(km.bind("stats.week", &["d"], &[]).is_err());
        // A label key.
        assert!(km.bind("reader.copy_menu", &["g"], &[("reader", "g", "好")]).is_err());
        // A letter in a text box.
        assert!(km.bind("sessions.clear", &["q"], &[]).is_err());
        // The same key on another page is fine.
        km.bind("stats.week", &["c"], &[]).unwrap();
    }

    #[test]
    fn keys_json_round_trip_skips_what_it_does_not_know() {
        let dir = tempfile::tempdir().unwrap();
        let mut km = Keymap::builtin();
        km.bind("reader.next_turn", &["l"], &[]).unwrap();
        km.save(dir.path()).unwrap();
        let (back, warn) = Keymap::load(Some(dir.path()));
        assert!(warn.is_none());
        assert_eq!(back.keys("reader.next_turn"), ["l"]);
        std::fs::write(dir.path().join(FILE), r#"{"version":1,"keys":{"nope.gone":["x"],"reader.prev_turn":["h"]}}"#)
            .unwrap();
        let (back, warn) = Keymap::load(Some(dir.path()));
        assert!(warn.is_none());
        assert_eq!(back.keys("reader.prev_turn"), ["h"]);
        assert_eq!(back.changed().len(), 1);
        std::fs::write(dir.path().join(FILE), "not json").unwrap();
        let (back, warn) = Keymap::load(Some(dir.path()));
        assert!(warn.is_some());
        assert!(back.changed().is_empty());
        // Back to the defaults: the file goes.
        let mut km = back;
        km.reset_all();
        km.save(dir.path()).unwrap();
        assert!(!dir.path().join(FILE).exists());
    }

    #[test]
    fn labels_for_hints() {
        assert_eq!(label("enter"), "Enter");
        assert_eq!(label("ctrl+e"), "Ctrl+E");
        assert_eq!(label("shift+tab"), "Shift+Tab");
        assert_eq!(label("down"), "↓");
        assert_eq!(label("G"), "G");
        assert_eq!(label("f1"), "F1");
        assert!(terminal_cannot("ctrl+i").is_some());
        assert!(terminal_cannot("ctrl+e").is_none());
    }
}
