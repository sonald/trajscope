//! A dataset's task table (05 M3-3, board Data-tasks): its trajectories grouped by task, how
//! many samples passed, average steps, how they ended; filtered by 有对有错 / 全对 / 全错 /
//! 未评测. Worked out in SQL on the index.
//!
//! A sample passed when the row says it was resolved; else when its reward reaches the
//! mapping's pass line; else, with a reward but no line, when the reward is above 0. A sample
//! with neither is not evaluated, and a task counts only its evaluated samples.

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
}

impl Verdict {
    pub const TABS: [Verdict; 5] =
        [Verdict::All, Verdict::Mixed, Verdict::AllPassed, Verdict::AllFailed, Verdict::NotEvaluated];

    pub fn text(self) -> &'static str {
        match self {
            Verdict::All => "全部",
            Verdict::Mixed => "有对有错",
            Verdict::AllPassed => "全对",
            Verdict::AllFailed => "全错",
            Verdict::NotEvaluated => "未评测",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskRow {
    pub task_id: String,
    pub samples: usize,
    pub evaluated: usize,
    pub passed: usize,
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
    /// "3 / 4", or "未评测".
    pub fn passed_text(&self) -> String {
        if self.evaluated == 0 { "未评测".into() } else { format!("{} / {}", self.passed, self.evaluated) }
    }

    pub fn ending_text(&self) -> String {
        match self.endings.as_slice() {
            [] => String::new(),
            [(e, _)] => e.clone(),
            [(e, n), rest @ ..] => format!("{e} {n} 条，另有 {} 种", rest.len()),
        }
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
    pub counts: [usize; 5],
    /// The tasks under the chosen tab.
    pub rows: Vec<TaskRow>,
    /// Judge columns with answers on this dataset (passed trials only).
    pub judges: Vec<String>,
}

/// Whether a sample passed: true, false, or NULL when it was not evaluated (SQL).
const PASSED: &str = "CASE WHEN resolved IS NOT NULL THEN resolved \
     WHEN reward IS NOT NULL AND pass_at IS NOT NULL THEN reward >= pass_at - 1e-9 \
     WHEN reward IS NOT NULL THEN reward > 0 ELSE NULL END";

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

pub fn tasks(q: &Query, dataset: &str, tab: Verdict) -> Result<TaskTable> {
    let sql = format!(
        "SELECT coalesce(task_id, native_id) AS task, count(*) AS samples,
                count(passed) AS evaluated, count(*) FILTER (WHERE passed) AS ok,
                avg(n_tool_calls) AS steps, min(path) AS first
         FROM (SELECT *, {PASSED} AS passed FROM trajectories WHERE harness = 'dataset' AND dataset = {})
         GROUP BY 1 ORDER BY 1",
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
        let verdict = match (evaluated, passed) {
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
    let tabs: Vec<String> = Verdict::TABS
        .iter()
        .zip(t.counts)
        .map(|(v, n)| if *v == tab { format!("[{} {n}]", v.text()) } else { format!("{} {n}", v.text()) })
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
