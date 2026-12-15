//! 标注 (05 M5-4, 01 L-1–L-4): what the CLI and the reader show of the labels in the index
//! folder, and the review queue: the trajectories a query picks that nobody has labelled yet.

use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result};
use tscope_store::labels::{Code, Label, Labels};

/// The queue's query when none is given: every session, newest first (not subagents).
pub const ALL: &str = "| where parent_traj_id == null | sort -started_at, path | select traj_id, path, title";

#[derive(Clone, Debug, PartialEq)]
pub struct Queue {
    /// What the query picked.
    pub total: usize,
    /// How many of those carry a label.
    pub done: usize,
    /// The rest, in the query's order: (path, title).
    pub todo: Vec<(String, String)>,
}

/// The trajectories `tql` picks (it must give `traj_id`) that have no label yet.
pub fn queue(data: &Path, tql: &str, now: i64) -> Result<Queue> {
    let labelled: HashSet<String> = if Labels::exists(data) {
        Labels::open(data)?.list(None)?.into_iter().map(|l| l.traj.to_string()).collect()
    } else {
        HashSet::new()
    };
    let store = crate::index::open_store_reader(data)?;
    let q = tscope_query::Query::open(&store)?;
    let t = q.tql(tql, now)?;
    let col = |name: &str| t.columns.iter().position(|c| c == name);
    let id = col("traj_id").context("队列的查询结果里要有 traj_id 这一列（比如 | select traj_id, path, title）")?;
    let p = col("path");
    let title = col("title");
    let mut out = Queue { total: t.rows.len(), done: 0, todo: Vec::new() };
    for r in &t.rows {
        let path = p.and_then(|i| r[i].clone()).unwrap_or_default();
        if r[id].as_ref().is_some_and(|i| labelled.contains(i)) {
            out.done += 1;
        } else {
            let name = title.and_then(|i| r[i].clone()).unwrap_or_default();
            out.todo.push((path, name));
        }
    }
    Ok(out)
}

/// Labels as lines for the terminal: `path  seq  name  note`.
pub fn dump(labels: &[Label], codebook: &[Code]) -> String {
    let name = |c: &str| {
        if c == tscope_store::labels::NOTE {
            return "笔记".to_string();
        }
        codebook.iter().find(|x| x.code == c).map_or(c.to_string(), |x| x.name.clone())
    };
    let mut out = String::new();
    for l in labels {
        let at = l.seq.map_or("整条".to_string(), |s| format!("#{s}"));
        let note = if l.note.is_empty() { String::new() } else { format!("  {}", l.note) };
        out += &format!("{}  {at}  {}{note}\n", l.path, name(&l.code));
    }
    out
}

/// The codebook as lines: `g  通过  pass`.
pub fn dump_codebook(codebook: &[Code]) -> String {
    codebook.iter().map(|c| format!("{}  {}  {}\n", c.key, c.name, c.code)).collect()
}

/// The most queue rows a page holds (the count above says how many are left in all).
pub const SHOWN: usize = 500;

/// 审查队列 (01 L-3): the queue for a query, as a page. Opening one from it and labelling it
/// takes it off when the page is worked out again (on the way back), so the cursor, kept where
/// it was, is on the next one; moving on without a label is skipping.
#[derive(Clone, Debug, PartialEq)]
pub struct Review {
    /// The query in the box (being edited, or a bad one with `failed` saying why).
    pub query: String,
    /// The query the queue is from.
    pub ran: String,
    pub queue: Option<Queue>,
    pub failed: Option<String>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct ReviewVm {
    pub query: String,
    /// "已标 3 / 10 · 还有 7 条"
    pub progress: String,
    pub rows: Vec<ReviewRow>,
    /// How many more there are past the rows given.
    pub more: usize,
    pub failed: Option<String>,
    /// When nothing is left: why the list is empty.
    pub empty: Option<String>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct ReviewRow {
    pub title: String,
    pub path: String,
}

impl Review {
    pub fn open(data: &Path, now: i64) -> Review {
        let mut r = Review { query: ALL.to_string(), ran: ALL.to_string(), queue: None, failed: None };
        r.run(data, now);
        r
    }

    /// Work the queue out for the query in the box; a bad query keeps the last queue and
    /// says what is wrong.
    pub fn run(&mut self, data: &Path, now: i64) {
        if self.query.trim().is_empty() {
            self.query = ALL.to_string();
        }
        match queue(data, &self.query, now) {
            Ok(q) => {
                self.queue = Some(q);
                self.ran = self.query.clone();
                self.failed = None;
            }
            Err(e) => self.failed = Some(format!("{e:#}")),
        }
    }

    /// Work the queue out again from the query it came from (after a label); an edit that
    /// did not run is dropped.
    pub fn refresh(&mut self, data: &Path, now: i64) {
        self.query = self.ran.clone();
        self.run(data, now);
    }

    pub fn len(&self) -> usize {
        self.queue.as_ref().map_or(0, |q| q.todo.len().min(SHOWN))
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The path of row `i`.
    pub fn path(&self, i: usize) -> Option<&str> {
        self.queue.as_ref()?.todo.get(i).map(|(p, _)| p.as_str())
    }

    pub fn vm(&self) -> ReviewVm {
        let (progress, rows, more, empty) = match &self.queue {
            None => (String::new(), Vec::new(), 0, None),
            Some(q) => {
                let left = q.todo.len();
                let rows: Vec<_> = q
                    .todo
                    .iter()
                    .take(SHOWN)
                    .map(|(path, title)| ReviewRow {
                        title: if title.is_empty() {
                            path.rsplit('/').next().unwrap_or(path).to_string()
                        } else {
                            title.clone()
                        },
                        path: path.clone(),
                    })
                    .collect();
                let empty = match (q.total, left) {
                    (0, _) => Some("这个查询没有挑出任何轨迹".to_string()),
                    (_, 0) => Some("都标过了".to_string()),
                    _ => None,
                };
                (format!("已标 {} / {} · 还有 {left} 条", q.done, q.total), rows, left.saturating_sub(SHOWN), empty)
            }
        };
        ReviewVm { query: self.query.clone(), progress, rows, more, failed: self.failed.clone(), empty }
    }
}

/// One code's agreement between two people (01 L-4).
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct CodeAgreement {
    pub code: String,
    /// On whole trajectories (else on steps).
    pub whole: bool,
    /// Places compared. Whole: the trajectories both people gave a whole-trajectory label.
    /// Steps: the steps either person put this code on (in trajectories both labelled).
    pub n: usize,
    pub both: usize,
    pub only_a: usize,
    pub only_b: usize,
    pub neither: usize,
    /// Whole: share of places where both said the same. Steps: both / n (overlap), since
    /// steps neither marked are not counted.
    pub agree: f64,
    /// Cohen's kappa, whole rows only; None on step rows, and when chance agreement is total
    /// (both always or never used it).
    pub kappa: Option<f64>,
}

/// How two people's labels compare (01 L-4): over the trajectories both labelled.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Agreement {
    pub common: usize,
    /// Of `common`, the trajectories where both gave at least one whole-trajectory label.
    pub common_whole: usize,
    pub only_a: usize,
    pub only_b: usize,
    pub codes: Vec<CodeAgreement>,
}

/// Compare two people's labels (each, say, read from what `tscope labels export` wrote).
/// Notes are not compared. Per code: on the whole trajectories both judged as a whole (with κ),
/// and on the steps either put this code on (overlap only: no κ, since steps neither marked
/// would swamp it).
pub fn agree(a: &[Label], b: &[Label], codebook: &[Code]) -> Agreement {
    use std::collections::BTreeSet;
    let is_code = |l: &&Label| l.code != tscope_store::labels::NOTE;
    let trajs = |x: &[Label]| x.iter().filter(is_code).map(|l| l.traj).collect::<BTreeSet<_>>();
    let (ta, tb) = (trajs(a), trajs(b));
    let common: BTreeSet<u64> = ta.intersection(&tb).copied().collect();
    let whole_of =
        |x: &[Label]| x.iter().filter(is_code).filter(|l| l.seq.is_none()).map(|l| l.traj).collect::<BTreeSet<_>>();
    let (wa, wb) = (whole_of(a), whole_of(b));
    let common_whole: BTreeSet<u64> = common.iter().filter(|t| wa.contains(t) && wb.contains(t)).copied().collect();
    let set = |x: &[Label]| {
        x.iter()
            .filter(is_code)
            .filter(|l| common.contains(&l.traj))
            .map(|l| (l.traj, l.seq, l.code.clone()))
            .collect::<HashSet<_>>()
    };
    let (sa, sb) = (set(a), set(b));
    // Codes in the codebook's order, then any others either used.
    let mut codes: Vec<String> = codebook.iter().map(|c| c.code.clone()).collect();
    for (_, _, c) in sa.iter().chain(sb.iter()) {
        if !codes.contains(c) {
            codes.push(c.clone());
        }
    }
    let mut out = Vec::new();
    for code in &codes {
        for whole in [true, false] {
            let places: Vec<(u64, Option<u32>)> = if whole {
                common_whole.iter().map(|t| (*t, None)).collect()
            } else {
                sa.iter()
                    .chain(sb.iter())
                    .filter(|(_, s, c)| s.is_some() && c == code)
                    .map(|(t, s, _)| (*t, *s))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect()
            };
            let used = |s: &HashSet<(u64, Option<u32>, String)>| {
                places.iter().any(|(t, q)| s.contains(&(*t, *q, code.clone())))
            };
            if places.is_empty() || !(used(&sa) || used(&sb)) {
                continue;
            }
            let (mut both, mut only_a, mut only_b, mut neither) = (0, 0, 0, 0);
            for (t, q) in &places {
                let k = (*t, *q, code.clone());
                match (sa.contains(&k), sb.contains(&k)) {
                    (true, true) => both += 1,
                    (true, false) => only_a += 1,
                    (false, true) => only_b += 1,
                    (false, false) => neither += 1,
                }
            }
            let n = places.len();
            let nf = n as f64;
            let (agree, kappa) = if whole {
                let po = (both + neither) as f64 / nf;
                let (pa, pb) = ((both + only_a) as f64 / nf, (both + only_b) as f64 / nf);
                let pe = pa * pb + (1.0 - pa) * (1.0 - pb);
                (po, if (1.0 - pe).abs() < 1e-12 { None } else { Some((po - pe) / (1.0 - pe)) })
            } else {
                (both as f64 / nf, None)
            };
            out.push(CodeAgreement { code: code.clone(), whole, n, both, only_a, only_b, neither, agree, kappa });
        }
    }
    Agreement {
        common: common.len(),
        common_whole: common_whole.len(),
        only_a: ta.difference(&tb).count(),
        only_b: tb.difference(&ta).count(),
        codes: out,
    }
}

/// Labels from what `tscope labels export` wrote, and its codebook.
pub fn read_export(text: &str) -> Result<(Vec<Label>, Vec<Code>)> {
    let (mut labels, mut codebook) = (Vec::new(), Vec::new());
    for (i, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        let v: serde_json::Value = serde_json::from_str(line).with_context(|| format!("第 {} 行不是 JSON", i + 1))?;
        if let Some(cb) = v.get("codebook") {
            codebook = serde_json::from_value(cb.clone())?;
        } else {
            labels.push(serde_json::from_value(v).with_context(|| format!("第 {} 行不是一条标注", i + 1))?);
        }
    }
    Ok((labels, codebook))
}

/// The comparison for the terminal.
pub fn dump_agreement(g: &Agreement, codebook: &[Code]) -> String {
    let name = |c: &str| codebook.iter().find(|x| x.code == c).map_or(c.to_string(), |x| x.name.clone());
    let mut out = format!(
        "两人都标过的轨迹 {} 条（只有前一份标过 {} 条，只有后一份标过 {} 条）；其中两人都给了整条标注的 {} 条\n",
        g.common, g.only_a, g.only_b, g.common_whole
    );
    if g.codes.is_empty() {
        out += "没有可以比的：两份没有共同标过的轨迹\n";
    }
    for c in g.codes.iter().filter(|c| c.whole) {
        let kappa =
            c.kappa.map_or("κ —（有人从不用或总在用，算不出）".to_string(), |k| format!("κ {k:.2}"));
        out += &format!(
            "整条  {}  一致 {}/{}（{:.0}%）  {kappa}  都标 {} · 只有前一份 {} · 只有后一份 {}\n",
            name(&c.code),
            c.both + c.neither,
            c.n,
            c.agree * 100.0,
            c.both,
            c.only_a,
            c.only_b
        );
    }
    if g.codes.iter().any(|c| !c.whole) {
        out += "步上的标注不算一致率和 κ：两人都没标的步太多，算出来没有意义；只数重合\n";
    }
    for c in g.codes.iter().filter(|c| !c.whole) {
        out += &format!(
            "步上  {}  两人都标 {} / 任一人标 {}（{:.0}%）  只有前一份 {} · 只有后一份 {}\n",
            name(&c.code),
            c.both,
            c.n,
            c.agree * 100.0,
            c.only_a,
            c.only_b
        );
    }
    out
}
