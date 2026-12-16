//! TQL, the pipe query language (05 M3-6, 02 §6.1), compiled to DuckDB SQL. The subset:
//!
//! ```text
//! trajectories
//! | where harness in [claude_code, codex] and started_at > -7d
//! | where glyphs ~ /E!(E!){2,}/              # a sequence pattern on the glyph string
//! | where steps.any(tool == "Bash" and is_error)
//! | derive per_step = cost_usd / n_steps
//! | group model
//! | agg n = count(), failed = mean(n_tool_errors > 0), p90 = quantile(cost_usd, 0.9)
//! | sort -n
//! | take 20
//! ```
//!
//! - Sources: `trajectories` (default when the query starts with `|`), `steps`, `tool_calls`,
//!   `turns`.
//! - A bare word that is not a column is a string (`harness == codex`); `-7d`, `-12h`, `-30m`
//!   are times that long before now.
//! - `x == null` / `x != null` ask whether a value is missing.
//! - `x ~ /re/` matches a regular expression; `x ~ "text"` contains the text, ignoring case.
//! - `steps.any(p)`, `steps.all(p)`, `steps.count(p)` look at the trajectory's tool calls
//!   (columns of `tool_calls`; `tool` is `tool_name`); `labels.any(p)`, `labels.all(p)` and
//!   `labels.count(p)` look at what people marked on it (`code`, `seq`, `note`, `at`), by `traj_id`.
//! - Names kept from 02: `started_at`, `ended_at`, `n_steps`, `cost`.

use std::collections::BTreeSet;

use anyhow::{Result, anyhow, bail};

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    Num(String),
    Str(String),
    Regex(String),
    /// `-7d`: milliseconds before now.
    Ago(i64),
    Op(&'static str),
    Pipe,
    LParen,
    RParen,
    LBrack,
    RBrack,
    Comma,
    Dot,
    Assign,
}

fn lex(src: &str) -> Result<Vec<Tok>> {
    let cs: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '#' {
            while i < cs.len() && cs[i] != '\n' {
                i += 1;
            }
            continue;
        }
        let two: String = cs[i..(i + 2).min(cs.len())].iter().collect();
        let op2 = ["==", "!=", "<=", ">="].iter().find(|o| **o == two);
        if let Some(o) = op2 {
            out.push(Tok::Op(o));
            i += 2;
            continue;
        }
        match c {
            '|' => out.push(Tok::Pipe),
            '(' => out.push(Tok::LParen),
            ')' => out.push(Tok::RParen),
            '[' => out.push(Tok::LBrack),
            ']' => out.push(Tok::RBrack),
            ',' => out.push(Tok::Comma),
            '.' if !cs.get(i + 1).is_some_and(|d| d.is_ascii_digit()) => out.push(Tok::Dot),
            '=' => out.push(Tok::Assign),
            '<' => out.push(Tok::Op("<")),
            '>' => out.push(Tok::Op(">")),
            '~' => out.push(Tok::Op("~")),
            '+' => out.push(Tok::Op("+")),
            '*' => out.push(Tok::Op("*")),
            '/' => {
                // A regex where a value is expected; else division.
                let value_expected = !matches!(
                    out.last(),
                    Some(Tok::Ident(_) | Tok::Num(_) | Tok::Str(_) | Tok::RParen | Tok::RBrack | Tok::Ago(_))
                );
                if value_expected {
                    let mut j = i + 1;
                    let mut re = String::new();
                    while j < cs.len() && cs[j] != '/' {
                        if cs[j] == '\\' && cs.get(j + 1) == Some(&'/') {
                            re.push('/');
                            j += 2;
                            continue;
                        }
                        re.push(cs[j]);
                        j += 1;
                    }
                    if j >= cs.len() {
                        bail!("正则没有结束的 /");
                    }
                    out.push(Tok::Regex(re));
                    i = j + 1;
                    continue;
                }
                out.push(Tok::Op("/"));
            }
            '-' => {
                // -7d: a time ago, when a value is expected.
                let value_expected = !matches!(
                    out.last(),
                    Some(Tok::Ident(_) | Tok::Num(_) | Tok::Str(_) | Tok::RParen | Tok::RBrack | Tok::Ago(_))
                );
                let mut j = i + 1;
                while j < cs.len() && cs[j].is_ascii_digit() {
                    j += 1;
                }
                let unit = cs.get(j).copied();
                let ends = !cs.get(j + 1).is_some_and(|c| c.is_alphanumeric() || *c == '_');
                if value_expected && j > i + 1 && matches!(unit, Some('d' | 'h' | 'm' | 'w')) && ends {
                    let n: i64 = cs[i + 1..j].iter().collect::<String>().parse()?;
                    let ms = match unit {
                        Some('w') => 7 * 86_400_000,
                        Some('d') => 86_400_000,
                        Some('h') => 3_600_000,
                        _ => 60_000,
                    };
                    out.push(Tok::Ago(n * ms));
                    i = j + 1;
                    continue;
                }
                out.push(Tok::Op("-"));
            }
            '"' | '\'' => {
                let mut j = i + 1;
                let mut s = String::new();
                while j < cs.len() && cs[j] != c {
                    if cs[j] == '\\' && j + 1 < cs.len() {
                        s.push(cs[j + 1]);
                        j += 2;
                        continue;
                    }
                    s.push(cs[j]);
                    j += 1;
                }
                if j >= cs.len() {
                    bail!("字符串没有结束的引号");
                }
                out.push(Tok::Str(s));
                i = j + 1;
                continue;
            }
            c if c.is_ascii_digit() || (c == '.' && cs.get(i + 1).is_some_and(|d| d.is_ascii_digit())) => {
                let mut j = i;
                while j < cs.len() && (cs[j].is_ascii_digit() || cs[j] == '.' || cs[j] == 'e') {
                    j += 1;
                }
                out.push(Tok::Num(cs[i..j].iter().collect()));
                i = j;
                continue;
            }
            c if c.is_alphabetic() || c == '_' => {
                let mut j = i;
                while j < cs.len() && (cs[j].is_alphanumeric() || cs[j] == '_' || cs[j] == '-') {
                    // A '-' joins words (`claude-code`) only when a letter follows.
                    if cs[j] == '-' && !cs.get(j + 1).is_some_and(|c| c.is_alphabetic()) {
                        break;
                    }
                    j += 1;
                }
                let w: String = cs[i..j].iter().collect();
                match w.as_str() {
                    "and" => out.push(Tok::Op("and")),
                    "or" => out.push(Tok::Op("or")),
                    "not" => out.push(Tok::Op("not")),
                    "in" => out.push(Tok::Op("in")),
                    _ => out.push(Tok::Ident(w)),
                }
                i = j;
                continue;
            }
            other => bail!("看不懂的字符 {other:?}"),
        }
        i += 1;
    }
    Ok(out)
}

/// The columns each source has (to tell a column from a bare word).
/// Where a TQL query can start.
pub const SOURCES: [&str; 7] = ["trajectories", "steps", "tool_calls", "turns", "labels", "judged", "outcomes"];

/// The columns a query starting at `source` can name (before `derive` and `agg`), and the
/// other names some of them go by.
pub fn columns(source: &str) -> Vec<String> {
    columns_of(source).into_iter().collect()
}

/// Other names TQL accepts for columns: (name, column).
pub const ALIASES: [(&str, &str); 5] = [
    ("started_at", "started"),
    ("ended_at", "ended"),
    ("n_steps", "n_tool_calls"),
    ("cost", "cost_usd"),
    ("tool", "tool_name"),
];

fn columns_of(source: &str) -> BTreeSet<String> {
    let schema = match source {
        "steps" => tscope_store::StepRow::schema(),
        _ => tscope_store::TrajRow::schema(),
    };
    let mut c: BTreeSet<String> = schema.fields().iter().map(|f| f.name().clone()).collect();
    match source {
        "tool_calls" => {
            c = [
                "traj_id",
                "seq",
                "turn",
                "step",
                "ts",
                "tool_name",
                "tool_cat",
                "call_id",
                "path",
                "result_seq",
                "is_error",
                "exit_code",
                "interrupted",
                "dur_ms",
                "lines_added",
                "lines_removed",
                "result_len",
                "agent_id",
                "is_test",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect()
        }
        "labels" => c = ["traj_id", "path", "seq", "code", "note", "at"].iter().map(|s| s.to_string()).collect(),
        "outcomes" => {
            c = ["traj_id", "path", "raw_outcome", "outcome", "outcome_by", "overridden", "reason"]
                .iter()
                .map(|s| s.to_string())
                .collect()
        }
        "judged" => {
            c = ["traj_id", "judge", "verdict", "seqs", "why", "model", "at"].iter().map(|s| s.to_string()).collect()
        }
        "turns" => {
            c = [
                "traj_id",
                "turn",
                "opened_by",
                "started",
                "ended",
                "n_tool_calls",
                "n_tool_errors",
                "n_interrupts",
                "tok_in",
                "tok_out",
                "tok_cache_read",
                "tok_cache_write",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect()
        }
        _ => {}
    }
    c
}

/// 02's names for some columns.
fn alias(name: &str) -> &str {
    ALIASES.iter().find(|(a, _)| *a == name).map_or(name, |(_, c)| c)
}

struct Parser<'a> {
    toks: &'a [Tok],
    at: usize,
    now: i64,
    /// Columns of the rows the expression is about.
    cols: BTreeSet<String>,
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', ""))
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.at).cloned();
        self.at += 1;
        t
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == Some(t) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, t: &Tok, what: &str) -> Result<()> {
        if self.eat(t) { Ok(()) } else { Err(anyhow!("这里应该是 {what}，看到的是 {:?}", self.peek())) }
    }

    fn or(&mut self) -> Result<String> {
        let mut l = self.and()?;
        while self.eat(&Tok::Op("or")) {
            let r = self.and()?;
            l = format!("({l} OR {r})");
        }
        Ok(l)
    }

    fn and(&mut self) -> Result<String> {
        let mut l = self.not()?;
        while self.eat(&Tok::Op("and")) {
            let r = self.not()?;
            l = format!("({l} AND {r})");
        }
        Ok(l)
    }

    fn not(&mut self) -> Result<String> {
        if self.eat(&Tok::Op("not")) {
            return Ok(format!("(NOT {})", self.not()?));
        }
        self.cmp()
    }

    fn cmp(&mut self) -> Result<String> {
        let l = self.add()?;
        match self.peek().cloned() {
            Some(Tok::Op(op @ ("==" | "!=" | "<" | "<=" | ">" | ">="))) => {
                self.at += 1;
                let r = self.add_value()?;
                // `x == null` asks whether it is missing (in SQL, `= NULL` is never true).
                if r == "NULL" && matches!(op, "==" | "!=") {
                    return Ok(format!("({l} IS {}NULL)", if op == "!=" { "NOT " } else { "" }));
                }
                let op = match op {
                    "==" => "=",
                    "!=" => "<>",
                    o => o,
                };
                Ok(format!("({l} {op} {r})"))
            }
            Some(Tok::Op("in")) => {
                self.at += 1;
                self.expect(&Tok::LBrack, "[")?;
                let mut items = Vec::new();
                while !self.eat(&Tok::RBrack) {
                    items.push(self.add_value()?);
                    self.eat(&Tok::Comma);
                }
                Ok(format!("({l} IN ({}))", items.join(", ")))
            }
            Some(Tok::Op("~")) => {
                self.at += 1;
                match self.next() {
                    Some(Tok::Regex(re)) => Ok(format!("regexp_matches({l}, {})", quote(&re))),
                    Some(Tok::Str(s)) => {
                        Ok(format!("contains(lower(CAST({l} AS VARCHAR)), {})", quote(&s.to_lowercase())))
                    }
                    other => bail!("~ 后面应该是 /正则/ 或 \"文字\"，看到的是 {other:?}"),
                }
            }
            _ => Ok(l),
        }
    }

    /// The right side of a comparison: a bare word that is not a column is a string.
    fn add_value(&mut self) -> Result<String> {
        if let Some(Tok::Ident(w)) = self.peek().cloned()
            && !self.cols.contains(alias(&w))
            && !matches!(self.toks.get(self.at + 1), Some(Tok::LParen | Tok::Dot))
            && !matches!(w.as_str(), "true" | "false" | "null")
        {
            self.at += 1;
            return Ok(quote(&w));
        }
        self.add()
    }

    fn add(&mut self) -> Result<String> {
        let mut l = self.mul()?;
        while let Some(Tok::Op(op @ ("+" | "-"))) = self.peek().cloned() {
            self.at += 1;
            let r = self.mul()?;
            l = format!("({l} {op} {r})");
        }
        Ok(l)
    }

    fn mul(&mut self) -> Result<String> {
        let mut l = self.unary()?;
        while let Some(Tok::Op(op @ ("*" | "/"))) = self.peek().cloned() {
            self.at += 1;
            let r = self.unary()?;
            // Division by zero gives null, not an error.
            l = if op == "/" { format!("({l} / NULLIF({r}, 0))") } else { format!("({l} * {r})") };
        }
        Ok(l)
    }

    fn unary(&mut self) -> Result<String> {
        if self.eat(&Tok::Op("-")) {
            return Ok(format!("(-{})", self.unary()?));
        }
        self.primary()
    }

    fn args(&mut self) -> Result<Vec<String>> {
        self.expect(&Tok::LParen, "(")?;
        let mut a = Vec::new();
        while !self.eat(&Tok::RParen) {
            a.push(self.or()?);
            self.eat(&Tok::Comma);
            if self.peek().is_none() {
                bail!("括号没有结束");
            }
        }
        Ok(a)
    }

    fn primary(&mut self) -> Result<String> {
        match self.next() {
            Some(Tok::Num(n)) => Ok(n),
            Some(Tok::Str(s)) => Ok(quote(&s)),
            Some(Tok::Ago(ms)) => Ok((self.now - ms).to_string()),
            Some(Tok::Regex(_)) => bail!("正则只能写在 ~ 后面"),
            Some(Tok::LParen) => {
                let e = self.or()?;
                self.expect(&Tok::RParen, ")")?;
                Ok(e)
            }
            Some(Tok::LBrack) => bail!("列表只能写在 in 后面"),
            Some(Tok::Ident(w))
                if matches!(w.as_str(), "steps" | "labels" | "judged") && self.peek() == Some(&Tok::Dot) =>
            {
                self.at += 1;
                let Some(Tok::Ident(f)) = self.next() else { bail!("{w}. 后面应该是 any、all 或 count") };
                // The predicate is about tool calls, labels, or judge columns' answers.
                let inner = if w == "steps" { "tool_calls" } else { w.as_str() };
                let outer = std::mem::replace(&mut self.cols, columns_of(inner));
                let args = self.args();
                self.cols = outer;
                let p = args?.into_iter().next().unwrap_or_else(|| "TRUE".into());
                let from = format!("FROM {inner} s WHERE s.traj_id = t.traj_id");
                match f.as_str() {
                    "any" => Ok(format!("EXISTS (SELECT 1 {from} AND {p})")),
                    "all" => Ok(format!("NOT EXISTS (SELECT 1 {from} AND NOT ({p}))")),
                    "count" => Ok(format!("(SELECT count(*) {from} AND {p})")),
                    other => bail!("没有 {w}.{other}（有 any、all、count）"),
                }
            }
            Some(Tok::Ident(w)) if self.peek() == Some(&Tok::LParen) => {
                let a = self.args()?;
                let one = |a: &[String]| a.first().cloned().ok_or_else(|| anyhow!("{w} 要一个参数"));
                Ok(match w.as_str() {
                    "count" if a.is_empty() => "count(*)".into(),
                    "count" => format!("count({})", one(&a)?),
                    "mean" | "avg" => format!("avg(CAST({} AS DOUBLE))", one(&a)?),
                    "sum" => format!("sum(CAST({} AS DOUBLE))", one(&a)?),
                    "min" | "max" | "median" | "abs" | "lower" | "upper" | "length" => format!("{w}({})", a.join(", ")),
                    "quantile" => {
                        format!("quantile_cont({}, {})", one(&a)?, a.get(1).cloned().unwrap_or_else(|| "0.5".into()))
                    }
                    "coalesce" => format!("coalesce({})", a.join(", ")),
                    other => bail!("没有 {other} 这个函数"),
                })
            }
            Some(Tok::Ident(w)) => match w.as_str() {
                "true" => Ok("TRUE".into()),
                "false" => Ok("FALSE".into()),
                "null" => Ok("NULL".into()),
                _ => {
                    let c = alias(&w);
                    if self.cols.contains(c) { Ok(ident(c)) } else { bail!("没有 {w} 这一列") }
                }
            },
            other => bail!("这里应该是一个值，看到的是 {other:?}"),
        }
    }
}

/// Compile a TQL query to SQL, with times relative to `now` (milliseconds since the epoch).
pub fn compile(src: &str, now: i64) -> Result<String> {
    let toks = lex(src)?;
    let mut i = 0;
    let source = match toks.first() {
        Some(Tok::Ident(s))
            if matches!(
                s.as_str(),
                "trajectories" | "steps" | "tool_calls" | "turns" | "labels" | "judged" | "outcomes"
            ) =>
        {
            i = 1;
            s.clone()
        }
        Some(Tok::Pipe) => "trajectories".into(),
        _ => bail!("TQL 要从 trajectories、steps、tool_calls、turns、labels、judged 或 outcomes 开始，或者以 | 开头"),
    };
    let mut cols = columns_of(&source);
    // Stages: each is a CTE over the previous one.
    let mut ctes = vec![format!("s0 AS (SELECT * FROM {source})")];
    let mut group: Option<Vec<String>> = None;
    let mut order = String::new();
    let mut limit = String::new();
    let mut n = 0;
    while i < toks.len() {
        if toks[i] != Tok::Pipe {
            bail!("每一步要以 | 开头，看到的是 {:?}", toks[i]);
        }
        i += 1;
        let Some(Tok::Ident(stage)) = toks.get(i).cloned() else {
            bail!("| 后面应该是 where、derive、group、agg、sort、take 或 select")
        };
        i += 1;
        let end = toks[i..].iter().position(|t| *t == Tok::Pipe).map_or(toks.len(), |k| i + k);
        let body = &toks[i..end];
        let mut p = Parser { toks: body, at: 0, now, cols: cols.clone() };
        let prev = format!("s{n}");
        let sql = match stage.as_str() {
            "where" => {
                let e = p.or()?;
                format!("SELECT * FROM {prev} t WHERE {e}")
            }
            "derive" => {
                let mut items = Vec::new();
                loop {
                    let Some(Tok::Ident(name)) = p.next() else { bail!("derive 要写成 名字 = 表达式") };
                    p.expect(&Tok::Assign, "=")?;
                    let e = p.or()?;
                    items.push(format!("{e} AS {}", ident(&name)));
                    cols.insert(name);
                    if !p.eat(&Tok::Comma) {
                        break;
                    }
                }
                format!("SELECT *, {} FROM {prev} t", items.join(", "))
            }
            "group" => {
                let mut g = Vec::new();
                while let Some(Tok::Ident(c)) = p.next() {
                    let c = alias(&c).to_string();
                    if !cols.contains(&c) {
                        bail!("没有 {c} 这一列");
                    }
                    g.push(c);
                    if !p.eat(&Tok::Comma) {
                        break;
                    }
                }
                group = Some(g);
                i = end;
                continue;
            }
            "agg" => {
                let mut items = Vec::new();
                let mut new_cols: BTreeSet<String> = BTreeSet::new();
                let keys = group.take().unwrap_or_default();
                for k in &keys {
                    items.push(ident(k));
                    new_cols.insert(k.clone());
                }
                loop {
                    let Some(Tok::Ident(name)) = p.next() else { bail!("agg 要写成 名字 = 聚合函数(…)") };
                    p.expect(&Tok::Assign, "=")?;
                    let e = p.or()?;
                    items.push(format!("{e} AS {}", ident(&name)));
                    new_cols.insert(name);
                    if !p.eat(&Tok::Comma) {
                        break;
                    }
                }
                cols = new_cols;
                let by = if keys.is_empty() {
                    String::new()
                } else {
                    format!(" GROUP BY {}", keys.iter().map(|k| ident(k)).collect::<Vec<_>>().join(", "))
                };
                format!("SELECT {} FROM {prev} t{by}", items.join(", "))
            }
            "sort" => {
                let mut keys = Vec::new();
                loop {
                    let desc = p.eat(&Tok::Op("-"));
                    let Some(Tok::Ident(c)) = p.next() else {
                        bail!("sort 后面是列名，前面加 - 是从大到小")
                    };
                    let c = alias(&c).to_string();
                    if !cols.contains(&c) {
                        bail!("没有 {c} 这一列");
                    }
                    keys.push(format!("{} {}", ident(&c), if desc { "DESC NULLS LAST" } else { "ASC NULLS LAST" }));
                    if !p.eat(&Tok::Comma) {
                        break;
                    }
                }
                order = format!(" ORDER BY {}", keys.join(", "));
                i = end;
                continue;
            }
            "take" => {
                let Some(Tok::Num(k)) = p.next() else { bail!("take 后面是行数") };
                limit = format!(" LIMIT {}", k.parse::<u64>()?);
                i = end;
                continue;
            }
            "select" => {
                let mut items = Vec::new();
                let mut new_cols = BTreeSet::new();
                while let Some(Tok::Ident(c)) = p.next() {
                    let c = alias(&c).to_string();
                    if !cols.contains(&c) {
                        bail!("没有 {c} 这一列");
                    }
                    items.push(ident(&c));
                    new_cols.insert(c);
                    if !p.eat(&Tok::Comma) {
                        break;
                    }
                }
                cols = new_cols;
                format!("SELECT {} FROM {prev} t", items.join(", "))
            }
            other => bail!("没有 {other} 这一步（有 where、derive、group、agg、sort、take、select）"),
        };
        if p.at < body.len() {
            bail!("{stage} 后面多了 {:?}", body[p.at]);
        }
        if group.is_some() && stage != "agg" {
            bail!("group 后面要接 agg");
        }
        n += 1;
        ctes.push(format!("s{n} AS ({sql})"));
        // A sort or take before another stage applies to that stage's input: keep them in it.
        if !order.is_empty() || !limit.is_empty() {
            let last = ctes.pop().expect("pushed");
            let inner = ctes.pop().expect("s0 at least");
            let (name, body) = inner.split_once(" AS (").expect("a cte");
            ctes.push(format!("{name} AS (SELECT * FROM ({}{order}{limit}))", &body[..body.len() - 1]));
            ctes.push(last);
            order.clear();
            limit.clear();
        }
        i = end;
    }
    if group.is_some() {
        bail!("group 后面要接 agg");
    }
    Ok(format!("WITH {} SELECT * FROM s{n}{order}{limit}", ctes.join(", ")))
}
