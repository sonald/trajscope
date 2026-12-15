//! 01 L-4: how two people's labels agree, worked out by hand on a small made-up set.

use tscope_service::labels::{agree, dump_agreement, read_export};
use tscope_store::labels::{Label, Labels, default_codebook};

fn l(traj: u64, seq: Option<u32>, code: &str) -> Label {
    Label { traj, path: format!("/x/{traj}.jsonl"), seq, code: code.into(), note: String::new(), at: 1 }
}

#[test]
fn agreement_between_two_people() {
    let a = vec![
        l(1, None, "pass"),
        l(2, None, "pass"),
        l(3, None, "fail"),
        l(4, None, "pass"),
        l(6, None, "pass"),
        l(1, Some(10), "first_fail"),
    ];
    let mut b = vec![
        l(1, None, "pass"),
        l(2, None, "fail"),
        l(3, None, "fail"),
        l(4, None, "pass"),
        l(7, None, "fail"),
        l(1, Some(10), "first_fail"),
        l(3, Some(4), "first_fail"),
    ];
    // A note is not a label to compare, and alone does not make a trajectory compared.
    b.push(Label { note: "看过".into(), ..l(5, None, "note") });
    let cb = default_codebook();
    let g = agree(&a, &b, &cb);
    assert_eq!((g.common, g.common_whole, g.only_a, g.only_b), (4, 4, 1, 1));
    let got: Vec<_> =
        g.codes.iter().map(|c| (c.code.as_str(), c.whole, c.n, c.both, c.only_a, c.only_b, c.neither)).collect();
    assert_eq!(
        got,
        [("pass", true, 4, 2, 1, 0, 1), ("fail", true, 4, 1, 0, 1, 2), ("first_fail", false, 2, 1, 0, 1, 0)]
    );
    // pass: po 3/4, pe 3/4·1/2 + 1/4·1/2 = 1/2, κ = 1/2; first_fail on steps: overlap 1/2, no κ.
    let k: Vec<_> = g.codes.iter().map(|c| (c.agree, c.kappa.map(|k| (k * 1000.0).round() / 1000.0))).collect();
    assert_eq!(k, [(0.75, Some(0.5)), (0.75, Some(0.5)), (0.5, None)]);
    let text = dump_agreement(&g, &cb);
    assert!(
        text.starts_with(
            "两人都标过的轨迹 4 条（只有前一份标过 1 条，只有后一份标过 1 条）；其中两人都给了整条标注的 4 条"
        ),
        "{text}"
    );
    assert!(text.contains("整条  通过  一致 3/4（75%）  κ 0.50"), "{text}");
    assert!(text.contains("步上的标注不算一致率和 κ"), "{text}");
    assert!(text.contains("步上  首个失败  两人都标 1 / 任一人标 2（50%）  只有前一份 0 · 只有后一份 1"), "{text}");
    // Both always say the same: kappa cannot be worked out, agreement is total.
    let g = agree(&[l(1, None, "pass")], &[l(1, None, "pass")], &cb);
    assert_eq!((g.codes[0].agree, g.codes[0].kappa), (1.0, None));
    // Only one person judged trajectory 2 as a whole: it is not a whole place, and its steps
    // count only for the step codes.
    let g = agree(&[l(1, None, "pass"), l(2, Some(3), "first_fail")], &[l(1, None, "pass"), l(2, None, "fail")], &cb);
    assert_eq!((g.common, g.common_whole), (2, 1));
    let pass = g.codes.iter().find(|c| c.code == "pass" && c.whole).unwrap();
    assert_eq!(pass.n, 1);
    assert!(g.codes.iter().all(|c| c.code != "fail"), "{:?}", g.codes);
}

/// What `tscope labels export` wrote reads back for the comparison.
#[test]
fn exports_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let db = Labels::open(dir.path()).unwrap();
    db.add(&l(1, None, "pass")).unwrap();
    db.add(&l(1, Some(3), "first_fail")).unwrap();
    let (labels, cb) = read_export(&db.export().unwrap()).unwrap();
    assert_eq!(labels.len(), 2);
    assert_eq!(cb, default_codebook());
    assert!(read_export("{\"traj\": 1}").is_err());
}
