//! `tscope read --dump`: the reader view model as plain text (05 M1-4).
//! Snapshot tests compare this text, so front ends can be checked against it.

use std::fmt::Write;

use tscope_model::TurnOrigin;

use crate::reader::{Block, NoteKind, ReaderModel, StepStatus, StepVm, TurnVm, duration_text};

#[derive(Clone, Copy, Debug, Default)]
pub struct DumpOpts {
    /// Ignore the default fold and show everything.
    pub expand_all: bool,
    /// Only this turn.
    pub turn: Option<usize>,
}

pub fn dump(m: &ReaderModel, o: DumpOpts) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "会话：{}", m.title);
    // A file no adapter knows (06 M6-10) says so.
    let mut meta = vec![if m.harness == "other" { "未识别".to_string() } else { m.harness.to_string() }];
    if let Some(p) = &m.project {
        meta.insert(0, p.clone());
    }
    if let Some(model) = &m.model {
        meta.push(format!("模型 {model}"));
    }
    let human = m.turns.iter().filter(|t| t.prompt_seq.is_some()).count();
    meta.push(format!("{human} 个回合"));
    meta.push(format!("{} 步", m.n_steps));
    if let Some(c) = m.cost_usd {
        meta.push(format!("${c:.2}"));
    }
    meta.push(tz_label(m.tz_offset_min));
    let _ = writeln!(s, "{}", meta.join(" · "));
    if !m.highlights.is_empty() {
        let _ = writeln!(s, "值得看的地方 {} 处", m.highlights.len());
        for h in &m.highlights {
            let at = match h.step {
                Some(n) => format!("第 {} 回合 · 第 {n} 步", h.turn),
                None => format!("第 {} 回合", h.turn),
            };
            let _ = writeln!(s, "  · {at} · {}：{}", h.kind.label(), h.evidence);
        }
    }
    for t in &m.turns {
        if o.turn.is_some_and(|n| n != t.index) {
            continue;
        }
        s.push('\n');
        turn(&mut s, t, m.subagent, o);
    }
    s
}

fn turn(s: &mut String, t: &TurnVm, subagent: bool, o: DumpOpts) {
    let who = match (t.prompt_seq, t.origin) {
        (None, _) => "开场",
        _ if subagent => "主代理",
        (_, TurnOrigin::Human) => "你",
        (_, TurnOrigin::System) => "系统",
    };
    let mut head = vec![format!("第 {} 回合", t.index), who.to_string()];
    if let Some(c) = &t.clock {
        head.push(c.clone());
    }
    if let Some(d) = t.duration_ms {
        head.push(duration_text(d));
    }
    if t.rounds_shown {
        head.push(format!("{} 轮", t.n_rounds));
    }
    head.push(format!("{} 段", t.n_segments));
    head.push(format!("{} 步", t.n_steps));
    if t.files_edited > 0 {
        head.push(format!("改了 {} 个文件", t.files_edited));
    }
    if t.flat {
        head.push("逐条".into());
    }
    let _ = writeln!(s, "══ {}", head.join(" · "));
    if !t.tags.is_empty() {
        let _ = writeln!(s, "   [{}]", t.tags.join("] ["));
    }
    if t.origin == TurnOrigin::System {
        let _ = writeln!(s, "> {}", t.headline);
    } else {
        for line in t.prompt.lines().filter(|l| !l.trim().is_empty()).take(6) {
            let _ = writeln!(s, "> {}", cut(line, 100));
        }
    }
    for b in &t.blocks {
        block(s, b, 1, o);
    }
}

fn block(s: &mut String, b: &Block, depth: usize, o: DumpOpts) {
    let pad = "  ".repeat(depth);
    match b {
        Block::Text { text, last, .. } => {
            let mark = if *last { "回复" } else { "说" };
            let _ = writeln!(s, "{pad}{mark}：{}", cut(text.lines().find(|l| !l.trim().is_empty()).unwrap_or(""), 100));
        }
        Block::Thinking { chars, .. } => {
            if *chars == 0 {
                let _ = writeln!(s, "{pad}（思考 · 没有记录正文）");
            } else {
                let _ = writeln!(s, "{pad}（思考 · {chars} 字）");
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
            let text = cut(text, 100).replace('\n', &format!("\n{pad}  "));
            let _ = writeln!(s, "{pad}{tag} {text}");
        }
        Block::Step(st) => step(s, st, depth),
        Block::Reads { title, steps } => {
            let first = steps.first().map_or(0, |x| x.n);
            let last = steps.last().map_or(0, |x| x.n);
            let _ = writeln!(s, "{pad}{first:>3}–{last}  读  {title}");
        }
        Block::Segment(seg) => {
            let open = o.expand_all || seg.expanded;
            let _ = writeln!(
                s,
                "{pad}{} {} · {} · {} 步{}",
                if open { "▾" } else { "▸" },
                seg.title,
                seg.summary,
                seg.n_steps,
                if seg.failed { " ✗" } else { "" }
            );
            if open {
                for it in &seg.items {
                    block(s, it, depth + 1, o);
                }
            }
        }
        Block::Round(r) => {
            let open = o.expand_all || r.expanded;
            let _ =
                writeln!(s, "{pad}{} 第 {} 轮 · {} · {} 步", if open { "▾" } else { "▸" }, r.index, r.title, r.n_steps);
            if open {
                for it in &r.blocks {
                    block(s, it, depth + 1, o);
                }
            }
        }
    }
}

fn step(s: &mut String, st: &StepVm, depth: usize) {
    let pad = "  ".repeat(depth);
    let mark = match st.status {
        StepStatus::Ok => "✓",
        StepStatus::Failed => "✗",
        StepStatus::Minor => "·",
        StepStatus::Interrupted => "‖",
        StepStatus::NoResult => "…",
    };
    let mut line = format!("{pad}{:>3}  {}  {}", st.n, st.tag, cut(&st.title, 80));
    if let Some(d) = &st.detail {
        let _ = write!(line, "  `{}`", cut(d, 60));
    }
    match &st.outcome {
        // An outcome like "✗ 2 项失败" carries its own mark.
        Some(out) if out.starts_with(['✗', '✓', '‖']) => {
            let _ = write!(line, "  {out}");
        }
        Some(out) => {
            let _ = write!(line, "  {mark} {out}");
        }
        None => {
            let _ = write!(line, "  {mark}");
        }
    }
    if let Some(ms) = st.duration_ms {
        let _ = write!(line, " {:.1}s", ms as f64 / 1000.0);
    }
    if st.selected {
        line.push_str("  ◀");
    }
    let _ = writeln!(s, "{line}");
}

fn cut(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

/// "UTC", "UTC+8", "UTC−5:30"
pub fn tz_label(min: i32) -> String {
    if min == 0 {
        return "UTC".into();
    }
    let sign = if min > 0 { '+' } else { '−' };
    let (h, m) = (min.abs() / 60, min.abs() % 60);
    if m == 0 { format!("UTC{sign}{h}") } else { format!("UTC{sign}{h}:{m:02}") }
}

/// The outline as text (03 §2.2): one line per turn, the turn on screen marked `>`, turns that
/// ended badly marked `●`; subagents, compactions and breaks indented under their turn.
pub fn dump_outline(items: &[crate::nav::OutlineItem]) -> String {
    use crate::nav::OutlineKind;
    let mut s = String::new();
    for it in items {
        match it.kind {
            OutlineKind::Turn => {
                let mark = if it.on { '>' } else { ' ' };
                let flag = if it.flagged { " ●" } else { "" };
                s.push_str(&format!("{mark}{:>3}  {}  · {}{flag}\n", it.lead, it.title, it.sub));
                if let Some(tag) = &it.tag {
                    s.push_str(&format!("       [{tag}]\n"));
                }
            }
            OutlineKind::Subagent => s.push_str(&format!("       └ 子代理 {} · {}\n", it.title, it.sub)),
            OutlineKind::Compaction => s.push_str(&format!("       · {}\n", it.title)),
            OutlineKind::Away => s.push_str(&format!("       · {}\n", it.title)),
        }
    }
    s
}
