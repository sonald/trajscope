//! 05 M5-3: properties of the alignment, on random step sequences.

use proptest::prelude::*;
use tscope_analysis::align::{Op, align, star};

fn seq() -> impl Strategy<Value = Vec<String>> {
    // Few distinct steps, two kinds: matches, changes and gaps all happen.
    prop::collection::vec(
        (0..2u8, 0..4u8).prop_map(|(k, x)| format!("{}:{x}", if k == 0 { "Shell" } else { "Edit" })),
        0..12,
    )
}

proptest! {
    /// Every step of both sides appears once, in order.
    #[test]
    fn align_covers_both_in_order(a in seq(), b in seq()) {
        let (ops, _) = align(&a, &b);
        let (mut i, mut j) = (0, 0);
        for op in ops {
            match op {
                Op::Same(x, y) | Op::Changed(x, y) => { prop_assert_eq!((x, y), (i, j)); i += 1; j += 1; }
                Op::OnlyA(x) => { prop_assert_eq!(x, i); i += 1; }
                Op::OnlyB(y) => { prop_assert_eq!(y, j); j += 1; }
            }
        }
        prop_assert_eq!((i, j), (a.len(), b.len()));
    }

    /// A sequence against itself: every step the same; the score does not depend on the order.
    #[test]
    fn align_is_symmetric_and_exact_on_itself(a in seq(), b in seq()) {
        let (ops, _) = align(&a, &a);
        prop_assert!(ops.iter().all(|o| matches!(o, Op::Same(..))));
        prop_assert_eq!(align(&a, &b).1, align(&b, &a).1);
        // Same and Changed only where the steps are, as named.
        for op in align(&a, &b).0 {
            match op {
                Op::Same(x, y) => prop_assert_eq!(&a[x], &b[y]),
                Op::Changed(x, y) => prop_assert_ne!(&a[x], &b[y]),
                _ => {}
            }
        }
    }

    /// Center star: each sample's steps appear once and in order across the columns; samples
    /// that agree throughout never part.
    #[test]
    fn star_keeps_every_step(seqs in prop::collection::vec(seq(), 1..5)) {
        let s = star(&seqs);
        for (k, sq) in seqs.iter().enumerate() {
            let got: Vec<usize> = s.columns.iter().filter_map(|c| c[k]).collect();
            prop_assert_eq!(got, (0..sq.len()).collect::<Vec<_>>());
        }
        let same = vec![seqs[0].clone(); 3];
        prop_assert_eq!(star(&same).split_at(&same), None);
    }

    /// Where they part: before it every column has the same step in every sample.
    #[test]
    fn star_split_is_the_first_disagreement(seqs in prop::collection::vec(seq(), 2..5)) {
        let s = star(&seqs);
        let at = s.split_at(&seqs);
        let upto = at.map_or(s.columns.len(), |x| x - 1);
        for col in &s.columns[..upto] {
            let sigs: Vec<Option<&String>> = col.iter().enumerate().map(|(k, i)| i.map(|i| &seqs[k][i])).collect();
            prop_assert!(sigs.iter().all(|x| x.is_some() && *x == sigs[0]));
        }
    }
}
