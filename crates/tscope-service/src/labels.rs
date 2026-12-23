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
    /// The rest, in the query's order.
    pub todo: Vec<Todo>,
}

/// One trajectory in the queue.
#[derive(Clone, Debug, PartialEq)]
pub struct Todo {
    pub traj: u64,
    pub path: String,
    pub title: String,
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
        let Some(traj) = r[id].as_ref() else { continue };
        if labelled.contains(traj) {
            out.done += 1;
        } else {
            let name = title.and_then(|i| r[i].clone()).unwrap_or_default();
            out.todo.push(Todo { traj: traj.parse().unwrap_or(0), path, title: name });
        }
    }
    out.total = out.done + out.todo.len();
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

/// The codebook in the index folder (the default one when there is no labels file yet).
pub fn codebook(data: &Path) -> Vec<Code> {
    Labels::read(data).and_then(|l| l.codebook()).unwrap_or_default()
}

/// What the review page says under its title.
pub const LEAD: &str = "按查询排一个队，一条条看过去；标过的就离开队";

/// The codes the queue's capitals set on a whole trajectory (design/v4 B3): the codebook's in
/// its order, each as its key in capitals, but not 首个失败 (it is on a step) nor a key that is
/// not a letter; a capital the page has a key of its own for (`M`, the note) yields to it, and
/// that code comes back second so the hint can say so.
pub fn queue_keys(codebook: &[Code], taken: &[String]) -> (Vec<(String, Code)>, Vec<Code>) {
    let mut keys: Vec<(String, Code)> = Vec::new();
    let mut yielded = Vec::new();
    for c in codebook {
        let up = c.key.to_uppercase();
        if c.code == "first_fail" || up == c.key.to_lowercase() || keys.iter().any(|(k, _)| *k == up) {
            continue;
        }
        if taken.contains(&up) {
            yielded.push(c.clone());
        } else {
            keys.push((up, c.clone()));
        }
    }
    (keys, yielded)
}

/// The label keys beside the page keys, for the keymap's conflict check (scope, key, name):
/// in the reader the codebook's keys mark a step and their capitals the whole trajectory; in
/// the review queue the capitals mark the whole trajectory.
pub fn key_extra(codebook: &[Code]) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for c in codebook {
        out.push(("reader".to_string(), c.key.clone(), c.name.clone()));
        let up = c.key.to_uppercase();
        if up != c.key {
            out.push(("reader".to_string(), up, format!("整条{}", c.name)));
        }
    }
    for (k, c) in queue_keys(codebook, &[]).0 {
        out.push(("review".to_string(), k, c.name.clone()));
    }
    out
}

/// What took one off the queue: its labels, every one of them new (nothing in the queue has
/// any), which an undo takes off again.
#[derive(Clone, Debug, PartialEq)]
pub struct Took {
    pub traj: u64,
    pub path: String,
    pub title: String,
    pub labels: Vec<Label>,
}

impl Took {
    /// "整条标了 失败，写了一条笔记，从队里拿掉了".
    pub fn text(&self, codebook: &[Code]) -> String {
        let name = |c: &str| codebook.iter().find(|x| x.code == c).map_or(c.to_string(), |x| x.name.clone());
        let whole: Vec<String> = self
            .labels
            .iter()
            .filter(|l| l.seq.is_none() && l.code != tscope_store::labels::NOTE)
            .map(|l| name(&l.code))
            .collect();
        let steps: HashSet<u32> =
            self.labels.iter().filter(|l| l.code != tscope_store::labels::NOTE).filter_map(|l| l.seq).collect();
        let notes = self.labels.iter().filter(|l| l.code == tscope_store::labels::NOTE).count();
        let mut said = Vec::new();
        if !whole.is_empty() {
            said.push(format!("整条标了 {}", whole.join("、")));
        }
        if !steps.is_empty() {
            said.push(format!("标了 {} 步", steps.len()));
        }
        match notes {
            0 => {}
            1 => said.push("写了一条笔记".into()),
            n => said.push(format!("写了 {n} 条笔记")),
        }
        said.push("从队里拿掉了".into());
        said.join("，")
    }
}

/// 审查 (01 L-3, design/v4 B3): the queue for a query, as a page. A capital label key marks
/// the one under the cursor whole and it leaves the queue; so does one opened, labelled and
/// come back from. Going on past one unlabelled is skipping it; past the last, the queue is
/// seen through, and the skipped ones can make a queue again. Ctrl+Z puts the last one taken
/// off back, its labels off.
#[derive(Clone, Debug, PartialEq)]
pub struct Review {
    /// The query in the box (being edited, or a bad one with `failed` saying why).
    pub query: String,
    /// The query the queue is from.
    pub ran: String,
    pub queue: Option<Queue>,
    pub failed: Option<String>,
    pub tz_offset_min: i32,
    /// The rows shown, as on 会话: the first [`SHOWN`] of the queue.
    pub rows: Vec<crate::home::HomeRow>,
    /// Gone past unlabelled since the queue was made.
    pub skipped: HashSet<u64>,
    /// Taken off since the queue was made.
    pub labelled: usize,
    /// Gone past the last one.
    pub finished: bool,
    /// The last one taken off.
    pub took: Option<Took>,
}

/// One trajectory's row when the index has no row for it (it went away meanwhile).
fn bare_row(t: &Todo) -> crate::home::HomeRow {
    let title =
        if t.title.is_empty() { t.path.rsplit('/').next().unwrap_or(&t.path).to_string() } else { t.title.clone() };
    crate::home::HomeRow { path: t.path.clone(), title, ..Default::default() }
}

impl Review {
    pub fn open(data: &Path, now: i64, tz_offset_min: i32) -> Review {
        let mut r = Review {
            query: ALL.to_string(),
            ran: ALL.to_string(),
            queue: None,
            failed: None,
            tz_offset_min,
            rows: Vec::new(),
            skipped: HashSet::new(),
            labelled: 0,
            finished: false,
            took: None,
        };
        r.run(data, now);
        r
    }

    /// Work the queue out for the query in the box: a new queue, nothing skipped yet. A bad
    /// query keeps the last queue and says what is wrong.
    pub fn run(&mut self, data: &Path, now: i64) {
        if self.query.trim().is_empty() {
            self.query = ALL.to_string();
        }
        if self.work_out(data, now) {
            self.skipped.clear();
            (self.labelled, self.finished, self.took) = (0, false, None);
        }
    }

    fn work_out(&mut self, data: &Path, now: i64) -> bool {
        match queue(data, &self.query, now) {
            Ok(q) => {
                self.rows = rows_of(data, &q.todo, now, self.tz_offset_min);
                self.queue = Some(q);
                self.ran = self.query.clone();
                self.failed = None;
                true
            }
            Err(e) => {
                self.failed = Some(format!("{e:#}"));
                false
            }
        }
    }

    /// Work the queue out again from the query it came from (on the way back from the reader);
    /// an edit that did not run is dropped. One that has left meanwhile (labelled) is what
    /// [`Review::undo`] puts back.
    pub fn refresh(&mut self, data: &Path, now: i64) {
        let before: Vec<Todo> = self.queue.as_ref().map(|q| q.todo.clone()).unwrap_or_default();
        let shown = std::mem::take(&mut self.rows);
        self.query = self.ran.clone();
        if !self.work_out(data, now) {
            self.rows = shown;
            return;
        }
        let left: HashSet<u64> =
            self.queue.as_ref().map(|q| q.todo.iter().map(|t| t.traj).collect()).unwrap_or_default();
        let gone: Vec<&Todo> = before.iter().filter(|t| !left.contains(&t.traj)).collect();
        if gone.is_empty() {
            return;
        }
        self.labelled += gone.len();
        let labels = Labels::read(data).and_then(|l| l.list(Some(gone[0].traj))).unwrap_or_default();
        if !labels.is_empty() {
            let t = gone[0];
            let title = shown.iter().find(|r| r.path == t.path).map_or_else(|| bare_row(t).title, |r| r.title.clone());
            self.took = Some(Took { traj: t.traj, path: t.path.clone(), title, labels });
        }
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The path of row `i`.
    pub fn path(&self, i: usize) -> Option<&str> {
        self.rows.get(i).map(|r| r.path.as_str())
    }

    /// Going on from row `i` unlabelled: skipped. From the last, the queue is seen through.
    pub fn skip(&mut self, i: usize) {
        let Some(t) = self.queue.as_ref().and_then(|q| q.todo.get(i)) else { return };
        self.skipped.insert(t.traj);
        if i + 1 >= self.len() {
            self.finished = true;
        }
    }

    /// The skipped ones make a queue again (from the top).
    pub fn again(&mut self) {
        self.skipped.clear();
        self.finished = false;
    }

    /// A capital label key on row `i`: the code on the whole trajectory, and it leaves the
    /// queue. None when the key is not one of [`queue_keys`].
    pub fn mark(&mut self, data: &Path, i: usize, key: &str, taken: &[String], at: i64) -> Option<Result<()>> {
        let codebook = codebook(data);
        let code = queue_keys(&codebook, taken).0.into_iter().find(|(k, _)| k == key)?.1;
        let t = self.queue.as_ref()?.todo.get(i)?.clone();
        let label = Label { traj: t.traj, path: t.path.clone(), seq: None, code: code.code, note: String::new(), at };
        Some(
            Labels::open(data)
                .and_then(|l| l.add(&label).and_then(|_| l.snapshot()))
                .map(|_| self.take(i, vec![label])),
        )
    }

    /// `M` on row `i`: a note on the whole trajectory, and it leaves the queue.
    pub fn note(&mut self, data: &Path, i: usize, text: &str, at: i64) -> Result<()> {
        let Some(t) = self.queue.as_ref().and_then(|q| q.todo.get(i)).cloned() else { return Ok(()) };
        if text.trim().is_empty() {
            return Ok(());
        }
        Labels::open(data)?.set_note(t.traj, &t.path, None, text, at)?;
        let label = Label {
            traj: t.traj,
            path: t.path.clone(),
            seq: None,
            code: tscope_store::labels::NOTE.into(),
            note: text.trim().into(),
            at,
        };
        self.take(i, vec![label]);
        Ok(())
    }

    /// Row `i` off the queue, as labelled.
    fn take(&mut self, i: usize, labels: Vec<Label>) {
        let Some(q) = &mut self.queue else { return };
        if i >= q.todo.len() {
            return;
        }
        let t = q.todo.remove(i);
        q.done += 1;
        let row = if i < self.rows.len() { self.rows.remove(i) } else { bare_row(&t) };
        // One past the shown rows comes up into view.
        if self.rows.len() < SHOWN && q.todo.len() > self.rows.len() {
            let more = &q.todo[self.rows.len()..self.rows.len() + 1];
            self.rows.extend(more.iter().map(bare_row));
        }
        self.labelled += 1;
        self.finished = self.finished && !self.rows.is_empty();
        self.took = Some(Took { traj: t.traj, path: t.path, title: row.title, labels });
    }

    /// Ctrl+Z: the last one taken off back, its labels off. Where it is in the queue again.
    pub fn undo(&mut self, data: &Path, now: i64) -> Option<Result<usize>> {
        let took = self.took.take()?;
        if let Err(e) = Labels::open(data).and_then(|l| l.remove(&took.labels)) {
            self.took = Some(took);
            return Some(Err(e));
        }
        self.query = self.ran.clone();
        self.work_out(data, now);
        self.labelled = self.labelled.saturating_sub(1);
        self.skipped.remove(&took.traj);
        self.finished = false;
        let at = self.queue.as_ref().and_then(|q| q.todo.iter().position(|t| t.traj == took.traj)).unwrap_or(0);
        Some(Ok(at.min(self.len().saturating_sub(1))))
    }

    /// "12 条看过了 · 还有 34 条": labelled before or now, and skipped, are seen.
    pub fn seen(&self) -> (usize, usize) {
        let Some(q) = &self.queue else { return (0, 0) };
        let skipped = q.todo.iter().filter(|t| self.skipped.contains(&t.traj)).count();
        (q.done + skipped, q.total)
    }

    pub fn vm(&self, codebook: &[Code]) -> ReviewVm {
        let (seen, total) = self.seen();
        let q = self.queue.as_ref();
        let progress =
            if q.is_some() { format!("{seen} 条看过了 · 还有 {} 条", total - seen) } else { String::new() };
        let skipped = q.map_or(0, |q| q.todo.iter().filter(|t| self.skipped.contains(&t.traj)).count());
        let empty = match q {
            None => None,
            Some(q) if q.total == 0 => {
                Some(Empty {
                    head: "这个查询没有挑出任何轨迹".into(), sub: "改一下查询再运行".into(), again: false
                })
            }
            Some(q) if q.todo.is_empty() => Some(Empty {
                head: format!("这一队 {} 条都标过了", q.total),
                sub: if self.labelled > 0 { format!("这次标了 {} 条", self.labelled) } else { String::new() },
                again: false,
            }),
            Some(q) if self.finished => Some(Empty {
                head: format!("这一队 {} 条都看过了", q.total),
                sub: format!("这次标了 {} 条、跳过 {skipped} 条；跳过的还能再排一队", self.labelled),
                again: true,
            }),
            _ => None,
        };
        ReviewVm {
            lead: LEAD.into(),
            query: self.query.clone(),
            progress,
            seen,
            total,
            rows: self.rows.iter().map(crate::sessions::row_json).collect(),
            more: q.map_or(0, |q| q.todo.len().saturating_sub(self.rows.len())),
            failed: self.failed.clone(),
            empty,
            took: self.took.as_ref().map(|t| TookVm { text: t.text(codebook), title: t.title.clone() }),
        }
    }
}

/// The rows for the first [`SHOWN`] of the queue, as on 会话.
fn rows_of(data: &Path, todo: &[Todo], now: i64, tz: i32) -> Vec<crate::home::HomeRow> {
    let Ok(store) = crate::index::open_store_reader(data) else {
        return todo.iter().take(SHOWN).map(bare_row).collect();
    };
    let by_id: std::collections::HashMap<u64, tscope_store::TrajRow> =
        store.all_trajectories().unwrap_or_default().into_iter().map(|t| (t.traj_id, t)).collect();
    todo.iter()
        .take(SHOWN)
        .map(|t| match by_id.get(&t.traj) {
            Some(row) => crate::home::session_row(&store, row, now, tz),
            None => bare_row(t),
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct ReviewVm {
    pub lead: String,
    pub query: String,
    /// "12 条看过了 · 还有 34 条"
    pub progress: String,
    pub seen: usize,
    pub total: usize,
    /// As 会话's rows.
    pub rows: Vec<serde_json::Value>,
    /// How many more there are past the rows given.
    pub more: usize,
    pub failed: Option<String>,
    /// When the queue has nothing to show: why.
    pub empty: Option<Empty>,
    /// 刚才: the last one taken off.
    pub took: Option<TookVm>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Empty {
    pub head: String,
    pub sub: String,
    /// The skipped ones can make a queue again (Enter).
    pub again: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct TookVm {
    pub text: String,
    pub title: String,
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
