//! A dataset's task table (05 M3-3, board Data-tasks): its trajectories grouped by task, how
//! many samples passed, average steps, how they ended; filtered by 有对有错 / 全对 / 全错 /
//! 未评测. Worked out in SQL on the index.
//!
//! A sample's result is the index's `outcomes` view (06 M6-15, [`crate::outcome`]): what the
//! evaluation said (resolved; else the reward against the mapping's pass line; else a reward
//! above 0), unless the mapping counts its ending as the environment's problem, unless a person
//! said otherwise on the whole trajectory. A task counts only its scored samples (passed or
//! not); environment problems are counted apart, and so are a person's 改判.

use anyhow::Result;
use tscope_query::Query;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Verdict {
    #[default]
    All,
    /// Some evaluated samples passed and some did not.
    Mixed,
    AllPassed,
    AllFailed,
    /// No sample was evaluated.
    NotEvaluated,
    /// No sample was scored, and some were the environment's problem.
    Infra,
}

impl Verdict {
    pub const TABS: [Verdict; 6] =
        [Verdict::All, Verdict::Mixed, Verdict::AllPassed, Verdict::AllFailed, Verdict::NotEvaluated, Verdict::Infra];

    pub fn text(self) -> &'static str {
        match self {
            Verdict::All => "全部",
            Verdict::Mixed => "有对有错",
            Verdict::AllPassed => "全对",
            Verdict::AllFailed => "全错",
            Verdict::NotEvaluated => "未评测",
            Verdict::Infra => "环境问题",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskRow {
    pub task_id: String,
    pub samples: usize,
    /// Scored: passed or not (environment problems are not).
    pub evaluated: usize,
    pub passed: usize,
    /// Samples that were the environment's problem.
    pub infra: usize,
    /// Samples a person's verdict changed.
    pub changed: usize,
    /// Tool calls per sample, averaged.
    pub avg_steps: f64,
    /// How the samples ended, the most common first, in plain words.
    pub endings: Vec<(String, usize)>,
    pub verdict: Verdict,
    /// The task's first sample, to open.
    pub first_path: String,
    /// Per judge column of [`TaskTable::judges`]: "是 2 / 4" (of the samples it answered), or
    /// empty. Only answers a passed trial vouches for (05 M5-7).
    pub judged: Vec<String>,
}

impl TaskRow {
    /// "3 / 4"; "环境问题" when no sample is scored and some were the environment's; "未评测".
    pub fn passed_text(&self) -> String {
        match (self.evaluated, self.infra) {
            (0, 0) => "未评测".into(),
            (0, _) => "环境问题".into(),
            (e, _) => format!("{} / {e}", self.passed),
        }
    }

    /// How the samples ended; first, when there are any, the environment problems and 改判.
    pub fn ending_text(&self) -> String {
        let mut parts = Vec::new();
        if self.infra > 0 {
            parts.push(format!("环境问题 {}", self.infra));
        }
        if self.changed > 0 {
            parts.push(format!("改判 {}", self.changed));
        }
        match self.endings.as_slice() {
            [] => {}
            [(e, _)] => parts.push(e.clone()),
            [(e, n), rest @ ..] => parts.push(format!("{e} {n} 条，另有 {} 种", rest.len())),
        }
        parts.join(" · ")
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskTable {
    pub dataset: String,
    pub tasks: usize,
    pub trajectories: usize,
    /// Samples per task when all tasks have the same number.
    pub per_task: Option<usize>,
    /// Tasks under each tab, in [`Verdict::TABS`] order.
    pub counts: [usize; 6],
    /// The tasks under the chosen tab.
    pub rows: Vec<TaskRow>,
    /// Judge columns with answers on this dataset (passed trials only).
    pub judges: Vec<String>,
}

impl TaskTable {
    /// The tabs to show, with their counts: 环境问题 only when some task is under it.
    pub fn tabs(&self) -> Vec<(Verdict, usize)> {
        Verdict::TABS.iter().copied().zip(self.counts).filter(|(v, n)| *v != Verdict::Infra || *n > 0).collect()
    }
}

/// The tab after (or before) `cur` among those `t` shows (Tab / Shift+Tab).
pub fn next_tab(t: Option<&TaskTable>, cur: Verdict, forward: bool) -> Verdict {
    let tabs: Vec<Verdict> = match t {
        Some(t) => t.tabs().into_iter().map(|(v, _)| v).collect(),
        None => Verdict::TABS[..5].to_vec(),
    };
    let n = tabs.len();
    let i = tabs.iter().position(|v| *v == cur).unwrap_or(0);
    tabs[if forward { (i + 1) % n } else { (i + n - 1) % n }]
}

/// The datasets in the index: (name, trajectories, tasks).
pub fn datasets(q: &Query) -> Result<Vec<(String, usize, usize)>> {
    let t = q.table(
        "SELECT dataset, count(*), count(DISTINCT coalesce(task_id, native_id)) FROM trajectories \
         WHERE harness = 'dataset' GROUP BY 1 ORDER BY 1",
    )?;
    let n = |v: &Option<String>| v.as_deref().and_then(|v| v.parse().ok()).unwrap_or(0);
    Ok(t.rows.iter().map(|r| (r[0].clone().unwrap_or_default(), n(&r[1]), n(&r[2]))).collect())
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// How a run ended, in plain words.
pub fn ending(status: &str) -> String {
    let s = status.to_ascii_lowercase();
    if s.contains("context") {
        "上下文用尽".into()
    } else if s.contains("cost") {
        "花费用尽".into()
    } else if s.contains("step") || s.contains("turn") || s.contains("max_iter") {
        "步数用尽".into()
    } else if s.contains("timeout") || s.contains("time") {
        "超时".into()
    } else if s.contains("error") || s.contains("fail") {
        "出错".into()
    } else if s.contains("submit") || s.contains("finish") || s.contains("success") || s.contains("done") {
        "提交".into()
    } else {
        status.to_string()
    }
}

/// The tasks of `dataset` in the order its rows came (where each task's first row is), under
/// `tab`.
pub fn tasks(q: &Query, dataset: &str, tab: Verdict) -> Result<TaskTable> {
    let sql = format!(
        "SELECT coalesce(t.task_id, t.native_id) AS task, count(*) AS samples,
                count(*) FILTER (WHERE o.outcome IN ('pass', 'fail')) AS evaluated,
                count(*) FILTER (WHERE o.outcome = 'pass') AS ok,
                avg(t.n_tool_calls) AS steps, min(t.path) AS first,
                count(*) FILTER (WHERE o.outcome = 'infra') AS infra,
                count(*) FILTER (WHERE o.overridden) AS changed,
                min(TRY_CAST(regexp_extract(t.native_id, '#([0-9]+)(?:#[0-9]+)?$', 1) AS BIGINT)) AS first_row
         FROM trajectories t JOIN outcomes o ON o.traj_id = t.traj_id
         WHERE t.harness = 'dataset' AND t.dataset = {}
         GROUP BY 1 ORDER BY first_row, 1",
        quote(dataset)
    );
    let t = q.table(&sql)?;
    let ends = q.table(&format!(
        "SELECT coalesce(task_id, native_id), exit_status, count(*) FROM trajectories
         WHERE harness = 'dataset' AND dataset = {} AND exit_status IS NOT NULL GROUP BY 1, 2",
        quote(dataset)
    ))?;
    let n = |v: &Option<String>| v.as_deref().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    // The judge columns: the `judged` view holds only vouched answers.
    let judged = q.table(&format!(
        "SELECT coalesce(t.task_id, t.native_id), j.judge, count(*) FILTER (WHERE j.verdict = 'yes'), count(*)
         FROM trajectories t JOIN judged j ON j.traj_id = t.traj_id
         WHERE t.harness = 'dataset' AND t.dataset = {} GROUP BY 1, 2 ORDER BY 2",
        quote(dataset)
    ))?;
    let mut table = TaskTable { dataset: dataset.to_string(), ..Default::default() };
    for r in &judged.rows {
        let j = r[1].clone().unwrap_or_default();
        if !table.judges.contains(&j) {
            table.judges.push(j);
        }
    }
    let mut all = Vec::new();
    for r in &t.rows {
        let (samples, evaluated, passed) = (n(&r[1]) as usize, n(&r[2]) as usize, n(&r[3]) as usize);
        let (infra, changed) = (n(&r[6]) as usize, n(&r[7]) as usize);
        let verdict = match (evaluated, passed) {
            (0, _) if infra > 0 => Verdict::Infra,
            (0, _) => Verdict::NotEvaluated,
            (e, p) if p == e => Verdict::AllPassed,
            (_, 0) => Verdict::AllFailed,
            _ => Verdict::Mixed,
        };
        let mut endings: Vec<(String, usize)> = Vec::new();
        for e in ends.rows.iter().filter(|e| e[0] == r[0]) {
            let (name, k) = (ending(e[1].as_deref().unwrap_or_default()), n(&e[2]) as usize);
            match endings.iter_mut().find(|x| x.0 == name) {
                Some(x) => x.1 += k,
                None => endings.push((name, k)),
            }
        }
        endings.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        all.push(TaskRow {
            task_id: r[0].clone().unwrap_or_default(),
            samples,
            evaluated,
            passed,
            infra,
            changed,
            avg_steps: n(&r[4]),
            endings,
            verdict,
            first_path: r[5].clone().unwrap_or_default(),
            judged: table
                .judges
                .iter()
                .map(|j| {
                    judged
                        .rows
                        .iter()
                        .find(|x| x[0] == r[0] && x[1].as_deref() == Some(j.as_str()))
                        .map_or(String::new(), |x| format!("是 {} / {}", n(&x[2]) as usize, n(&x[3]) as usize))
                })
                .collect(),
        });
    }
    table.tasks = all.len();
    table.trajectories = all.iter().map(|r| r.samples).sum();
    let sizes: std::collections::BTreeSet<usize> = all.iter().map(|r| r.samples).collect();
    table.per_task = (sizes.len() == 1).then(|| *sizes.first().expect("one size"));
    for (i, v) in Verdict::TABS.iter().enumerate() {
        table.counts[i] = all.iter().filter(|r| *v == Verdict::All || r.verdict == *v).count();
    }
    table.rows = all.into_iter().filter(|r| tab == Verdict::All || r.verdict == tab).collect();
    Ok(table)
}

/// Text for `tscope dataset tasks`.
pub fn dump(t: &TaskTable, tab: Verdict) -> String {
    let mut s = format!("{}：{} 道题，{} 条轨迹", t.dataset, t.tasks, t.trajectories);
    if let Some(k) = t.per_task {
        s += &format!("，每题 {k} 条采样");
    }
    s.push('\n');
    let tabs: Vec<String> = t
        .tabs()
        .into_iter()
        .map(|(v, n)| if v == tab { format!("[{} {n}]", v.text()) } else { format!("{} {n}", v.text()) })
        .collect();
    s += &tabs.join("  ");
    s.push('\n');
    for r in &t.rows {
        s += &format!("{}  通过 {}  平均 {:.0} 步  {}", r.task_id, r.passed_text(), r.avg_steps, r.ending_text());
        for (j, v) in t.judges.iter().zip(&r.judged).filter(|(_, v)| !v.is_empty()) {
            s += &format!("  {j} {v}");
        }
        s.push('\n');
    }
    s
}

/// For a front end: the datasets in the index at `data` (read-only).
pub fn datasets_at(data: &std::path::Path) -> Result<Vec<(String, usize, usize)>> {
    let store = crate::index::open_store_reader(data)?;
    datasets(&Query::open(&store)?)
}

/// For a front end: a dataset's task table from the index at `data` (read-only).
pub fn tasks_at(data: &std::path::Path, dataset: &str, tab: Verdict) -> Result<TaskTable> {
    let store = crate::index::open_store_reader(data)?;
    tasks(&Query::open(&store)?, dataset, tab)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endings_in_plain_words() {
        assert_eq!(ending("submitted (exit_context)"), "上下文用尽");
        assert_eq!(ending("submitted (exit_cost)"), "花费用尽");
        assert_eq!(ending("submitted"), "提交");
        assert_eq!(ending("max_steps"), "步数用尽");
        assert_eq!(ending("weird"), "weird");
    }
}
