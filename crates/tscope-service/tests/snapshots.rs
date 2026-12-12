//! `--dump` text snapshots of the synthetic fixtures (05 M1-4). Review changes with
//! `cargo insta review`, or accept them with `INSTA_UPDATE=always cargo test -p tscope-service`.

use fixtures_gen::Fixture;
use tscope_service::dump::{DumpOpts, dump};
use tscope_service::{ReaderOpts, Rules, build, is_subagent_path, open};

fn dump_of(fixtures: Vec<Fixture>, name: &str, opts: ReaderOpts, o: DumpOpts) -> String {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures).unwrap();
    let path = dir.path().join(name);
    let t = open(&path).unwrap();
    let opts = ReaderOpts { subagent: is_subagent_path(&path), ..opts };
    dump(&build(&t, &Rules::builtin(), &opts), o)
}

#[test]
fn basic() {
    insta::assert_snapshot!(dump_of(fixtures_gen::basic(), "basic.jsonl", ReaderOpts::default(), DumpOpts::default()));
}

#[test]
fn basic_expanded_with_selection() {
    let opts = ReaderOpts { selected: Some((1, 6)), ..Default::default() };
    insta::assert_snapshot!(dump_of(
        fixtures_gen::basic(),
        "basic.jsonl",
        opts,
        DumpOpts { expand_all: true, turn: Some(1) }
    ));
}

#[test]
fn rounds() {
    insta::assert_snapshot!(dump_of(
        fixtures_gen::rounds(),
        "rounds.jsonl",
        ReaderOpts::default(),
        DumpOpts::default()
    ));
}

#[test]
fn rounds_flat() {
    let mut opts = ReaderOpts::default();
    opts.flat_turns.insert(1);
    insta::assert_snapshot!(dump_of(fixtures_gen::rounds(), "rounds.jsonl", opts, DumpOpts::default()));
}

#[test]
fn messy() {
    insta::assert_snapshot!(dump_of(fixtures_gen::messy(), "messy.jsonl", ReaderOpts::default(), DumpOpts::default()));
}

#[test]
fn subagent() {
    let id = "0b0e0000-0000-4000-8000-000000000003";
    insta::assert_snapshot!(
        "subagent_main",
        dump_of(
            fixtures_gen::subagent(),
            &format!("{id}.jsonl"),
            ReaderOpts::default(),
            DumpOpts { expand_all: true, turn: None }
        )
    );
    insta::assert_snapshot!(
        "subagent_own_file",
        dump_of(
            fixtures_gen::subagent(),
            &format!("{id}/subagents/agent-a5f3c2e1.jsonl"),
            ReaderOpts::default(),
            DumpOpts { expand_all: true, turn: None }
        )
    );
}

fn outline_of(fixtures: Vec<Fixture>, name: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures).unwrap();
    let path = dir.path().join(name);
    let nav = tscope_service::nav::ReaderNav::new(open(&path).unwrap(), is_subagent_path(&path), 0);
    tscope_service::dump::dump_outline(&nav.outline())
}

/// `tscope read --outline`: turns, the subagent under its turn, a compaction and a break.
#[test]
fn outlines() {
    let text = format!(
        "{}\n{}",
        outline_of(fixtures_gen::messy(), "messy.jsonl"),
        outline_of(fixtures_gen::subagent(), "0b0e0000-0000-4000-8000-000000000003.jsonl")
    );
    insta::assert_snapshot!(text);
}

/// A pi session that went back and tried again (`fixtures/pi`, written by pi's own
/// `SessionManager`): the route to the last entry, one note where another was left behind.
#[test]
fn pi_tree() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/pi/tree.jsonl");
    let t = open(&path).unwrap();
    let opts = ReaderOpts::default();
    insta::assert_snapshot!(dump(&build(&t, &Rules::builtin(), &opts), DumpOpts { expand_all: true, turn: None }));
}

/// `tscope read <file> --dump --tab overview` (05 M2-8).
fn overview_of(fixtures: Vec<Fixture>, name: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures).unwrap();
    let path = dir.path().join(name);
    let t = open(&path).unwrap();
    let opts = ReaderOpts { subagent: is_subagent_path(&path), ..Default::default() };
    tscope_service::overview::dump(&tscope_service::overview::build(&build(&t, &Rules::builtin(), &opts), &t))
}

#[test]
fn overviews() {
    let mut out = String::new();
    for (fx, name) in [
        (fixtures_gen::basic(), "basic.jsonl"),
        (fixtures_gen::messy(), "messy.jsonl"),
        (fixtures_gen::rounds(), "rounds.jsonl"),
        (fixtures_gen::subagent(), "0b0e0000-0000-4000-8000-000000000003.jsonl"),
    ] {
        out.push_str(&format!("=== {name}\n{}\n", overview_of(fx, name)));
    }
    let pi = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/pi/tree.jsonl");
    let t = open(&pi).unwrap();
    let m = build(&t, &Rules::builtin(), &ReaderOpts::default());
    out.push_str(&format!("=== pi tree\n{}", tscope_service::overview::dump(&tscope_service::overview::build(&m, &t))));
    insta::assert_snapshot!(out);
}
