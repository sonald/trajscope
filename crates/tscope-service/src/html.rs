//! One trajectory as a static HTML file, for sharing (05 M6-3, 01 X-4, RDR-8).
//!
//! Three pages, as the reader has them: 对话 (every turn, every step with its whole input and
//! output, cut at [`OUTPUT_CAP`]), 改动 (each file's changes as hunks) and 时间线 (the lanes as
//! text). Safe to open anywhere:
//!
//! - nothing from the trajectory is read as HTML: every text in it is escaped and shown as
//!   text (a reply's Markdown too; an HTML page an agent fetched shows as its source);
//! - no script at all: the pages switch with CSS alone (radio buttons);
//! - nothing to load: no `src`, no outside `href`, no `url(…)`; a Content-Security-Policy that
//!   allows nothing but the inline style, in case a viewer would;
//! - redacted by default, with one [`Redactor`] for the file (user names learned from the
//!   whole file first), as the other exports.

use std::fmt::Write as _;
use std::path::Path;

use anyhow::Result;
use tscope_analysis::redact::{Change, NOT_COVERED, Redactor, VERSION};
use tscope_model::{EventKind, Trajectory, TurnOrigin};

use crate::changes::Mark;
use crate::reader::{Block, NoteKind, ReaderModel, ReaderOpts, StepStatus, StepVm, TurnVm, duration_text};
use crate::{Rules, build};

/// The most of one tool output kept: its head and its tail, the middle left out and said so.
pub const OUTPUT_CAP: usize = 64 * 1024;
/// Of a long output: this much of the head (the rest of the cap is the tail).
const OUTPUT_HEAD: usize = 48 * 1024;

#[derive(Clone, Debug, Default)]
pub struct HtmlOpts {
    pub redact: bool,
    pub skip: Vec<String>,
    pub tz_offset_min: i32,
}

/// The page, and what redaction changed.
pub struct Rendered {
    pub html: String,
    pub changes: Vec<Change>,
}

/// Escape for HTML text and attribute values.
pub fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + s.len() / 8);
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            // Control characters other than tab and newline: shown as their code.
            c if c.is_control() && c != '\n' && c != '\t' => {
                let _ = write!(o, "\\u{{{:x}}}", c as u32);
            }
            c => o.push(c),
        }
    }
    o
}

struct W<'a> {
    t: &'a Trajectory,
    r: Option<&'a mut Redactor>,
    s: String,
}

impl W<'_> {
    /// A text from the trajectory: redacted, then escaped.
    fn text(&mut self, s: &str, at: &str) -> String {
        match &mut self.r {
            Some(r) => escape(&r.text(s, at)),
            None => escape(s),
        }
    }

    /// Redacted but not escaped: for text that is cut before it is shown, so the cut never
    /// splits a secret the rules would have found whole.
    fn raw(&mut self, s: &str, at: &str) -> String {
        match &mut self.r {
            Some(r) => r.text(s, at),
            None => s.to_string(),
        }
    }

    /// A JSON input: redacted by key, then pretty, then escaped.
    fn json(&mut self, v: &mut serde_json::Value, at: &str) -> String {
        if let Some(r) = &mut self.r {
            r.json(v, at);
        }
        escape(&serde_json::to_string_pretty(v).unwrap_or_default())
    }
}

/// Head and tail of a long output, and how many bytes were left out.
fn capped(s: &str) -> (String, usize) {
    if s.len() <= OUTPUT_CAP {
        return (s.to_string(), 0);
    }
    let mut h = OUTPUT_HEAD;
    while !s.is_char_boundary(h) {
        h -= 1;
    }
    let mut t = s.len() - (OUTPUT_CAP - OUTPUT_HEAD);
    while !s.is_char_boundary(t) {
        t += 1;
    }
    (format!("{}\n…\n{}", &s[..h], &s[t..]), t - h)
}

const STYLE: &str = r#"
:root { color-scheme: light dark; --ink: #1f2328; --muted: #656d76; --faint: #8c959f; --line: #d0d7de; --bg: #fff; --card: #f6f8fa; --bad: #cf222e; --add: #e6ffec; --del: #ffebe9; --accent: #0969da; }
@media (prefers-color-scheme: dark) { :root { --ink: #e6edf3; --muted: #9198a1; --faint: #6e7681; --line: #30363d; --bg: #0d1117; --card: #161b22; --bad: #f85149; --add: #12261e; --del: #25171c; --accent: #4493f8; } }
body { margin: 0; background: var(--bg); color: var(--ink); font: 15px/1.6 system-ui, -apple-system, "Segoe UI", "PingFang SC", "Noto Sans CJK SC", sans-serif; }
.wrap { max-width: 980px; margin: 0 auto; padding: 28px 24px 80px; }
h1 { font-size: 22px; margin: 0 0 6px; }
.meta, .muted { color: var(--muted); }
.faint { color: var(--faint); }
.note-red { color: var(--muted); font-size: 13px; border-left: 3px solid var(--line); padding: 4px 10px; margin: 14px 0; }
input[name=page] { position: absolute; opacity: 0; }
nav { display: flex; gap: 22px; border-bottom: 1px solid var(--line); margin: 18px 0 20px; }
nav label { padding: 8px 0; cursor: pointer; color: var(--muted); border-bottom: 2px solid transparent; }
#p1:checked ~ nav label[for=p1], #p2:checked ~ nav label[for=p2], #p3:checked ~ nav label[for=p3] { color: var(--ink); border-bottom-color: var(--accent); font-weight: 600; }
.page { display: none; }
#p1:checked ~ .convo, #p2:checked ~ .changes, #p3:checked ~ .timeline { display: block; }
.turn { margin: 0 0 34px; }
.turn h2 { font-size: 15px; font-weight: 600; margin: 0 0 8px; color: var(--muted); }
.prompt { background: var(--card); border-radius: 10px; padding: 10px 14px; white-space: pre-wrap; overflow-wrap: anywhere; }
.text { white-space: pre-wrap; overflow-wrap: anywhere; margin: 10px 0; }
.text.last { font-weight: 500; }
.note { color: var(--muted); font-size: 13px; margin: 6px 0; white-space: pre-wrap; }
details { margin: 4px 0; }
details > summary { cursor: pointer; list-style: none; padding: 2px 0; }
details > summary::-webkit-details-marker { display: none; }
details > summary::before { content: "▸"; color: var(--faint); display: inline-block; width: 1.1em; }
details[open] > summary::before { content: "▾"; }
.nest { margin-left: 1.1em; padding-left: 10px; border-left: 1px solid var(--line); }
.step > summary .n { color: var(--faint); font-variant-numeric: tabular-nums; display: inline-block; min-width: 2.2em; text-align: right; margin-right: 8px; }
.step > summary .tag { color: var(--muted); margin-right: 8px; }
.step > summary code { color: var(--faint); }
.bad { color: var(--bad); }
pre { background: var(--card); border-radius: 8px; padding: 10px 12px; overflow-x: auto; font: 13px/1.5 ui-monospace, "SFMono-Regular", Menlo, Consolas, monospace; white-space: pre-wrap; overflow-wrap: anywhere; margin: 6px 0 12px; }
pre.tl { white-space: pre; overflow-wrap: normal; line-height: 1.3; }
h4 { font-size: 12px; color: var(--faint); margin: 10px 0 0; font-weight: 500; }
.file h3 { font-size: 14px; margin: 18px 0 4px; font-family: ui-monospace, Menlo, Consolas, monospace; }
.diff { background: var(--card); border-radius: 8px; padding: 6px 0; font: 13px/1.5 ui-monospace, Menlo, Consolas, monospace; overflow-x: auto; margin: 4px 0 12px; }
.diff div { white-space: pre; padding: 0 12px; }
.diff .add { background: var(--add); }
.diff .del { background: var(--del); }
.diff .num { color: var(--faint); display: inline-block; min-width: 3.5em; }
"#;

/// The trajectory at `path` as one HTML page, with a redactor of its own (learned over the file
/// first, so a user name is known before it is first seen).
pub fn render(path: &Path, o: &HtmlOpts) -> Result<Rendered> {
    let mut r = Redactor::new(o.skip.iter().cloned());
    if o.redact
        && let Ok(bytes) = std::fs::read(path)
    {
        String::from_utf8_lossy(&bytes).lines().for_each(|l| r.learn(l, "文件"));
    }
    let html = page_of(path, o.redact.then_some(&mut r), o.tz_offset_min)?;
    let changes = if o.redact { r.changes() } else { Vec::new() };
    Ok(Rendered { html, changes })
}

/// The page, redacting with `red` (which the caller has had learn the file) when given.
pub fn page_of(path: &Path, red: Option<&mut Redactor>, tz_offset_min: i32) -> Result<String> {
    page_with(path, red, tz_offset_min, None)
}

/// [`page_of`], with what people said in `labels` (a person's 改判 of a sample's result).
pub fn page_with(
    path: &Path,
    red: Option<&mut Redactor>,
    tz_offset_min: i32,
    labels: Option<&tscope_store::labels::Labels>,
) -> Result<String> {
    let t = crate::open(path)?;
    let opts = ReaderOpts { tz_offset_min, subagent: crate::is_subagent_path(path), ..Default::default() };
    let m = build(&t, &Rules::builtin(), &opts);
    let outcome = crate::outcome::of(&t, labels);
    let mut w = W { t: &t, r: red, s: String::new() };
    page(&mut w, &m, &outcome)?;
    Ok(w.s)
}

fn page(w: &mut W, m: &ReaderModel, outcome: &crate::outcome::Outcome) -> Result<()> {
    let title = w.text(&m.title, "标题");
    let mut meta = Vec::new();
    if let Some(p) = &m.project {
        meta.push(w.text(p, "项目"));
    }
    meta.push(escape(m.harness));
    if let Some(model) = &m.model {
        let model = w.text(model, "模型");
        meta.push(format!("模型 {model}"));
    }
    meta.push(format!("{} 个回合", m.turns.iter().filter(|t| t.prompt_seq.is_some()).count()));
    meta.push(format!("{} 步", m.n_steps));
    if let Some(c) = m.cost_usd {
        meta.push(format!("${c:.2}"));
    }
    if outcome.by.is_some() {
        let mut x = w.text(&outcome.text(), "结果");
        if let (Some("human"), Some(why)) = (outcome.by, outcome.reason.as_deref().filter(|y| !y.trim().is_empty())) {
            x += &format!("，理由：{}", w.text(why.trim(), "结果"));
        }
        meta.push(x);
    }
    if let Some(st) = m.started {
        meta.push(format!(
            "{} 开始（{}）",
            crate::home::date_time(st, m.tz_offset_min),
            crate::dump::tz_label(m.tz_offset_min)
        ));
    }
    let redaction = if w.r.is_some() {
        format!(
            "由 TrajScope 导出，按脱敏规则第 {VERSION} 版换掉了密钥、路径里的用户名、邮箱和账号 id。{}",
            escape(NOT_COVERED)
        )
    } else {
        "由 TrajScope 导出，没有脱敏。".to_string()
    };
    let _ = write!(
        w.s,
        "<!DOCTYPE html>\n<html lang=\"zh-CN\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\n\
         <meta name=\"referrer\" content=\"no-referrer\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{title}</title>\n<style>{STYLE}</style>\n</head>\n<body>\n<div class=\"wrap\">\n\
         <h1>{title}</h1>\n<div class=\"meta\">{}</div>\n<div class=\"note-red\">{redaction}</div>\n\
         <input type=\"radio\" name=\"page\" id=\"p1\" checked><input type=\"radio\" name=\"page\" id=\"p2\"><input type=\"radio\" name=\"page\" id=\"p3\">\n\
         <nav><label for=\"p1\">对话</label><label for=\"p2\">改动</label><label for=\"p3\">时间线</label></nav>\n",
        meta.join(" · ")
    );
    w.s.push_str("<section class=\"page convo\">\n");
    for t in &m.turns {
        turn(w, t, m.subagent);
    }
    w.s.push_str("</section>\n<section class=\"page changes\">\n");
    changes(w, m);
    w.s.push_str("</section>\n<section class=\"page timeline\">\n");
    let tl = crate::lanes::dump(&crate::lanes::timeline(m, w.t, 100.0), 100);
    let tl = w.text(&tl, "时间线");
    let _ = write!(w.s, "<pre class=\"tl\">{tl}</pre>\n</section>\n</div>\n</body>\n</html>\n");
    Ok(())
}

fn turn(w: &mut W, t: &TurnVm, subagent: bool) {
    let who = match (t.prompt_seq, t.origin) {
        (None, _) => "开场",
        _ if subagent => "主代理",
        (_, TurnOrigin::Human) => "你",
        (_, TurnOrigin::System) => "系统",
    };
    let mut head = vec![format!("第 {} 回合", t.index), who.to_string()];
    if let Some(c) = &t.clock {
        head.push(escape(c));
    }
    if let Some(d) = t.duration_ms {
        head.push(duration_text(d));
    }
    head.push(format!("{} 步", t.n_steps));
    if t.files_edited > 0 {
        head.push(format!("改了 {} 个文件", t.files_edited));
    }
    let at = format!("第 {} 回合", t.index);
    let _ = write!(w.s, "<div class=\"turn\" id=\"t{}\">\n<h2>{}</h2>\n", t.index, head.join(" · "));
    if t.prompt_seq.is_some() {
        let p = w.text(&t.prompt, &at);
        let _ = writeln!(w.s, "<div class=\"prompt\">{p}</div>");
    }
    for b in &t.blocks {
        block(w, b, t.index);
    }
    w.s.push_str("</div>\n");
}

fn block(w: &mut W, b: &Block, turn: usize) {
    let at = format!("第 {turn} 回合");
    match b {
        Block::Text { text, last, .. } => {
            let x = w.text(text, &at);
            let _ = writeln!(w.s, "<div class=\"text{}\">{x}</div>", if *last { " last" } else { "" });
        }
        Block::Thinking { seq, chars, .. } => {
            let text = match w.t.event(*seq).map(|e| &e.kind) {
                Some(EventKind::Thinking { text, .. }) => text.clone(),
                _ => String::new(),
            };
            if *chars == 0 || text.is_empty() {
                w.s.push_str("<div class=\"note\">（思考 · 没有记录正文）</div>\n");
            } else {
                let x = w.text(&text, &at);
                let _ = writeln!(
                    w.s,
                    "<details class=\"thinking\"><summary class=\"muted\">思考 · {chars} 字</summary><div class=\"nest text\">{x}</div></details>"
                );
            }
        }
        Block::Note { kind, text, .. } => {
            let tag = match kind {
                NoteKind::Interrupt => "‖",
                NoteKind::Compaction => "⇣",
                NoteKind::Away => "…",
                NoteKind::Branch => "⑂",
                NoteKind::LocalCommand => "$",
                NoteKind::Prompt => ">",
                NoteKind::Unknown => "?",
                NoteKind::Broken => "!",
                NoteKind::Meta => "·",
            };
            let x = w.text(text, &at);
            let _ = writeln!(w.s, "<div class=\"note\">{tag} {x}</div>");
        }
        Block::Step(st) => step(w, st, turn),
        Block::Reads { title, steps } => {
            let first = steps.first().map_or(0, |x| x.n);
            let last = steps.last().map_or(0, |x| x.n);
            let x = w.text(title, &at);
            let _ = writeln!(w.s, "<details><summary>{first}–{last} 读 · {x}</summary><div class=\"nest\">");
            for st in steps {
                step(w, st, turn);
            }
            w.s.push_str("</div></details>\n");
        }
        Block::Segment(seg) => {
            let (title, summary) = (w.text(&seg.title, &at), w.text(&seg.summary, &at));
            let _ = writeln!(
                w.s,
                "<details{}><summary>{title} <span class=\"muted\">· {summary} · {} 步</span>{}</summary><div class=\"nest\">",
                if seg.expanded { " open" } else { "" },
                seg.n_steps,
                if seg.failed { " <span class=\"bad\">✗</span>" } else { "" }
            );
            for it in &seg.items {
                block(w, it, turn);
            }
            w.s.push_str("</div></details>\n");
        }
        Block::Round(r) => {
            let title = w.text(&r.title, &at);
            let _ = writeln!(
                w.s,
                "<details{}><summary>第 {} 轮 · {title} <span class=\"muted\">· {} 步</span>{}</summary><div class=\"nest\">",
                if r.expanded { " open" } else { "" },
                r.index,
                r.n_steps,
                if r.failed { " <span class=\"bad\">✗</span>" } else { "" }
            );
            for it in &r.blocks {
                block(w, it, turn);
            }
            w.s.push_str("</div></details>\n");
        }
    }
}

fn step(w: &mut W, st: &StepVm, turn: usize) {
    let at = format!("第 {turn} 回合 · 第 {} 步", st.n);
    let (mark, bad) = match st.status {
        StepStatus::Ok => ("✓", false),
        StepStatus::Failed => ("✗", true),
        StepStatus::Minor => ("·", false),
        StepStatus::Interrupted => ("‖", true),
        StepStatus::NoResult => ("…", false),
    };
    let title = w.text(&st.title, &at);
    let detail = st.detail.as_deref().map(|d| w.text(d, &at)).map(|d| format!(" <code>{d}</code>")).unwrap_or_default();
    let outcome = match &st.outcome {
        Some(o) if o.starts_with(['✗', '✓', '‖']) => w.text(o, &at),
        Some(o) => format!("{mark} {}", w.text(o, &at)),
        None => mark.to_string(),
    };
    let dur = st
        .duration_ms
        .map(|ms| format!(" <span class=\"faint\">{:.1}s</span>", ms as f64 / 1000.0))
        .unwrap_or_default();
    let _ = write!(
        w.s,
        "<details class=\"step\" id=\"s{}\"><summary><span class=\"n\">{}</span><span class=\"tag\">{}</span>{title}{detail} <span class=\"{}\">{outcome}</span>{dur}</summary><div class=\"nest\">",
        st.seq,
        st.n,
        escape(st.tag),
        if bad { "bad" } else { "muted" }
    );
    match crate::detail::step_detail(w.t, st.seq, 0) {
        Ok(d) => {
            let input = match serde_json::from_str::<serde_json::Value>(&d.input_literal) {
                Ok(mut v) if !d.input_is_string => w.json(&mut v, &at),
                _ => w.text(&d.input, &at),
            };
            let _ = write!(w.s, "<h4>输入</h4><pre>{input}</pre>");
            if d.result.is_some() {
                let red = w.raw(&d.output_text, &at);
                let (out, left) = capped(&red);
                let out = escape(&out);
                let more = if left > 0 { format!("（中间省略了 {left} 字节）") } else { String::new() };
                let _ = write!(w.s, "<h4>输出{more}</h4><pre>{out}</pre>");
            } else {
                w.s.push_str("<h4>没有结果</h4>");
            }
        }
        Err(_) => w.s.push_str("<div class=\"note\">这一步的原文读不回来</div>"),
    }
    if let Some(sub) = &st.subagent {
        let x = w.text(sub, &at);
        let _ = write!(w.s, "<div class=\"note\">子代理 {x} 的过程在它自己的文件里，这里没有展开</div>");
    }
    w.s.push_str("</div></details>\n");
}

fn changes(w: &mut W, m: &ReaderModel) {
    let c = crate::changes::changes(m, w.t);
    let _ = writeln!(w.s, "<p class=\"muted\">改了 {} 个文件 · +{} −{}</p>", c.files.len(), c.added, c.removed);
    if c.unread > 0 {
        let _ = writeln!(w.s, "<p class=\"muted\">{} 处改动读不回来</p>", c.unread);
    }
    for f in &c.files {
        let path = w.text(&f.sum.path, "改动");
        let _ = writeln!(
            w.s,
            "<div class=\"file\"><h3>{path} <span class=\"muted\">{}{}</span></h3>",
            escape(&crate::changes::sum_text(&f.sum)),
            if f.undone { " · 已撤销" } else { "" }
        );
        for v in &f.changes {
            let _ = writeln!(w.s, "<div class=\"faint\">{}</div><div class=\"diff\">", escape(&v.change.place()));
            // The change's lines are redacted as one text, so a secret over several lines (a key
            // block) is found whole. When that makes lines into one placeholder they no longer
            // map back one to one: the change is then shown as its redacted text, unmarked.
            let all: Vec<&str> = v.hunks.iter().flat_map(|h| h.lines.iter().map(|(_, t)| t.as_str())).collect();
            let red = w.raw(&all.join("\n"), "改动");
            let lines: Vec<&str> = red.split('\n').collect();
            if !all.is_empty() && lines.len() != all.len() {
                let _ = writeln!(
                    w.s,
                    "<div class=\"faint\">这一处有跨行的密钥，整段换掉了，不再分出增删</div><pre>{}</pre></div>",
                    escape(&red)
                );
                continue;
            }
            let mut lines = lines.into_iter();
            for h in &v.hunks {
                let mut new = h.new_start;
                for (mark, _) in &h.lines {
                    let (class, sign, num) = match mark {
                        Mark::Added | Mark::Same => {
                            let n = new.map(|n| n.to_string()).unwrap_or_default();
                            new = new.map(|n| n + 1);
                            (
                                if *mark == Mark::Added { "add" } else { "" },
                                if *mark == Mark::Added { '+' } else { ' ' },
                                n,
                            )
                        }
                        Mark::Removed => ("del", '-', String::new()),
                    };
                    let x = escape(lines.next().unwrap_or_default());
                    let _ = writeln!(w.s, "<div class=\"{class}\"><span class=\"num\">{num}</span>{sign} {x}</div>");
                }
                if h.hidden > 0 {
                    let _ = writeln!(w.s, "<div class=\"faint\">… 还有 {} 行</div>", h.hidden);
                }
            }
            w.s.push_str("</div>\n");
        }
        w.s.push_str("</div>\n");
    }
}

/// Whether a page references anything outside itself or runs anything: what the tests and the
/// export check. Only real tags are looked at (text never holds a raw `<`: it is escaped), and
/// the style sheet. None when clean, else what was found.
pub fn unsafe_part(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    const TAGS: &[&str] = &[
        "script", "iframe", "frame", "img", "image", "link", "object", "embed", "base", "form", "svg", "math", "video",
        "audio", "source", "picture",
    ];
    for tag in lower.split('<').skip(1) {
        let inside = tag.split('>').next().unwrap_or("");
        let mut words = inside.split_whitespace();
        let name = words.next().unwrap_or("").trim_start_matches('/');
        if TAGS.contains(&name) {
            return Some(format!("<{name}>"));
        }
        if name == "meta" && inside.contains("refresh") {
            return Some("<meta refresh>".into());
        }
        for a in words {
            let key = a.split('=').next().unwrap_or("");
            if key.starts_with("on")
                || matches!(
                    key,
                    "src" | "href" | "srcset" | "action" | "formaction" | "background" | "style" | "xlink:href"
                )
            {
                return Some(format!("{key}="));
            }
        }
    }
    for css in lower.split("<style>").skip(1) {
        let css = css.split("</style>").next().unwrap_or("");
        if css.contains("url(") || css.contains("@import") || css.contains("expression(") {
            return Some("样式里的外部资源".into());
        }
    }
    None
}
