//! Aligning trajectories (05 M5-3, 02 §6.2): a step's signature is what it did (its kind and
//! command, path or pattern); two trajectories are aligned globally (Needleman–Wunsch); a group
//! of samples is aligned to its center (center star), and the first column where they stop
//! agreeing is where they part.

use serde::Serialize;
use tscope_model::{EventKind, ToolCall, Trajectory};

/// What a step did, without how it was worded around it: kind, then the command (or path, or
/// pattern) with its whitespace folded.
pub fn signature(c: &ToolCall) -> String {
    let what = c.command.as_deref().or(c.path.as_deref()).or(c.pattern.as_deref()).unwrap_or(&c.name);
    format!("{:?}:{}", c.kind, what.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The signatures of a trajectory's steps (its tool calls), with their seqs.
pub fn steps(t: &Trajectory) -> Vec<(u32, String)> {
    t.events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::ToolCall(c) => Some((e.seq, signature(c))),
            _ => None,
        })
        .collect()
}

/// One column of an alignment of two sequences.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    /// The same step in both: indexes in a and b.
    Same(usize, usize),
    /// Different steps of the same kind at the same place.
    Changed(usize, usize),
    /// Only in a.
    OnlyA(usize),
    /// Only in b.
    OnlyB(usize),
}

const SAME: i32 = 2;
const KIND: i32 = 0;
const OTHER: i32 = -2;
const GAP: i32 = -1;

fn kind(s: &str) -> &str {
    s.split(':').next().unwrap_or(s)
}

fn pair(a: &str, b: &str) -> i32 {
    if a == b {
        SAME
    } else if kind(a) == kind(b) {
        KIND
    } else {
        OTHER
    }
}

/// The best global alignment of `a` and `b` and its score; the same inputs always give the same
/// alignment.
pub fn align<S: AsRef<str>>(a: &[S], b: &[S]) -> (Vec<Op>, i32) {
    let (n, m) = (a.len(), b.len());
    let mut score = vec![vec![0i32; m + 1]; n + 1];
    for (i, row) in score.iter_mut().enumerate() {
        row[0] = i as i32 * GAP;
    }
    for (j, cell) in score[0].iter_mut().enumerate() {
        *cell = j as i32 * GAP;
    }
    for i in 1..=n {
        for j in 1..=m {
            let diag = score[i - 1][j - 1] + pair(a[i - 1].as_ref(), b[j - 1].as_ref());
            score[i][j] = diag.max(score[i - 1][j] + GAP).max(score[i][j - 1] + GAP);
        }
    }
    let mut ops = Vec::with_capacity(n.max(m));
    let (mut i, mut j) = (n, m);
    // Walking back from the end, on a tie: the same step first, then a gap, then a change, so
    // gaps fall late and changed steps line up where the samples part.
    while i > 0 || j > 0 {
        let diag = i > 0 && j > 0 && score[i][j] == score[i - 1][j - 1] + pair(a[i - 1].as_ref(), b[j - 1].as_ref());
        let same = diag && a[i - 1].as_ref() == b[j - 1].as_ref();
        if same {
            ops.push(Op::Same(i - 1, j - 1));
            i -= 1;
            j -= 1;
        } else if i > 0 && score[i][j] == score[i - 1][j] + GAP {
            ops.push(Op::OnlyA(i - 1));
            i -= 1;
        } else if j > 0 && score[i][j] == score[i][j - 1] + GAP {
            ops.push(Op::OnlyB(j - 1));
            j -= 1;
        } else {
            ops.push(Op::Changed(i - 1, j - 1));
            i -= 1;
            j -= 1;
        }
    }
    ops.reverse();
    (ops, score[n][m])
}

/// A group aligned to its center: for each column of the center (and the steps others add),
/// each sample's step index there, or None.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Star {
    /// The sample the others are aligned to.
    pub center: usize,
    /// Columns: one entry per sample.
    pub columns: Vec<Vec<Option<usize>>>,
}

impl Star {
    /// The first column (from 1) where the samples do not all take the same step; None when
    /// they agree throughout.
    pub fn split_at<S: AsRef<str>>(&self, seqs: &[Vec<S>]) -> Option<usize> {
        self.columns
            .iter()
            .position(|col| {
                let mut sigs = col.iter().enumerate().map(|(k, at)| at.map(|i| seqs[k][i].as_ref().to_string()));
                let first = sigs.next().flatten();
                first.is_none() || sigs.any(|s| s != first)
            })
            .map(|i| i + 1)
    }
}

/// Center-star alignment of several sequences: the center is the one closest to all others
/// (highest summed score), each other is aligned to it, and the alignments are merged on the
/// center's steps.
pub fn star<S: AsRef<str>>(seqs: &[Vec<S>]) -> Star {
    let n = seqs.len();
    if n == 0 {
        return Star { center: 0, columns: Vec::new() };
    }
    let mut sums = vec![0i64; n];
    for i in 0..n {
        for j in i + 1..n {
            let (_, s) = align(&seqs[i], &seqs[j]);
            sums[i] += s as i64;
            sums[j] += s as i64;
        }
    }
    // Highest sum; on a tie the first.
    let center = (0..n).max_by_key(|&i| (sums[i], std::cmp::Reverse(i))).unwrap_or(0);
    let c = &seqs[center];
    // Per center step, and before it, what each other sample has.
    // inserts[p][k]: steps of sample k placed before center step p (p == c.len(): after all).
    let mut at: Vec<Vec<Option<usize>>> = vec![vec![None; n]; c.len()];
    let mut inserts: Vec<Vec<Vec<usize>>> = vec![vec![Vec::new(); n]; c.len() + 1];
    for (p, slot) in at.iter_mut().enumerate() {
        slot[center] = Some(p);
    }
    for k in (0..n).filter(|&k| k != center) {
        let (ops, _) = align(c, &seqs[k]);
        let mut next_center = 0;
        for op in ops {
            match op {
                Op::Same(i, j) | Op::Changed(i, j) => {
                    at[i][k] = Some(j);
                    next_center = i + 1;
                }
                Op::OnlyA(i) => next_center = i + 1,
                Op::OnlyB(j) => inserts[next_center][k].push(j),
            }
        }
    }
    let mut columns = Vec::new();
    for p in 0..=c.len() {
        // Steps the others add before center step p, each in a column of its own.
        let most = inserts[p].iter().map(Vec::len).max().unwrap_or(0);
        for r in 0..most {
            columns.push((0..n).map(|k| inserts[p][k].get(r).copied()).collect());
        }
        if p < c.len() {
            columns.push(at[p].clone());
        }
    }
    Star { center, columns }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Vec<String> {
        s.split_whitespace().map(|x| format!("Shell:{x}")).collect()
    }

    #[test]
    fn two_sequences() {
        let (ops, _) = align(&v("a b c d"), &v("a x c d e"));
        assert_eq!(ops, [Op::Same(0, 0), Op::Changed(1, 1), Op::Same(2, 2), Op::Same(3, 3), Op::OnlyB(4)]);
        let (ops, _) = align(&v("a b c"), &v("a c"));
        assert_eq!(ops, [Op::Same(0, 0), Op::OnlyA(1), Op::Same(2, 1)]);
    }

    #[test]
    fn a_group_parts_where_one_differs() {
        let seqs = [v("grep open edit submit"), v("grep open run submit"), v("grep open edit2")];
        let s = star(&seqs);
        assert_eq!(s.split_at(&seqs), Some(3));
        let same = [v("a b"), v("a b")];
        assert_eq!(star(&same).split_at(&same), None);
    }
}
