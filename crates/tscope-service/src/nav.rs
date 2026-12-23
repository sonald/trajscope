//! Reading one session with the keyboard: which turn is shown, which row has focus, which step
//! is open, which page. Front ends draw [`ReaderNav::rows`] and pass keys to [`ReaderNav::key`];
//! they keep no reading state of their own (02 §7.1), so both ends behave the same (03 §7).

use std::collections::{HashMap, HashSet};
use std::io;
use std::mem;
use std::path::Path;
use std::sync::Arc;

use serde::Serialize;
use tscope_model::{EventKind, Millis, Trajectory, TurnOrigin};

use crate::activity::Rules;
use crate::detail::{CopyItem, RawView, StepDetail, copy_items, raw_view, step_detail};
use crate::dump::DumpOpts;
use crate::reader::{Block, NoteKind, ReaderModel, ReaderOpts, StepStatus, StepVm, TurnVm, build, duration_text};
use crate::strip::{Kind, Strip};

pub const BUILTIN_KEYMAP: &str = crate::keymap::BUILTIN;

/// How much of a note shows beside its step or in the header (a cut one ends in …).
pub const NOTE_SHOWN: usize = 24;

/// The note box: a note on one step, or on the whole trajectory (`seq` None).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NoteBox {
    pub seq: Option<u32>,
    /// What it is on, for the box's title: "第 2.3 步", "整条会话".
    pub what: String,
    pub draft: String,
    /// The note that was there when the box opened.
    pub had: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Down,
    Up,
    Enter,
    Close,
    Back,
    PrevTurn,
    NextTurn,
    NextHighlight,
    PrevHighlight,
    OpenRaw,
    ToggleFlat,
    Help,
    /// Tabs by number (design/v4): 概览 (1), 对话 (2), 改动 (3), 原文 (4).
    ShowOverview,
    ShowConvo,
    ShowChanges,
    ShowRaw,
    /// The 复制 menu of the selected step (03 §7 `c`).
    CopyMenu,
    /// `/`: type a search in this session (03 §2.2).
    Search,
    /// End: go to the latest turn and follow it as the session is written (01 LV-2).
    Follow,
    /// 回放 on the session strip (06 M6-11, design/v4): start, pause, go on; and its speed.
    Replay,
    ReplayFaster,
    ReplaySlower,
    /// 改动 page: between the files and one file's changes (design/v4 B1).
    NextColumn,
    /// 原文 page: the record's structure or its source text.
    ViewMode,
}

impl Action {
    fn parse(s: &str) -> Option<Action> {
        Some(match s {
            "down" => Action::Down,
            "up" => Action::Up,
            "enter" => Action::Enter,
            "close" => Action::Close,
            "back" => Action::Back,
            "prev_turn" => Action::PrevTurn,
            "next_turn" => Action::NextTurn,
            "next_highlight" => Action::NextHighlight,
            "prev_highlight" => Action::PrevHighlight,
            "open_raw" => Action::OpenRaw,
            "toggle_flat" => Action::ToggleFlat,
            "help" => Action::Help,
            "show_overview" => Action::ShowOverview,
            "show_convo" => Action::ShowConvo,
            "show_changes" => Action::ShowChanges,
            "show_raw" => Action::ShowRaw,
            "copy_menu" => Action::CopyMenu,
            "search" => Action::Search,
            "follow" => Action::Follow,
            "replay" => Action::Replay,
            "replay_faster" => Action::ReplayFaster,
            "replay_slower" => Action::ReplaySlower,
            "next_column" => Action::NextColumn,
            "view_mode" => Action::ViewMode,
            _ => return None,
        })
    }
}

/// Key name → action: the default keys of the reader's actions in `shared/keys.toml`.
pub fn keymap(toml_text: &str) -> Result<HashMap<String, Action>, String> {
    // The reader's part of the key table (`shared/keys.toml`): each default key of its actions.
    // A key you changed reaches the reader as the action's first default (keymap::translate).
    let km = crate::keymap::Keymap::parse(toml_text)?;
    let mut out = HashMap::new();
    for scope in ["reader", "reader.replay", "reader.changes", "reader.raw"] {
        let s = km.scope(scope).ok_or_else(|| format!("keymap: no {scope} scope"))?;
        for a in &s.actions {
            let short = a.id.rsplit('.').next().unwrap_or_default();
            if let Some(action) = Action::parse(short) {
                for k in &a.defaults {
                    // A page's own keys are looked up as "reader.raw:tab" first (ReaderNav::key).
                    let k = if scope.contains('.') && scope != "reader.replay" {
                        format!("{scope}:{k}")
                    } else {
                        k.clone()
                    };
                    out.insert(k, action);
                }
            }
        }
    }
    // The terminal names the space bar " ".
    if let Some(a) = out.get("space").copied() {
        out.insert(" ".into(), a);
    }
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Page {
    /// 概览 (03 §3.1): built from the records, no model.
    Overview,
    Convo,
    /// 改动 (03 §3.3): each file's changes, read back from the records.
    Changes,
    Raw,
}

impl Page {
    /// The pages that sum up the session: their rows open the conversation at a step, and
    /// Backspace comes back (03 §8 C6).
    pub fn sums_up(self) -> bool {
        matches!(self, Page::Overview | Page::Changes)
    }
}

/// How the detail shows a step's fields (03 §8 C1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// 渲染: the command, the output folded to head and tail.
    #[default]
    Rendered,
    /// 源文本: the decoded input as JSON and the decoded output.
    Source,
    /// 原始写法: the input and output exactly as written in the file, escapes and all.
    Literal,
    /// 解析后: JSON written inside strings, parsed (only offered where there is some).
    Parsed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RowKind {
    Prompt,
    Text,
    Reply,
    Thinking,
    Note,
    Round,
    Segment,
    Step,
    Reads,
}

/// 模型写的 under one turn on the 概览.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TurnSummary {
    pub turn: usize,
    pub text: String,
    /// "（第 2、5 步）", or empty.
    pub cites: String,
}

/// One line of the conversation pane, ready to draw.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub kind: RowKind,
    pub depth: u8,
    /// Stable within a turn: `t3.r2`, `t3.s5`, `t3.n7` (step 7), `t3.x12` (event seq 12).
    pub key: String,
    /// Small label on the left: the step number, or the tag of a step ("读", "测试").
    pub lead: String,
    pub tag: String,
    pub title: String,
    /// At most one fact (03 §12.1): a summary, an outcome.
    pub fact: String,
    /// Right-aligned: duration.
    pub right: String,
    /// Command text shown faint after a step title.
    pub detail: Option<String>,
    /// The title is a command, a path or a pattern: drawn in the monospace face.
    pub mono: bool,
    pub failed: bool,
    /// `Some` for rows that fold.
    pub open: Option<bool>,
    pub selected: bool,
    pub focused: bool,
    pub focusable: bool,
    /// Matches the search, or holds a row that does.
    pub hit: bool,
    /// The event the row is: a turn's message, a step.
    pub seq: Option<u32>,
    /// Labels on it, by name (05 M5-4).
    pub marks: Vec<String>,
    /// Where a round or a step is in its turn (design/v4), when the session has clock times.
    pub track: Option<Track>,
}

/// A stretch of a turn as fractions of the turn's time: where it is, and what it was.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Track {
    pub a: f32,
    pub b: f32,
    pub parts: Vec<(Kind, f32, f32)>,
}

/// One entry of the back history (04 C6): a place in this reader, or the reader one level up,
/// left when a subagent was entered (03 §6.1). Each level keeps its own fold state, because row
/// keys like `t3.n7` repeat between a session and its subagents.
enum Place {
    Here { turn: usize, focus: Option<String>, selected: Option<(usize, usize)>, page: Page, file: usize },
    Up(Box<Level>),
}

struct Level {
    traj: Trajectory,
    opts: ReaderOpts,
    model: ReaderModel,
    turn: usize,
    page: Page,
    focus: Option<String>,
    highlight: Option<usize>,
    /// What was entered from here, for the breadcrumb: "子代理 Find slow queries".
    entered: String,
    /// The call that started the subagent entered from here (its stretch is framed on the
    /// session strip).
    call_seq: Option<u32>,
}

/// The reader when a replay started: folds, the selected step, the turn on screen.
type ReplayBase = (HashMap<String, bool>, Option<(usize, usize)>, usize);

pub struct ReaderNav {
    pub traj: Trajectory,
    rules: Rules,
    pub opts: ReaderOpts,
    pub model: ReaderModel,
    /// Position in `model.turns` of the turn on screen.
    pub turn: usize,
    pub page: Page,
    /// The file picked on the 改动 page (its place in [`ReaderNav::changed_files`]).
    pub changes_file: usize,
    /// 改动 page: which column has the keys (0 the files, 1 the picked file's changes), and
    /// the entry picked in the second (0 is 合起来看 when the file has it).
    pub changes_col: usize,
    pub changes_item: usize,
    /// 原文 page: the line picked (from 1), and whether the record is shown as its source text.
    pub raw_line: Option<u32>,
    pub raw_source: bool,
    raw_cache: std::cell::RefCell<Option<(CacheKey, Arc<crate::raw::Lines>)>>,
    pub help: bool,
    focus: Option<String>,
    highlight: Option<usize>,
    history: Vec<Place>,
    keys: HashMap<String, Action>,
    /// Extra output lines shown for this selection ("展开").
    output_more: (Option<(usize, usize)>, usize),
    pub mode: Mode,
    /// The 复制 menu is open: number keys pick an entry.
    pub copy_menu: bool,
    /// Text the front end should put on the clipboard, once.
    copied: Option<CopyItem>,
    /// The search box has the keys: the front end types into it and calls [`ReaderNav::set_query`].
    pub searching: bool,
    pub query: String,
    /// Events that match, in order, and the one jumped to last.
    hits: Vec<u32>,
    hit_set: HashSet<u32>,
    hit: Option<usize>,
    corpus: Option<crate::search::Corpus>,
    /// A row the front end should bring into view, once (a search hit that is not a step).
    reveal: Option<String>,
    /// Stay on the latest turn as the session grows (01 LV-2). The front end turns it off
    /// when you scroll up; moving to another turn turns it off; End turns it on.
    pub following: bool,
    /// Growth that arrived while a subagent was open, applied on the way back.
    pending: Vec<(Option<Trajectory>, Vec<tscope_model::Subagent>)>,
    /// 回放 on the 时间线 page (06 M6-11).
    pub replay: Option<crate::lanes::Replay>,
    /// The reader as it was when the replay started (folds, selection, turn), and the event the
    /// replay is at: each moment shows that reader plus a jump to the event, so playing up to a
    /// moment and jumping straight there show the same.
    replay_base: Option<ReplayBase>,
    replay_seq: Option<u32>,
    /// A whole new reading that arrived while a subagent was open (it replaces `pending`).
    pending_whole: Option<Trajectory>,
    /// A dataset sample's group (itself included), in sample order.
    pub siblings: Vec<std::path::PathBuf>,
    /// Labels (05 M5-4): the index folder once the front end knows it. `labels.db` is made
    /// by the first mark, not by opening a reader.
    labels_dir: Option<std::path::PathBuf>,
    labels: std::cell::RefCell<Option<tscope_store::labels::Labels>>,
    /// What the last mark did, for the status line: "标了 通过", "去掉 通过".
    pub marked: Option<String>,
    /// The note box (01 L-1), while open: `m` on a step, `M` on the whole trajectory.
    pub note: Option<NoteBox>,
    /// The LLM features, when they are on (05 M5-6).
    llm: Option<crate::ask::LlmCtx>,
    /// 问这条会话 / 回合摘要, while open.
    pub ask: Option<crate::ask::AskPanel>,
    /// Turn summaries the model wrote (asked for now or before), for the 概览.
    pub summaries: Option<tscope_analysis::llm::Answer>,
    /// A request for the front end to run, and the one whose answer is awaited.
    work: Option<crate::ask::Work>,
    /// Ids are unique in the process: an answer for another reader (a session left while
    /// its request ran) is dropped, not shown here.
    awaited: Option<u64>,
    looking: Option<u64>,
    /// The session strip and the 改动, kept while the session is the same: (file, events,
    /// subagent depth) they were made from.
    strip_cache: std::cell::RefCell<Option<(CacheKey, Arc<Strip>)>>,
    /// Inside a subagent: the session's own strip, which the top row keeps showing.
    top_strip: std::cell::RefCell<Option<Arc<Strip>>>,
    changes_cache: std::cell::RefCell<Option<(CacheKey, Arc<crate::changes::Changes>)>>,
}

type CacheKey = (String, usize, usize);

impl ReaderNav {
    pub fn new(traj: Trajectory, subagent: bool, tz_offset_min: i32) -> Self {
        let rules = Rules::builtin();
        let opts = ReaderOpts { subagent, tz_offset_min, ..Default::default() };
        let model = build(&traj, &rules, &opts);
        // Start on the first turn you wrote, not on what came before it.
        let turn = model.turns.iter().position(|t| t.prompt_seq.is_some()).unwrap_or(0);
        let mut nav = ReaderNav {
            traj,
            rules,
            opts,
            model,
            turn,
            page: Page::Convo,
            changes_file: 0,
            changes_col: 0,
            changes_item: 0,
            raw_line: None,
            raw_source: false,
            raw_cache: Default::default(),
            help: false,
            focus: None,
            highlight: None,
            history: Vec::new(),
            keys: keymap(BUILTIN_KEYMAP).expect("built-in keymap"),
            output_more: (None, 0),
            mode: Mode::default(),
            copy_menu: false,
            copied: None,
            searching: false,
            query: String::new(),
            hits: Vec::new(),
            hit_set: HashSet::new(),
            hit: None,
            corpus: None,
            reveal: None,
            following: false,
            pending: Vec::new(),
            replay: None,
            replay_base: None,
            replay_seq: None,
            pending_whole: None,
            siblings: Vec::new(),
            labels_dir: None,
            labels: Default::default(),
            marked: None,
            note: None,
            llm: None,
            ask: None,
            summaries: None,
            work: None,
            awaited: None,
            looking: None,
            strip_cache: Default::default(),
            top_strip: Default::default(),
            changes_cache: Default::default(),
        };
        if nav.traj.harness == tscope_model::Harness::Dataset {
            nav.siblings = crate::sample::siblings(Path::new(&nav.traj.path));
        }
        nav.focus_first();
        nav
    }

    /// The key of the focused conversation row (`t3.n7`), if any.
    pub fn focus_key(&self) -> Option<&str> {
        self.focus.as_deref()
    }

    /// A dataset sample's card (05 M3-5); None for a session.
    pub fn card(&self) -> Option<crate::sample::Card> {
        self.traj.eval.as_ref()?;
        let o = self
            .with_labels(false, |l| crate::outcome::of(&self.traj, Some(l)))
            .unwrap_or_else(|| crate::outcome::of(&self.traj, None));
        crate::sample::card(&self.traj, &self.siblings, &o)
    }

    /// Another sample of the same task (`[` / `]` on a dataset sample): `delta` places on,
    /// wrapping. False when there is no other sample or it cannot be read.
    pub fn switch_sample(&mut self, delta: isize) -> bool {
        if self.siblings.len() < 2 || self.depth() > 0 {
            return false;
        }
        let me = self.siblings.iter().position(|p| p == Path::new(&self.traj.path)).unwrap_or(0) as isize;
        let n = self.siblings.len() as isize;
        let next = self.siblings[((me + delta).rem_euclid(n)) as usize].clone();
        let Ok(t) = crate::open(&next) else { return false };
        let (page, tz) = (self.page, self.opts.tz_offset_min);
        let siblings = std::mem::take(&mut self.siblings);
        let labels = (self.labels_dir.take(), self.labels.take());
        let llm = self.llm.take();
        *self = ReaderNav::new(t, false, tz);
        self.siblings = siblings;
        (self.labels_dir, self.labels) = (labels.0, labels.1.into());
        if let Some(ctx) = llm {
            self.attach_llm(ctx);
        }
        self.page = page;
        true
    }

    /// The session grew (see [`crate::follow::Follower`]): new records read on from the last
    /// ones, and subagents that are new or changed. Keeps the place; when following, moves
    /// on to a new latest turn.
    pub fn grow(&mut self, delta: Option<Trajectory>, subagents: Vec<tscope_model::Subagent>) {
        if self.depth() > 0 {
            self.pending.push((delta, subagents));
            return;
        }
        let was_last = self.turn + 1 >= self.model.turns.len();
        if let Some(d) = delta {
            self.traj.extend(d);
        }
        for s in subagents {
            match self.traj.subagents.iter_mut().find(|x| x.agent_id == s.agent_id) {
                Some(x) => *x = s,
                None => self.traj.subagents.push(s),
            }
        }
        self.corpus = None;
        self.rebuild();
        if !self.query.is_empty() {
            let q = std::mem::take(&mut self.query);
            self.set_query(&q);
        }
        if self.following && was_last && self.page == Page::Convo {
            self.go_latest();
        }
    }

    /// The file was read again whole (a pi session, a Codex rollout): show the new reading and
    /// keep the place, the open step, the search and following, as far as they still exist.
    /// A pi session can now show another branch, so turns from the old one may be gone.
    pub fn replace(&mut self, traj: Trajectory) {
        if self.depth() > 0 {
            self.pending.clear();
            self.pending_whole = Some(traj);
            return;
        }
        let was_last = self.turn + 1 >= self.model.turns.len();
        self.traj = traj;
        self.corpus = None;
        self.model = build(&self.traj, &self.rules, &self.opts);
        let turns = self.model.turns.len();
        if self.turn >= turns {
            self.turn = turns.saturating_sub(1);
            self.opts.selected = None;
            self.copy_menu = false;
        }
        self.rebuild();
        if !self.query.is_empty() {
            let q = std::mem::take(&mut self.query);
            self.set_query(&q);
        }
        if self.following && was_last && self.page == Page::Convo {
            self.go_latest();
        }
    }

    /// Whether Backspace has somewhere to go back to inside this reader.
    pub fn can_go_back(&self) -> bool {
        !self.history.is_empty()
    }

    /// Whether a key is bound to going back.
    /// Where the reader's keys go now, innermost first (`shared/keys.toml` scopes), in the
    /// order [`ReaderNav::key`] tries them.
    pub fn scopes(&self) -> Vec<&'static str> {
        use crate::ask::Stage;
        if self.note.is_some() {
            return vec!["reader.note"];
        }
        if let Some(p) = &self.ask {
            return vec![match p.stage {
                Stage::Typing => "reader.ask",
                Stage::Confirm => "reader.ask.confirm",
                Stage::Waiting => "reader.ask.waiting",
                Stage::Answer | Stage::Failed => "reader.ask.answer",
            }];
        }
        if self.searching {
            return vec!["reader.search"];
        }
        if self.copy_menu {
            return vec!["reader.copy"];
        }
        if self.replay.is_some() {
            return vec!["reader.replay"];
        }
        vec![match self.page {
            Page::Changes => "reader.changes",
            Page::Raw => "reader.raw",
            _ => "reader",
        }]
    }

    pub fn is_back_key(&self, key: &str) -> bool {
        self.keys.get(key) == Some(&Action::Back)
    }

    /// Go to the latest turn, its last row focused.
    fn go_latest(&mut self) {
        let last = self.model.turns.len().saturating_sub(1);
        if last != self.turn {
            self.turn = last;
            self.opts.selected = None;
            self.copy_menu = false;
            self.rebuild();
        }
        self.focus = self.rows().into_iter().rev().find(|r| r.focusable).map(|r| r.key);
    }

    pub fn current(&self) -> Option<&TurnVm> {
        self.model.turns.get(self.turn)
    }

    /// The step whose detail is open: (turn index from 1, step number from 1).
    pub fn selected(&self) -> Option<(usize, usize)> {
        self.opts.selected
    }

    pub fn selected_step(&self) -> Option<&StepVm> {
        let (ti, n) = self.opts.selected?;
        let t = self.model.turns.iter().find(|t| t.index == ti)?;
        crate::reader::steps_in(t).into_iter().find(|s| s.n == n)
    }

    pub fn detail(&self) -> Option<io::Result<StepDetail>> {
        let more = if self.output_more.0 == self.opts.selected { self.output_more.1 } else { 0 };
        self.selected_step().map(|s| step_detail(&self.traj, s.seq, more))
    }

    /// What the conversation's detail pane shows when no step is open (design/v4: it is always
    /// open): the current turn's first highlighted step, else its first step.
    pub fn preview(&self) -> Option<(usize, StepVm, io::Result<StepDetail>)> {
        let t = self.current()?;
        let steps = crate::reader::steps_in(t);
        let flagged = self
            .model
            .highlights
            .iter()
            .filter(|h| h.turn == t.index)
            .find_map(|h| h.step)
            .and_then(|n| steps.iter().find(|s| s.n == n));
        let s = flagged.or(steps.first())?;
        Some((t.index, (*s).clone(), step_detail(&self.traj, s.seq, 0)))
    }

    /// Search this session. The first search reads the tool outputs back from the file.
    pub fn set_query(&mut self, q: &str) {
        let q = q.trim();
        if q == self.query {
            return;
        }
        self.query = q.to_string();
        self.hit = None;
        self.hits = if q.is_empty() {
            Vec::new()
        } else {
            let corpus = self.corpus.get_or_insert_with(|| crate::search::Corpus::build(&self.traj));
            let found = corpus.find(q);
            // Only what the reader shows a row for; one walk of the model for all of them.
            let shown = self.shown_seqs();
            found.into_iter().filter(|seq| shown.contains(seq)).collect()
        };
        self.hit_set = self.hits.iter().copied().collect();
    }

    /// A search belongs to one trajectory: entering or leaving a subagent drops it.
    fn clear_search(&mut self) {
        self.searching = false;
        self.query.clear();
        self.hits.clear();
        self.hit_set.clear();
        self.hit = None;
        self.corpus = None;
        self.reveal = None;
    }

    /// How many hits, and which one was jumped to last (from 1).
    pub fn hits(&self) -> (usize, Option<usize>) {
        (self.hits.len(), self.hit.map(|i| i + 1))
    }

    /// The row to bring into view after a search jump, once.
    pub fn take_reveal(&mut self) -> Option<String> {
        self.reveal.take()
    }

    /// Every event the reader shows a row for.
    fn shown_seqs(&self) -> HashSet<u32> {
        fn walk(b: &Block, out: &mut HashSet<u32>) {
            match b {
                Block::Step(s) => {
                    out.insert(s.seq);
                }
                Block::Reads { steps, .. } => out.extend(steps.iter().map(|s| s.seq)),
                Block::Text { seq, .. } | Block::Thinking { seq, .. } | Block::Note { seq, .. } => {
                    out.insert(*seq);
                }
                Block::Segment(sg) => sg.items.iter().for_each(|b| walk(b, out)),
                Block::Round(r) => r.blocks.iter().for_each(|b| walk(b, out)),
            }
        }
        let mut out = HashSet::new();
        for t in &self.model.turns {
            out.extend(t.prompt_seq);
            t.blocks.iter().for_each(|b| walk(b, &mut out));
        }
        out
    }

    /// Where an event is shown: turn position, row key, step number for tool calls.
    fn locate(&self, seq: u32) -> Option<(usize, String, Option<usize>)> {
        fn walk(b: &Block, seq: u32, turn: usize) -> Option<(String, Option<usize>)> {
            match b {
                Block::Step(s) if s.seq == seq => Some((format!("t{turn}.n{}", s.n), Some(s.n))),
                Block::Reads { steps, .. } => {
                    steps.iter().find(|s| s.seq == seq).map(|s| (format!("t{turn}.n{}", s.n), Some(s.n)))
                }
                Block::Text { seq: s, .. } | Block::Thinking { seq: s, .. } | Block::Note { seq: s, .. }
                    if *s == seq =>
                {
                    Some((format!("t{turn}.x{seq}"), None))
                }
                Block::Segment(sg) => sg.items.iter().find_map(|b| walk(b, seq, turn)),
                Block::Round(r) => r.blocks.iter().find_map(|b| walk(b, seq, turn)),
                _ => None,
            }
        }
        self.model.turns.iter().enumerate().find_map(|(pos, t)| {
            if t.prompt_seq == Some(seq) {
                return Some((pos, format!("t{}.p", t.index), None));
            }
            t.blocks.iter().find_map(|b| walk(b, seq, t.index)).map(|(k, n)| (pos, k, n))
        })
    }

    fn jump_hit(&mut self, d: isize) {
        let n = self.hits.len();
        if n == 0 {
            return;
        }
        let next = match self.hit {
            None if d > 0 => 0,
            None => n - 1,
            Some(i) => (i as isize + d).rem_euclid(n as isize) as usize,
        };
        self.hit = Some(next);
        self.go_to_seq(self.hits[next]);
    }

    /// Show the event `seq`: its turn, the step it is (selected) or the text opened where it
    /// sits, scrolled into view. Returns false when no turn shows it.
    pub fn go_to_seq(&mut self, seq: u32) -> bool {
        let Some((pos, key, step)) = self.locate(seq) else { return false };
        // n and N go on from here when it is one of the search's hits.
        if let Some(i) = self.hits.iter().position(|&h| h == seq) {
            self.hit = Some(i);
        }
        if pos != self.turn {
            self.go_turn(Some(pos));
        }
        let index = self.model.turns[pos].index;
        match step {
            Some(n) => self.select(index, n),
            None => {
                // Text between steps can sit inside a folded round or segment: open them.
                for id in containers_of_seq(&self.model.turns[pos], seq) {
                    self.opts.expand.insert(id, true);
                }
                self.rebuild();
            }
        }
        self.reveal = Some(key);
        true
    }

    /// What the 复制 menu offers for the selected step.
    pub fn copy_items(&self) -> Vec<CopyItem> {
        match self.detail() {
            Some(Ok(d)) => copy_items(&d, &self.traj.path),
            _ => Vec::new(),
        }
    }

    /// Pick entry `i` of the 复制 menu; the front end takes it with [`ReaderNav::take_copied`].
    pub fn copy(&mut self, i: usize) {
        if let Some(item) = self.copy_items().into_iter().nth(i) {
            self.copied = Some(item);
            self.copy_menu = false;
        }
    }

    pub fn take_copied(&mut self) -> Option<CopyItem> {
        self.copied.take()
    }

    /// The 复制 ▾ button.
    pub fn toggle_copy_menu(&mut self) {
        if self.copy_menu {
            self.copy_menu = false;
        } else {
            self.act(Action::CopyMenu);
        }
    }

    pub fn set_mode(&mut self, m: Mode) {
        self.mode = m;
    }

    /// "展开" under folded output: show more of the selected step's output.
    pub fn more_output(&mut self) {
        if self.output_more.0 != self.opts.selected {
            self.output_more = (self.opts.selected, 0);
        }
        self.output_more.1 += crate::detail::OUTPUT_MORE_LINES;
    }

    /// The steps before and after the selected one in its turn (the detail's footer).
    pub fn neighbours(&self) -> (Option<&StepVm>, Option<&StepVm>) {
        let Some((ti, n)) = self.opts.selected else { return (None, None) };
        let Some(t) = self.model.turns.iter().find(|t| t.index == ti) else { return (None, None) };
        let steps = crate::reader::steps_in(t);
        let Some(at) = steps.iter().position(|s| s.n == n) else { return (None, None) };
        (at.checked_sub(1).map(|i| steps[i]), steps.get(at + 1).copied())
    }

    /// Select step `n` of the turn on screen, opening the round and segment it is in.
    pub fn select_step(&mut self, n: usize) {
        if let Some(index) = self.current().map(|t| t.index) {
            self.select(index, n);
        }
    }

    /// Where the reader is: the turn shown (its number) and the step open in it.
    pub fn place(&self) -> (usize, Option<usize>) {
        let turn = self.current().map_or(0, |t| t.index);
        let step = self.opts.selected.filter(|(t, _)| *t == turn).map(|(_, n)| n);
        (turn, step)
    }

    /// Where you are, to keep for 接着看 (the home page's card): the place, the step in a few
    /// words, the event it is at, and `now`.
    pub fn here(&self, path: &str, title: &str, now: i64) -> crate::home::Place {
        let (turn, step) = self.place();
        let s = step.and(self.selected_step());
        let what = s.map(|s| {
            let w = s.detail.as_deref().and_then(|d| d.lines().next()).unwrap_or(&s.title);
            let w: String = if w.chars().count() > 40 { w.chars().take(39).chain(['…']).collect() } else { w.into() };
            if s.status == crate::reader::StepStatus::Failed { format!("{w} 失败的那一步") } else { w }
        });
        let seq = s.map(|s| s.seq).or_else(|| self.current().and_then(|t| t.prompt_seq));
        crate::home::Place { path: path.into(), title: title.into(), turn, step, what, seq, at: Some(now) }
    }

    /// Go back to a place from [`ReaderNav::place`] (as far as the session still has it).
    pub fn go_to_place(&mut self, turn: usize, step: Option<usize>) {
        if let Some(pos) = self.model.turns.iter().position(|t| t.index == turn) {
            self.go_turn(Some(pos));
            if let Some(n) = step {
                self.select(turn, n);
            }
            self.reveal = Some(match step {
                Some(n) => format!("t{turn}.n{n}"),
                None => format!("t{turn}.p"),
            });
        }
    }

    /// A click on a tab, or its number key.
    pub fn show_page(&mut self, page: Page) {
        match (self.page, page) {
            (a, b) if a == b => {}
            // Keep the step you are on now (03 §8 C3); drop the place `o` or `5` saved.
            (Page::Raw, Page::Convo) => {
                self.drop_convo_place();
                self.page = Page::Convo;
            }
            (Page::Raw, p) if p.sums_up() => {
                self.drop_convo_place();
                self.page = p;
            }
            (_, Page::Raw) => {
                self.push();
                self.page = Page::Raw;
                self.raw_line = self.raw_target().and_then(|s| self.traj.event(s)).map(|e| e.span.line);
                self.raw_source = false;
            }
            (_, p) => self.page = p,
        }
    }

    fn drop_convo_place(&mut self) {
        if matches!(self.history.last(), Some(Place::Here { page: Page::Convo, .. })) {
            self.history.pop();
        }
    }

    /// The 概览 page of what is shown (the session, or the subagent entered).
    pub fn overview(&self) -> crate::overview::Overview {
        crate::overview::build(&self.model, &self.traj)
    }

    /// From the 概览 or 改动: show event `seq` in the conversation; Backspace comes back
    /// (03 §8 C6).
    pub fn open_at(&mut self, seq: u32) {
        let from = self.page;
        self.push();
        self.page = Page::Convo;
        if !self.go_to_seq(seq) {
            self.history.pop();
            self.page = from;
        }
    }

    /// The 时间线 page of what is shown, on a track `width` pixels (or columns) wide; while a
    /// replay is on, only what had happened by its playhead.
    pub fn timeline(&self, width: f64) -> crate::lanes::Timeline {
        let until = self.replay.as_ref().map(|r| {
            let whole = crate::lanes::timeline(&self.model, &self.traj, 1.0);
            whole.at_played(r.played)
        });
        crate::lanes::timeline_until(&self.model, &self.traj, width, until)
    }

    /// Where the replay is: the moment on a track `width` wide, if one is on.
    pub fn replay_moment(&self, width: f64) -> Option<crate::lanes::Moment> {
        let r = self.replay.as_ref()?;
        let tl = crate::lanes::timeline(&self.model, &self.traj, width);
        Some(tl.moment(tl.at_played(r.played)))
    }

    /// The replay in a line: "▶ 回放 10× · 12:03:15 · 工具在跑 · 第 3 回合第 5 步".
    pub fn replay_line(&self) -> Option<String> {
        let r = self.replay.as_ref()?;
        let m = self.replay_moment(1.0)?;
        let secs = m.at.div_euclid(1000) + self.opts.tz_offset_min as i64 * 60;
        let day = secs.rem_euclid(86_400);
        let clock = format!("{:02}:{:02}:{:02}", day / 3600, (day % 3600) / 60, day % 60);
        let end = self.timeline(1.0).end.is_some_and(|e| m.at >= e);
        let state = if r.playing {
            "▶ 回放"
        } else if end {
            "回放完了"
        } else {
            "⏸ 回放停着"
        };
        let what = match m.lane {
            Some(crate::lanes::Lane::You) => "等你",
            Some(crate::lanes::Lane::Model) => "模型在写",
            Some(crate::lanes::Lane::Tools) => "工具在跑",
            Some(crate::lanes::Lane::Subagents) => "子代理在跑",
            None if m.seq.is_none() => "还没开始",
            None => "离开或等后台任务",
        };
        let place = match (self.selected(), self.current()) {
            (Some((t, n)), _) => format!("第 {t} 回合第 {n} 步"),
            (None, Some(t)) => format!("第 {} 回合", t.index),
            _ => String::new(),
        };
        Some(
            [format!("{state} {}×", r.speed), clock, what.to_string(), place]
                .into_iter()
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
        )
    }

    /// Space: start a replay from the beginning (in the conversation), pause it, go on; at the
    /// end, again from the beginning.
    pub fn replay_toggle(&mut self) {
        match &mut self.replay {
            None => {
                self.show_page(Page::Convo);
                self.replay_base = Some((self.opts.expand.clone(), self.opts.selected, self.turn));
                self.replay_seq = None;
                self.replay = Some(crate::lanes::Replay::default());
            }
            Some(r) if !r.playing => {
                let tl = crate::lanes::timeline(&self.model, &self.traj, 1.0);
                if tl.end.is_some_and(|e| r.played >= tl.played(e)) {
                    r.played = 0;
                }
                r.playing = true;
            }
            Some(r) => r.playing = false,
        }
        self.replay_show();
    }

    /// `dt` milliseconds of the wall clock went by: the replay plays on.
    pub fn replay_tick(&mut self, dt: i64) {
        let tl = crate::lanes::timeline(&self.model, &self.traj, 1.0);
        let Some(r) = &mut self.replay else { return };
        r.tick(&tl, dt);
        self.replay_show();
    }

    /// Put the replay's playhead `played` milliseconds in (absences left out), paused or not.
    pub fn replay_seek(&mut self, played: i64) {
        let tl = crate::lanes::timeline(&self.model, &self.traj, 1.0);
        let end = tl.end.map_or(0, |e| tl.played(e));
        if self.replay.is_none() {
            self.replay_toggle();
        }
        if let Some(r) = &mut self.replay {
            r.played = played.clamp(0, end);
        }
        self.replay_show();
    }

    /// Whether a replay is playing on screen: the front end should tick it.
    pub fn replay_playing(&self) -> bool {
        self.replay.as_ref().is_some_and(|r| r.playing)
    }

    /// Stop the replay; the reader stays where it got to.
    pub fn replay_stop(&mut self) {
        self.replay = None;
        self.replay_base = None;
        self.replay_seq = None;
    }

    /// The reader at the replay's moment: as it was at the start, plus a jump to the event.
    fn replay_show(&mut self) {
        let Some(m) = self.replay_moment(1.0) else { return };
        if m.seq == self.replay_seq {
            return;
        }
        self.replay_seq = m.seq;
        if let Some((expand, selected, turn)) = self.replay_base.clone() {
            self.opts.expand = expand;
            self.opts.selected = selected;
            self.turn = turn;
            self.model = build(&self.traj, &self.rules, &self.opts);
            self.rebuild();
        }
        if let Some(seq) = m.seq {
            self.go_to_seq(seq);
        }
    }

    /// The 改动 page of what is shown, read back from the files.
    pub fn changes(&self) -> crate::changes::Changes {
        crate::changes::changes(&self.model, &self.traj)
    }

    /// The changed files in the order the 改动 page lists them (no reading).
    pub fn changed_files(&self) -> Vec<crate::changes::FileSum> {
        crate::changes::page_order(crate::changes::by_file(&crate::changes::file_changes(&self.model, &self.traj)))
    }

    /// From a file row of the 概览: that file on the 改动 page; Backspace comes back.
    pub fn show_file(&mut self, path: &str) {
        if let Some(i) = self.changed_files().iter().position(|f| f.path == path) {
            self.push();
            self.page = Page::Changes;
            self.changes_file = i;
            self.changes_item = 0;
        }
    }

    /// Pick a file on the 改动 page (a click on the list).
    pub fn pick_file(&mut self, i: usize) {
        self.changes_file = i.min(self.changed_files().len().saturating_sub(1));
        self.changes_item = 0;
        self.changes_col = 0;
    }

    /// Pick an entry of the 改动 page's second column (a click): 0 is 合起来看 when there is one.
    pub fn pick_change(&mut self, i: usize) {
        self.changes_item = i;
        self.changes_col = 1;
    }

    /// The 改动 page's picks: the file, and the change shown (None: 合起来看).
    pub fn changes_pick(&self, c: &crate::changes::Changes) -> Option<(usize, Option<usize>)> {
        let at = self.changes_file.min(c.files.len().checked_sub(1)?);
        let f = &c.files[at];
        let n = f.changes.len() + f.net.is_some() as usize;
        let item = self.changes_item.min(n.saturating_sub(1));
        Some((at, if f.net.is_some() { item.checked_sub(1) } else { Some(item) }))
    }

    /// What the 改动 page shows on the right: the file, (title, diff).
    pub fn changes_shown(&self) -> Option<(String, String, Vec<crate::changes::DiffBlock>)> {
        let c = self.changes_shared();
        let (at, ch) = self.changes_pick(&c)?;
        let f = &c.files[at];
        match (ch, &f.net) {
            (None, Some(net)) => Some((f.sum.path.clone(), "合起来看".into(), net.blocks.clone())),
            (Some(i), _) => {
                let v = f.changes.get(i)?;
                Some((f.sum.path.clone(), v.change.place(), crate::changes::hunk_blocks(&v.hunks)))
            }
            (None, None) => None,
        }
    }

    /// The 原文 page: the selected step, else the focused step, else the turn's prompt.
    pub fn raw(&self) -> Option<io::Result<RawView>> {
        let target = self.raw_target();
        let line = self.raw_line.or_else(|| target.and_then(|s| self.traj.event(s)).map(|e| e.span.line))?;
        // The step you came from keeps its place in the record (the tool_use block).
        if let Some(seq) = target.filter(|&s| self.traj.event(s).is_some_and(|e| e.span.line == line)) {
            return Some(raw_view(&self.traj, seq));
        }
        let lines = self.raw_lines()?;
        let &(offset, len) = lines.index.lines.get(line as usize - 1)?;
        Some(crate::detail::raw_line_view(&self.traj.path, tscope_model::Span { line, offset, len }))
    }

    /// The event the 原文 page opens at: the selected step, else the focused one, else the
    /// turn's prompt.
    fn raw_target(&self) -> Option<u32> {
        self.selected_step()
            .map(|s| s.seq)
            .or_else(|| self.focused_step().map(|s| s.seq))
            .or_else(|| {
                self.focused_row().filter(|r| matches!(r.kind, RowKind::Note | RowKind::Thinking)).and_then(|r| r.seq)
            })
            .or_else(|| self.current().and_then(|t| t.prompt_seq))
    }

    /// The file's lines, indexed once per session state; None when the file cannot be read.
    pub fn raw_lines(&self) -> Option<Arc<crate::raw::Lines>> {
        let key = self.cache_key();
        let mut c = self.raw_cache.borrow_mut();
        match &*c {
            Some((k, s)) if *k == key => Some(s.clone()),
            _ => {
                let s = Arc::new(crate::raw::Lines::new(&self.traj, &self.model).ok()?);
                *c = Some((key, s.clone()));
                Some(s)
            }
        }
    }

    /// 原文 page rows `from..from + count`.
    pub fn raw_rows(&self, from: u32, count: u32) -> Vec<crate::raw::RawRow> {
        self.raw_lines().map(|l| l.rows(&self.traj, from, count, self.opts.tz_offset_min)).unwrap_or_default()
    }

    /// "402 行 · 1.8 MB".
    pub fn raw_size(&self) -> String {
        self.raw_lines()
            .map(|l| format!("{} 行 · {}", l.len(), crate::raw::size_text(l.index.size)))
            .unwrap_or_default()
    }

    /// What the picked line is in the session: "第 2 回合第 12 步的结果".
    pub fn raw_what(&self) -> String {
        let Some(line) = self.raw_line else { return String::new() };
        let Some(lines) = self.raw_lines() else { return String::new() };
        let Some(seq) = lines.events_on(line).next() else {
            return lines.turn_of_line(line).map(|t| format!("第 {t} 回合里")).unwrap_or_default();
        };
        let (call, result) = match self.traj.event(seq).map(|e| &e.kind) {
            Some(EventKind::ToolResult { call_seq }) => (*call_seq, true),
            _ => (seq, false),
        };
        for t in &self.model.turns {
            if let Some(s) = crate::reader::steps_in(t).into_iter().find(|s| s.seq == call) {
                return format!("第 {} 回合第 {} 步{}", t.index, s.n, if result { "的结果" } else { "" });
            }
        }
        match lines.turn_of_seq(seq) {
            Some(t) if self.model.turns.iter().any(|x| x.index == t && x.prompt_seq == Some(seq)) => {
                format!("第 {t} 回合你说的话")
            }
            Some(t) => format!("第 {t} 回合里"),
            None => String::new(),
        }
    }

    /// Keys of the 原文 page: j k move a line, [ ] go to a turn's first line, Enter opens the
    /// line's step in the conversation, Tab structure / source, c copies the line.
    fn raw_key(&mut self, a: Action) -> bool {
        let Some(lines) = self.raw_lines() else { return false };
        let n = lines.len();
        if n == 0 {
            return false;
        }
        let line = self.raw_line.unwrap_or(1).clamp(1, n);
        match a {
            Action::Down | Action::Up => {
                let to = if a == Action::Down { (line + 1).min(n) } else { line.saturating_sub(1).max(1) };
                self.raw_go(to, &lines);
            }
            Action::PrevTurn | Action::NextTurn => {
                let here = lines.turn_of_line(line).and_then(|t| self.model.turns.iter().position(|x| x.index == t));
                let to = match (here, a) {
                    (Some(p), Action::PrevTurn) => p.checked_sub(1),
                    (Some(p), _) => Some(p + 1),
                    (None, _) => Some(0),
                };
                let first = to
                    .and_then(|p| self.model.turns.get(p))
                    .and_then(|t| t.prompt_seq.or_else(|| t.calls.first().map(|c| c.seq)))
                    .and_then(|s| self.traj.event(s))
                    .map(|e| e.span.line);
                if let Some(l) = first {
                    self.raw_go(l, &lines);
                }
            }
            Action::Enter => {
                if let Some(seq) = lines.event_at_or_before(line) {
                    let seq = match self.traj.event(seq).map(|e| &e.kind) {
                        Some(EventKind::ToolResult { call_seq }) => *call_seq,
                        _ => seq,
                    };
                    self.open_at(seq);
                }
            }
            Action::ViewMode => self.raw_source = !self.raw_source,
            Action::CopyMenu => {
                if let Some(&(offset, len)) = lines.index.lines.get(line as usize - 1)
                    && let Ok(b) = tscope_payload::record::read_at(std::path::Path::new(&self.traj.path), offset, len)
                {
                    self.copied = Some(CopyItem {
                        label: format!("第 {line} 行原样"),
                        text: String::from_utf8_lossy(&b).into_owned(),
                    });
                }
            }
            _ => return false,
        }
        true
    }

    /// Pick a line on the 原文 page (a click).
    pub fn pick_raw_line(&mut self, line: u32) {
        if let Some(l) = self.raw_lines() {
            self.raw_go(line.clamp(1, l.len().max(1)), &l);
        }
    }

    /// Pick a line; the turn on screen follows it, so the strip shows where it is, and a step's
    /// call or result selects that step: back on the 对话 page it is open (03 §8 C3).
    fn raw_go(&mut self, line: u32, lines: &crate::raw::Lines) {
        self.raw_line = Some(line);
        if let Some(pos) = lines.turn_of_line(line).and_then(|t| self.model.turns.iter().position(|x| x.index == t))
            && pos != self.turn
        {
            self.turn = pos;
            self.opts.selected = None;
            self.rebuild();
            self.focus_first();
        }
        let call = lines.events_on(line).find_map(|s| match self.traj.event(s).map(|e| &e.kind) {
            Some(EventKind::ToolCall(_)) => Some(s),
            Some(EventKind::ToolResult { call_seq }) => Some(*call_seq),
            _ => None,
        });
        let Some(call) = call else { return };
        let Some(t) = self.current() else { return };
        let index = t.index;
        if let Some(n) = crate::reader::steps_in(t).into_iter().find(|s| s.seq == call).map(|s| s.n)
            && self.opts.selected != Some((index, n))
        {
            self.select(index, n);
        }
    }

    /// Keys of the 改动 page: Tab between the columns, j k in the one with the keys, Enter
    /// opens the change in the conversation, c copies the diff on the right.
    fn changes_key(&mut self, a: Action) -> bool {
        let c = self.changes_shared();
        let Some((at, _)) = self.changes_pick(&c) else { return false };
        let f = &c.files[at];
        let items = f.changes.len() + f.net.is_some() as usize;
        match a {
            Action::NextColumn => self.changes_col = 1 - self.changes_col.min(1),
            Action::Down | Action::Up => {
                let d: isize = if a == Action::Down { 1 } else { -1 };
                if self.changes_col == 0 {
                    let i = (at as isize + d).clamp(0, c.files.len() as isize - 1) as usize;
                    if i != at {
                        self.changes_file = i;
                        self.changes_item = 0;
                    }
                } else {
                    let item = self.changes_item.min(items.saturating_sub(1));
                    self.changes_item = (item as isize + d).clamp(0, items as isize - 1) as usize;
                }
            }
            Action::Enter => {
                let ch = self.changes_pick(&c).and_then(|(_, ch)| ch).unwrap_or(0);
                if let Some(v) = f.changes.get(if self.changes_col == 0 { 0 } else { ch }) {
                    self.open_at(v.change.seq);
                }
            }
            Action::CopyMenu => {
                if let Some((path, what, blocks)) = self.changes_shown() {
                    self.copied = Some(CopyItem {
                        label: format!("{path} {what}"),
                        text: crate::changes::unified_text(&path, &blocks),
                    });
                }
            }
            _ => return false,
        }
        true
    }

    /// The keys under the page, as (actions, what they do) for [`crate::keymap::Keymap::hints`].
    pub fn foot(&self) -> Vec<(&'static str, &'static str)> {
        if self.replay.is_some() {
            return vec![
                ("reader.replay", "暂停或接着"),
                ("reader.replay.replay_faster reader.replay.replay_slower", "快慢"),
                ("reader.replay.here", "停在这一步"),
                ("reader.replay.stop", "停下回原处"),
            ];
        }
        let mut v = match self.page {
            Page::Changes => vec![
                ("reader.changes.next_column", "换栏"),
                ("reader.down reader.up", "上下"),
                ("reader.enter", "在对话里看这一步"),
                ("reader.copy_menu", "复制"),
                ("reader.back", "返回"),
            ],
            Page::Raw => vec![
                ("reader.down reader.up", "上下"),
                ("reader.prev_turn reader.next_turn", "回合"),
                ("reader.enter", "在对话里看这一步"),
                ("reader.raw.view_mode", "结构 / 源文本"),
                ("reader.copy_menu", "复制"),
                ("reader.back", "返回"),
            ],
            _ => vec![
                ("reader.down/reader.up", "移动"),
                ("reader.enter", "展开"),
                ("reader.prev_turn reader.next_turn", "回合"),
                ("reader.next_highlight/reader.prev_highlight", "值得看的地方"),
                ("reader.show_overview–reader.show_raw", "换页"),
                ("reader.search", "搜索"),
                ("reader.replay", "回放"),
                ("reader.open_raw", "原文"),
            ],
        };
        // On a dataset sample [ ] go to the task's other samples, on every page (05 M3-5).
        if self.siblings.len() > 1 && self.depth() == 0 {
            for h in v.iter_mut().filter(|h| h.0 == "reader.prev_turn reader.next_turn") {
                h.1 = "换这道题的另一条采样";
            }
        }
        if self.llm_ready() && matches!(self.page, Page::Convo | Page::Overview) {
            v.push(("reader.ask", "问这条会话"));
        }
        v.push(("reader.help", "全部快捷键"));
        v
    }

    /// Short marks under the session strip (design/v4 B1), as times on it: the picked file's
    /// changes on the 改动 page, the picked line on the 原文 page, else the search's hits.
    pub fn strip_marks(&self) -> Vec<Millis> {
        let seqs: Vec<u32> = match self.page {
            Page::Changes => {
                let c = self.changes_shared();
                self.changes_pick(&c)
                    .map(|(at, _)| c.files[at].changes.iter().map(|v| v.change.seq).collect())
                    .unwrap_or_default()
            }
            Page::Raw => self
                .raw_line
                .and_then(|l| self.raw_lines().and_then(|ls| ls.event_at_or_before(l)))
                .into_iter()
                .collect(),
            _ => self.hits.clone(),
        };
        let mut out: Vec<Millis> = seqs.into_iter().filter_map(|s| self.strip_time(s)).collect();
        out.dedup();
        out
    }

    /// The outermost subagent level's parent (the session you opened), when inside one.
    fn root_level(&self) -> Option<&Level> {
        self.history.iter().find_map(|p| match p {
            Place::Up(l) => Some(&**l),
            Place::Here { .. } => None,
        })
    }

    /// The file of the session you opened (inside a subagent too).
    pub fn top_path(&self) -> &str {
        self.root_level().map_or(self.traj.path.as_str(), |l| l.traj.path.as_str())
    }

    /// The strip the top row draws: the session you opened, also inside a subagent (whose own
    /// strip, [`Self::strip`], the outline's turn bars use).
    pub fn top_strip(&self) -> Arc<Strip> {
        match &*self.top_strip.borrow() {
            Some(s) if self.depth() > 0 => s.clone(),
            _ => self.strip(),
        }
    }

    /// Inside a subagent: the stretch of the top strip its call took (the outermost call when
    /// nested), framed there.
    pub fn strip_frame(&self) -> Option<(Millis, Millis)> {
        let l = self.root_level()?;
        let seq = l.call_seq?;
        let s = self.top_strip();
        let at = s.time_of(seq)?;
        if !s.timed {
            // A step is a cell, its time its middle.
            let half = crate::strip::STEP / 2;
            return Some((at - half, at + half));
        }
        let end = l.traj.tool_call(seq).and_then(|c| c.result.as_ref()).and_then(|r| r.ts).unwrap_or(at);
        Some((at, end.max(at)))
    }

    /// The turn the top strip shows in ink: the one on screen, or inside a subagent the turn it
    /// was started from. None on the 概览 (the whole session).
    pub fn strip_focus(&self) -> Option<usize> {
        match self.root_level() {
            // The turn whose call started the subagent.
            Some(l) => l
                .model
                .turns
                .iter()
                .find(|t| l.call_seq.is_some_and(|s| t.calls.iter().any(|c| c.seq == s)))
                .or_else(|| l.model.turns.get(l.turn))
                .map(|t| t.index),
            None => self.current().map(|t| t.index).filter(|_| self.page != Page::Overview),
        }
    }

    /// Where an event is on the top strip. Inside a subagent its own clock times are used (they
    /// fall within its call's stretch); a strip without clock times has no place for them.
    fn strip_time(&self, seq: u32) -> Option<Millis> {
        if self.depth() == 0 {
            return self.strip().time_of(seq);
        }
        if !self.top_strip().timed {
            return None;
        }
        let i = (seq.checked_sub(self.traj.first_seq)? as usize).min(self.traj.events.len().checked_sub(1)?);
        self.traj.events[..=i].iter().rev().find_map(|e| e.ts)
    }

    /// Inside a subagent, the line under the title: "7 步 · 2 分 20 秒 · 没有出错".
    pub fn subagent_facts(&self) -> Option<String> {
        self.root_level()?;
        let m = &self.model;
        let steps: usize = m.turns.iter().map(|t| t.n_steps).sum();
        let errors = self
            .traj
            .events
            .iter()
            .filter(|e| matches!(&e.kind, EventKind::ToolCall(c) if c.result.as_ref().is_some_and(|r| r.is_error)))
            .count();
        let ts: Vec<Millis> = self.traj.events.iter().filter_map(|e| e.ts).collect();
        let mut parts = vec![format!("{steps} 步")];
        if let (Some(a), Some(b)) = (ts.iter().min(), ts.iter().max()) {
            parts.push(crate::reader::duration_text(b - a));
        }
        parts.push(if errors == 0 { "没有出错".into() } else { format!("{errors} 处出错") });
        Some(parts.join(" · "))
    }

    /// What `tscope read --dump` prints for the same state: same options, this turn only.
    pub fn dump_opts(&self) -> DumpOpts {
        DumpOpts { expand_all: false, turn: self.current().map(|t| t.index) }
    }

    /// Handle a key by its name. Returns false for keys the reader does not use.
    pub fn key(&mut self, key: &str) -> bool {
        self.marked = None;
        // The note box is modal: Enter keeps the note, Esc drops the edit, other keys are its.
        if self.note.is_some() {
            self.note_key(key);
            return true;
        }
        // The panel's box and buttons take the keys first (before search, the keymap and
        // the codebook): typing "bug" types, it does not label.
        // The send box is modal; otherwise keys the panel does not use move the reader, so
        // the conversation can be read beside the answer.
        if self.ask.is_some() {
            if self.ask_key(key) {
                return true;
            }
            if self.ask.as_ref().is_some_and(|p| p.stage == crate::ask::Stage::Confirm) {
                return false;
            }
        } else if self.llm_ready() && !self.searching && !self.copy_menu {
            match key {
                "a" => {
                    self.ask = Some(crate::ask::AskPanel::typing());
                    return true;
                }
                "s" => {
                    self.ask_summaries();
                    return true;
                }
                _ => {}
            }
        }
        if self.searching {
            // Typing goes to the search box; only Esc and Enter are the reader's.
            match key {
                "escape" => {
                    self.set_query("");
                    self.searching = false;
                }
                "enter" => {
                    self.searching = false;
                    if self.hit.is_none() {
                        self.jump_hit(1);
                    }
                }
                _ => return false,
            }
            return true;
        }
        if self.copy_menu {
            // The menu takes the keys while it is open: a number copies, Esc or c closes.
            match key {
                "escape" | "c" => self.copy_menu = false,
                _ => match key.parse::<usize>() {
                    Ok(i) if i >= 1 => self.copy(i - 1),
                    _ => return false,
                },
            }
            return true;
        }
        if matches!(key, "m" | "M") && self.ask.is_none() && self.open_note(key == "M") {
            return true;
        }
        let own = match self.page {
            Page::Changes => Some("reader.changes"),
            Page::Raw => Some("reader.raw"),
            _ => None,
        }
        .filter(|_| self.replay.is_none())
        .and_then(|scope| self.keys.get(&format!("{scope}:{key}")).copied());
        match own.or_else(|| self.keys.get(key).copied()) {
            // Faster and slower only mean something while a replay is on.
            Some(Action::ReplayFaster | Action::ReplaySlower) if self.replay.is_none() => self.mark(key),
            Some(a) => {
                self.act(a);
                true
            }
            None => self.mark(key),
        }
    }

    /// Open the note box on the focused step (on the 对话 page), or on the whole trajectory,
    /// with the note that is there already.
    fn open_note(&mut self, whole: bool) -> bool {
        if self.labels_dir.is_none() || (!whole && self.page != Page::Convo) {
            return false;
        }
        let seq = if whole { None } else { self.mark_target() };
        if !whole && seq.is_none() {
            return false;
        }
        let traj = crate::index::traj_id_of(&self.traj);
        let had = self.with_labels(false, |l| l.note(traj, seq).ok().flatten()).flatten().unwrap_or_default();
        let what = match seq {
            None => "整条会话".to_string(),
            Some(_) => match self.focus.as_deref().and_then(|k| k.strip_prefix('t')).and_then(|k| k.split_once('.')) {
                Some((turn, "p")) => format!("第 {turn} 回合的消息"),
                Some((turn, n)) if n.starts_with('n') => format!("第 {turn}.{} 步", &n[1..]),
                // As in mark_target: the open step, else the turn's message.
                _ => match self.selected() {
                    Some((turn, n)) => format!("第 {turn}.{n} 步"),
                    None => self.current().map_or("这一步".into(), |t| format!("第 {} 回合的消息", t.index)),
                },
            },
        };
        self.note = Some(NoteBox { seq, what, draft: had.clone(), had });
        true
    }

    fn note_key(&mut self, key: &str) {
        let Some(b) = &mut self.note else { return };
        match key {
            "escape" => self.note = None,
            "backspace" => {
                b.draft.pop();
            }
            "enter" => {
                let b = self.note.take().expect("open");
                if b.draft.trim() == b.had.trim() {
                    return;
                }
                let at = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as i64);
                let traj = crate::index::traj_id_of(&self.traj);
                let path = self.traj.path.clone();
                let done = self.with_labels(true, |l| l.set_note(traj, &path, b.seq, &b.draft, at));
                self.marked = Some(match done {
                    Some(Ok(())) if b.draft.trim().is_empty() => format!("删了{}的笔记", b.what),
                    Some(Ok(())) => format!("记下了{}的笔记", b.what),
                    Some(Err(e)) => format!("记不下：{e}"),
                    None => "记不下：打不开标注文件".into(),
                });
            }
            _ => {}
        }
    }

    /// The note box has the keys (front ends send typed text, not keys).
    pub fn note_typing(&self) -> bool {
        self.note.is_some()
    }

    /// Text typed into the note box.
    pub fn note_type(&mut self, text: &str) {
        if let Some(b) = &mut self.note {
            b.draft.push_str(text);
        }
    }

    /// What the box holds now (a front end with its own text box sends it all).
    pub fn set_note_draft(&mut self, text: &str) {
        if let Some(b) = &mut self.note {
            b.draft = text.to_string();
        }
    }

    /// Offer 问这条会话 and 回合摘要 (05 M5-6); call only when [`crate::llm::Settings::ready`].
    /// Queues a look in the cache for the turn summaries asked for before.
    pub fn attach_llm(&mut self, ctx: crate::ask::LlmCtx) {
        self.llm = Some(ctx);
        self.queue(crate::ask::WorkKind::Lookup, crate::ask::AskKind::Summaries, crate::ask::summaries_job());
    }

    /// The model features are on for this reader: set up, and in the session itself (not
    /// inside a subagent, whose events are numbered on their own).
    pub fn llm_ready(&self) -> bool {
        self.llm.is_some() && self.depth() == 0
    }

    fn queue(&mut self, kind: crate::ask::WorkKind, ask: crate::ask::AskKind, job: tscope_analysis::llm::Job) {
        let Some(ctx) = &self.llm else { return };
        let id = crate::ask::next_work_id();
        self.work = Some(crate::ask::Work::new(id, kind, ask, ctx, &self.traj, job));
        match kind {
            crate::ask::WorkKind::Send => self.awaited = Some(id),
            crate::ask::WorkKind::Lookup => self.looking = Some(id),
        }
    }

    /// The request the front end should run now, once.
    pub fn take_work(&mut self) -> Option<crate::ask::Work> {
        self.work.take()
    }

    /// A request came back.
    pub fn work_done(&mut self, d: crate::ask::Done) {
        use crate::ask::{AskKind, Stage, WorkKind};
        if d.kind == WorkKind::Lookup {
            if self.looking != Some(d.id) {
                return;
            }
            self.looking = None;
            if let Ok(Some(a)) = d.result {
                self.summaries.get_or_insert(a);
            }
            return;
        }
        if self.awaited != Some(d.id) {
            return; // closed while it was on its way
        }
        self.awaited = None;
        if d.ask == AskKind::Summaries
            && let Ok(Some(a)) = &d.result
        {
            // On 概览 the answer goes under its turns (design/v4 b3-states), not in the panel too;
            // elsewhere, or with nothing in it, it stays in the panel, to be seen.
            self.summaries = Some(a.clone());
            if self.page == Page::Overview
                && !a.claims.is_empty()
                && self.ask.as_ref().is_some_and(|p| p.kind == AskKind::Summaries)
            {
                self.ask = None;
                return;
            }
        }
        if let Some(p) = &mut self.ask {
            match d.result {
                Ok(a) => {
                    p.answer = a;
                    p.stage = Stage::Answer;
                }
                Err(e) => {
                    p.failed = Some(e);
                    p.stage = Stage::Failed;
                }
            }
        }
    }

    /// The panel's box holds this (a front end with a text box of its own).
    pub fn set_ask_draft(&mut self, text: &str) {
        if let Some(p) = &mut self.ask
            && p.stage == crate::ask::Stage::Typing
        {
            p.draft = text.to_string();
        }
    }

    /// Text typed into the panel's box.
    pub fn ask_type(&mut self, text: &str) {
        if let Some(p) = &mut self.ask
            && p.stage == crate::ask::Stage::Typing
        {
            p.draft.push_str(text);
        }
    }

    /// The box has the keys (front ends send typed text, not keys).
    pub fn ask_typing(&self) -> bool {
        self.ask.as_ref().is_some_and(|p| p.stage == crate::ask::Stage::Typing)
    }

    fn ask_summaries(&mut self) {
        let mut p = crate::ask::AskPanel::typing();
        p.kind = crate::ask::AskKind::Summaries;
        p.asked = crate::ask::SUMMARIES_ASKED.into();
        self.ask = Some(p);
        self.submit(crate::ask::summaries_job());
    }

    /// Send `job`, or show what it would send first.
    fn submit(&mut self, job: tscope_analysis::llm::Job) {
        use crate::ask::Stage;
        let Some(ctx) = &self.llm else { return };
        let place = crate::llm::place_of(&self.traj);
        let confirm = ctx.settings.must_confirm(&place);
        let manifest =
            tscope_analysis::llm::plan(&ctx.settings.provider, &job, &crate::llm::pieces(&self.traj)).manifest;
        let too_big = !manifest.too_big.is_empty();
        if let Some(p) = &mut self.ask {
            p.manifest = Some(manifest);
            if confirm || too_big {
                p.stage = Stage::Confirm;
                return;
            }
            p.stage = Stage::Waiting;
        }
        let kind = self.ask.as_ref().map_or(crate::ask::AskKind::Question, |p| p.kind);
        self.queue(crate::ask::WorkKind::Send, kind, job);
    }

    fn job_of(&self) -> tscope_analysis::llm::Job {
        match self.ask.as_ref() {
            Some(p) if p.kind == crate::ask::AskKind::Summaries => crate::ask::summaries_job(),
            Some(p) => crate::llm::ask_job(&p.asked),
            None => crate::llm::ask_job(""),
        }
    }

    fn ask_key(&mut self, key: &str) -> bool {
        use crate::ask::{AskKind, Stage};
        let Some(p) = &mut self.ask else { return false };
        match (p.stage, key) {
            (_, "escape") if p.stage != Stage::Confirm => {
                self.ask = None;
                self.awaited = None;
            }
            (Stage::Typing, "backspace") => {
                p.draft.pop();
            }
            (Stage::Typing, "enter") => {
                let q = p.draft.trim().to_string();
                if !q.is_empty() {
                    p.asked = q;
                    p.draft.clear();
                    p.answer = None;
                    p.failed = None;
                    let job = self.job_of();
                    self.submit(job);
                }
            }
            (Stage::Typing, _) => return false,
            (Stage::Confirm, "enter" | "y") => {
                if p.manifest.as_ref().is_some_and(|m| !m.too_big.is_empty()) {
                    return true;
                }
                let never_again = p.never_again;
                p.stage = Stage::Waiting;
                let kind = p.kind;
                if never_again && let Some(ctx) = &mut self.llm {
                    let place = crate::llm::place_of(&self.traj);
                    if !ctx.settings.confirmed.contains(&place) {
                        ctx.settings.confirm(&place);
                        // Kept for next time; the send goes ahead even if the file cannot be written.
                        let mut saved =
                            crate::llm::Settings::load(&ctx.config).unwrap_or_else(|_| ctx.settings.clone());
                        saved.confirm(&place);
                        let _ = saved.save(&ctx.config);
                    }
                }
                let job = self.job_of();
                self.queue(crate::ask::WorkKind::Send, kind, job);
            }
            (Stage::Confirm, "escape" | "n") => {
                if p.kind == AskKind::Summaries {
                    self.ask = None;
                } else {
                    p.draft = p.asked.clone();
                    p.stage = Stage::Typing;
                }
            }
            (Stage::Confirm, "space" | " " | "x") => p.never_again = !p.never_again,
            (Stage::Answer | Stage::Failed, "a" | "enter") => {
                *p = crate::ask::AskPanel::typing();
            }
            (Stage::Answer, k) if k.len() == 1 && k.chars().all(|c| c.is_ascii_digit()) && k != "0" => {
                let i: usize = k.parse().unwrap_or(1);
                let seq = p.answer.as_ref().and_then(|a| a.claims.get(i - 1)).and_then(|c| c.seqs.first().copied());
                if let Some(seq) = seq {
                    self.show_page(Page::Convo);
                    self.go_to_seq(seq);
                }
            }
            (Stage::Waiting | Stage::Answer | Stage::Failed | Stage::Confirm, _) => return false,
        }
        true
    }

    /// Where an answer's grounds are: `回合.步` for a step, the turn for its message.
    pub fn cite_label(&self, seq: u32) -> String {
        for t in &self.model.turns {
            if t.prompt_seq == Some(seq) {
                return format!("第 {} 回合", t.index);
            }
            for s in crate::reader::steps_in(t) {
                if s.seq == seq {
                    return format!("{}.{}", t.index, s.n);
                }
            }
        }
        // A result: the step of its call.
        if let Some(tscope_model::EventKind::ToolResult { call_seq }) = self.traj.event(seq).map(|e| &e.kind)
            && *call_seq != seq
        {
            return self.cite_label(*call_seq);
        }
        // Anything else (the agent's text, its thinking): the turn it is in.
        match self.model.turns.iter().rfind(|t| t.prompt_seq.is_some_and(|p| p <= seq)) {
            Some(t) => format!("第 {} 回合", t.index),
            None => format!("#{seq}"),
        }
    }

    fn claims_vm(&self, a: &tscope_analysis::llm::Answer) -> Vec<crate::ask::ClaimVm> {
        a.claims
            .iter()
            .map(|c| crate::ask::ClaimVm {
                text: c.text.clone(),
                cites: c.seqs.iter().map(|&s| crate::ask::CiteVm { seq: s, label: self.cite_label(s) }).collect(),
            })
            .collect()
    }

    /// The panel as drawn, when open.
    pub fn ask_vm(&self) -> Option<crate::ask::AskVm> {
        let p = self.ask.as_ref()?;
        let a = p.answer.as_ref();
        Some(crate::ask::AskVm {
            kind: p.kind,
            stage: p.stage,
            draft: p.draft.clone(),
            asked: p.asked.clone(),
            send: p.manifest.as_ref().filter(|_| p.stage == crate::ask::Stage::Confirm).map(crate::ask::send_vm),
            never_again: p.never_again,
            by: a.map(|a| format!("模型写的 · {}", a.model)),
            claims: a.map(|a| self.claims_vm(a)).unwrap_or_default(),
            cost: a.map(crate::ask::cost_text),
            failed: p.failed.clone(),
        })
    }

    /// The turn summaries for the 概览, when there are any: the model that wrote them, and the
    /// claims no turn holds (the others go under their turn, [`Self::turn_summaries`]).
    pub fn summaries_vm(&self) -> Option<(String, Vec<crate::ask::ClaimVm>)> {
        if self.depth() > 0 {
            return None;
        }
        let a = self.summaries.as_ref()?;
        let loose: Vec<crate::ask::ClaimVm> =
            a.claims.iter().filter(|c| self.claim_turn(c).is_none()).map(|c| self.claim_vm(c)).collect();
        Some((a.model.clone(), loose))
    }

    /// 模型写的 under each turn of 每个回合做了什么 (design/v4 b3-states, B1 欠的): a claim goes to
    /// the turn its first cited step is in; "（第 2、5 步）" are its steps there. Turns without
    /// one are not listed.
    pub fn turn_summaries(&self) -> Vec<TurnSummary> {
        let Some(a) = self.summaries.as_ref().filter(|_| self.depth() == 0) else { return Vec::new() };
        // Per turn: its claims in order, and the steps they cite, together (design/v4 b3-states).
        let mut out: Vec<(TurnSummary, Vec<usize>)> = Vec::new();
        for c in &a.claims {
            let Some(t) = self.claim_turn(c) else { continue };
            let steps: HashMap<u32, usize> = crate::reader::steps_in(t).into_iter().map(|s| (s.seq, s.n)).collect();
            let ns = c.seqs.iter().filter_map(|&q| {
                let q = match self.traj.event(q).map(|e| &e.kind) {
                    Some(tscope_model::EventKind::ToolResult { call_seq }) => *call_seq,
                    _ => q,
                };
                steps.get(&q).copied()
            });
            let text = c.text.trim().trim_end_matches('。');
            match out.iter_mut().find(|x| x.0.turn == t.index) {
                Some((x, all)) => {
                    x.text = format!("{}；{text}", x.text);
                    all.extend(ns);
                }
                None => {
                    out.push((TurnSummary { turn: t.index, text: text.into(), cites: String::new() }, ns.collect()))
                }
            }
        }
        out.into_iter()
            .map(|(mut x, mut ns)| {
                x.text.push('。');
                ns.sort_unstable();
                ns.dedup();
                if !ns.is_empty() {
                    let ns: Vec<String> = ns.iter().map(|n| n.to_string()).collect();
                    x.cites = format!("（第 {} 步）", ns.join("、"));
                }
                x
            })
            .collect()
    }

    /// The turn a claim's first citation is in.
    fn claim_turn(&self, c: &tscope_analysis::llm::Claim) -> Option<&TurnVm> {
        let first = *c.seqs.first()?;
        self.model.turns.iter().rfind(|t| t.prompt_seq.is_some_and(|p| p <= first))
    }

    fn claim_vm(&self, c: &tscope_analysis::llm::Claim) -> crate::ask::ClaimVm {
        crate::ask::ClaimVm {
            text: c.text.clone(),
            cites: c.seqs.iter().map(|&s| crate::ask::CiteVm { seq: s, label: self.cite_label(s) }).collect(),
        }
    }

    /// Keep labels in `labels.db` of the index at `data` (05 M5-4). Without it the codebook
    /// keys do nothing.
    pub fn attach_labels(&mut self, data: &Path) {
        self.labels_dir = Some(data.to_path_buf());
        *self.labels.get_mut() = None;
    }

    /// Keep the labels of the reader this one replaces (a file dropped on the window).
    pub fn carry_labels(&mut self, from: &mut ReaderNav) {
        self.labels_dir = from.labels_dir.take();
        *self.labels.get_mut() = from.labels.take();
    }

    /// Run `f` on the labels file; with `make`, make it if there is none yet.
    fn with_labels<R>(&self, make: bool, f: impl FnOnce(&tscope_store::labels::Labels) -> R) -> Option<R> {
        use tscope_store::labels::Labels;
        let dir = self.labels_dir.as_ref()?;
        let mut held = self.labels.borrow_mut();
        if held.is_none() && (make || Labels::exists(dir)) {
            *held = Labels::open(dir).ok();
        }
        held.as_ref().map(f)
    }

    /// The 快捷键 card (design/v4 B1): four groups of `[keys, what]`, keys as the table has them
    /// now. Your label keys head 记; asking the model only when it is set up.
    pub fn help(&self, km: &crate::keymap::Keymap) -> Vec<(&'static str, Vec<(String, String)>)> {
        let mut mark = Vec::new();
        let codes = self.codebook();
        if !codes.is_empty() {
            let keys = codes.iter().map(|c| c.key.clone()).collect::<Vec<_>>().join(" ");
            mark.push((keys, "你的标注表里的键（大写标整条）".to_string()));
        }
        let mut rest = vec![("reader.note reader.note_all", "笔记"), ("reader.copy_menu", "复制")];
        if self.llm_ready() {
            rest.push(("reader.ask reader.summaries", "问这条会话 / 回合摘要"));
        }
        rest.push(("reader.export", "导出这条"));
        mark.extend(km.hints(&rest));
        vec![
            (
                "移动",
                km.hints(&[
                    ("reader.down reader.up", "上下一行"),
                    ("reader.prev_turn reader.next_turn", "上一回合 / 下一回合"),
                    ("reader.next_highlight reader.prev_highlight", "下一个 / 上一个值得看的地方"),
                    ("reader.enter", "打开这一步，或进入子代理"),
                    ("reader.back", "退回上一个位置"),
                ]),
            ),
            (
                "看",
                km.hints(&[
                    ("reader.show_overview–reader.show_raw", "概览 对话 改动 原文"),
                    ("reader.toggle_flat", "这一回合按轮 / 逐条"),
                    ("reader.search", "搜索这条会话"),
                    ("reader.open_raw", "这一步的原文"),
                    ("reader.follow", "跟到最新"),
                ]),
            ),
            ("记", mark),
            (
                "回放",
                km.hints(&[
                    ("reader.replay", "开始 / 暂停"),
                    ("reader.replay.replay_faster reader.replay.replay_slower", "快一点 / 慢一点"),
                    ("reader.replay.stop", "停下"),
                    ("reader.replay.here", "停下并打开这一步"),
                ]),
            ),
        ]
    }

    pub fn codebook(&self) -> Vec<tscope_store::labels::Code> {
        if self.labels_dir.is_none() {
            return Vec::new();
        }
        self.with_labels(false, |l| l.codebook().unwrap_or_default())
            .unwrap_or_else(tscope_store::labels::default_codebook)
    }

    /// What a mark would be on: the focused step, else the open one, else the turn's message.
    fn mark_target(&self) -> Option<u32> {
        let t = self.current()?;
        let steps = crate::reader::steps_in(t);
        let by_key = |k: &str| {
            let n: usize = k.split_once(".n")?.1.parse().ok()?;
            steps.iter().find(|s| s.n == n).map(|s| s.seq)
        };
        self.focus.as_deref().and_then(by_key).or_else(|| self.selected_step().map(|s| s.seq)).or(t.prompt_seq)
    }

    /// A codebook key on the 对话 page: its code goes on (or off) the focused row; the same
    /// letter in capitals marks the whole trajectory, on any page.
    fn mark(&mut self, key: &str) -> bool {
        let lower = key.to_lowercase();
        let Some(code) = self.codebook().into_iter().find(|c| c.key == lower) else { return false };
        let whole = key != lower;
        if !whole && self.page != Page::Convo {
            return false;
        }
        let seq = if whole { None } else { self.mark_target() };
        if !whole && seq.is_none() {
            return false;
        }
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        let traj = crate::index::traj_id_of(&self.traj);
        let path = self.traj.path.clone();
        let done = self.with_labels(true, |l| l.toggle(traj, &path, seq, &code.code, at));
        self.marked = Some(match done {
            Some(Ok(on)) => {
                let what = if whole { "整条" } else { "" };
                format!("{}{what} {}", if on { "标了" } else { "去掉" }, code.name)
            }
            Some(Err(e)) => format!("标不上：{e}"),
            None => "标不上：打不开标注文件".into(),
        });
        true
    }

    /// The labels of this trajectory by event (None: the whole trajectory), shown by name.
    pub fn marks(&self) -> HashMap<Option<u32>, Vec<String>> {
        let mut out: HashMap<Option<u32>, Vec<String>> = HashMap::new();
        let traj = crate::index::traj_id_of(&self.traj);
        let got =
            self.with_labels(false, |db| (db.codebook().unwrap_or_default(), db.list(Some(traj)).unwrap_or_default()));
        let Some((codebook, labels)) = got else { return out };
        let names: HashMap<String, String> = codebook.into_iter().map(|c| (c.code, c.name)).collect();
        for l in labels {
            let name = if l.code == tscope_store::labels::NOTE {
                // Kept short beside the step: the whole note is in the note box (m).
                let flat = l.note.split_whitespace().collect::<Vec<_>>().join(" ");
                format!("笔记：{}", crate::reader::first_line(&flat, NOTE_SHOWN))
            } else {
                names.get(&l.code).cloned().unwrap_or(l.code)
            };
            out.entry(l.seq).or_default().push(name);
        }
        out
    }

    /// Your note on a step (None: on the whole trajectory), whole; None when there is none.
    pub fn note_on(&self, seq: Option<u32>) -> Option<String> {
        self.labels_dir.as_ref()?;
        let traj = crate::index::traj_id_of(&self.traj);
        self.with_labels(false, |l| l.note(traj, seq).ok().flatten()).flatten().filter(|n| !n.trim().is_empty())
    }

    /// The marks on the whole trajectory, for the header.
    pub fn trajectory_marks(&self) -> Vec<String> {
        self.marks().remove(&None).unwrap_or_default()
    }

    pub fn act(&mut self, a: Action) {
        // 回放 (on the session strip): while one is on, Enter stops it at its step and Esc
        // stops it and goes back to where you were.
        match a {
            Action::Replay => return self.replay_toggle(),
            Action::ReplayFaster | Action::ReplaySlower => {
                if let Some(r) = &mut self.replay {
                    r.change_speed(a == Action::ReplayFaster);
                }
                return;
            }
            Action::Close if self.replay.is_some() && !self.help => {
                if let Some((expand, selected, turn)) = self.replay_base.clone() {
                    self.opts.expand = expand;
                    self.opts.selected = selected;
                    self.turn = turn;
                    self.model = build(&self.traj, &self.rules, &self.opts);
                    self.rebuild();
                }
                return self.replay_stop();
            }
            Action::Enter if self.replay.is_some() => return self.replay_stop(),
            _ => {}
        }
        if matches!(a, Action::Replay | Action::ReplayFaster | Action::ReplaySlower) {
            return;
        }
        // Moving about by hand stops following the latest turn (01 LV-2); End starts it again.
        if !matches!(a, Action::Follow | Action::Help | Action::Search) {
            self.following = false;
        }
        // On a dataset sample, [ and ] go to the group's other samples, on the same page (05 M3-5).
        if matches!(a, Action::PrevTurn | Action::NextTurn) && self.siblings.len() > 1 && self.depth() == 0 {
            self.switch_sample(if a == Action::NextTurn { 1 } else { -1 });
            return;
        }
        if self.page == Page::Changes && self.changes_key(a) {
            return;
        }
        if self.page == Page::Raw && self.raw_key(a) {
            return;
        }
        if self.page.sums_up() {
            match a {
                // The overview has no rows of its own to move on.
                Action::Down | Action::Up | Action::Enter | Action::ToggleFlat | Action::CopyMenu => return,
                // n and p go into the conversation, to the next place worth a look.
                Action::NextHighlight | Action::PrevHighlight | Action::PrevTurn | Action::NextTurn => {
                    self.push();
                    self.page = Page::Convo;
                }
                _ => {}
            }
        }
        match a {
            Action::Down => self.move_focus(1),
            Action::Up => self.move_focus(-1),
            Action::Enter => self.enter(),
            Action::Close => {
                if self.help {
                    self.help = false;
                } else if self.page == Page::Raw {
                    self.back();
                } else if self.opts.selected.is_some() {
                    self.opts.selected = None;
                    self.rebuild();
                } else if !self.query.is_empty() {
                    self.set_query("");
                }
            }
            Action::Back => self.back(),
            Action::PrevTurn => self.go_turn(self.turn.checked_sub(1)),
            Action::NextTurn => self.go_turn(Some(self.turn + 1)),
            // With a search, n and p walk its hits; without, the 值得看的地方 (03 §2.2).
            Action::NextHighlight if !self.query.is_empty() => self.jump_hit(1),
            Action::PrevHighlight if !self.query.is_empty() => self.jump_hit(-1),
            Action::NextHighlight => self.jump_highlight(1),
            Action::PrevHighlight => self.jump_highlight(-1),
            Action::Search => self.searching = true,
            Action::Follow => {
                self.following = true;
                self.go_latest();
            }
            Action::OpenRaw => self.show_page(Page::Raw),
            Action::ToggleFlat => {
                if let Some(index) = self.current().map(|t| t.index) {
                    if !self.opts.flat_turns.remove(&index) {
                        self.opts.flat_turns.insert(index);
                    }
                    self.rebuild();
                }
            }
            Action::Help => self.help = !self.help,
            Action::ShowOverview => self.show_page(Page::Overview),
            Action::ShowConvo => self.show_page(Page::Convo),
            Action::ShowChanges => self.show_page(Page::Changes),
            Action::ShowRaw => self.show_page(Page::Raw),
            Action::CopyMenu => self.copy_menu = self.selected().is_some() && self.page == Page::Convo,
            // Taken above, on the 时间线 page only.
            Action::Replay | Action::ReplayFaster | Action::ReplaySlower => {}
            // Taken above, on their pages.
            Action::NextColumn | Action::ViewMode => {}
        }
    }

    /// Click on a row: focus it, then act as Enter.
    pub fn click(&mut self, key: &str) {
        self.focus = Some(key.to_string());
        self.enter();
    }

    fn rebuild(&mut self) {
        self.model = build(&self.traj, &self.rules, &self.opts);
        let rows = self.rows();
        if !rows.iter().any(|r| r.focusable && Some(&r.key) == self.focus.as_ref()) {
            self.focus = rows.iter().find(|r| r.focusable).map(|r| r.key.clone());
        }
    }

    fn focus_first(&mut self) {
        self.focus = self.rows().into_iter().find(|r| r.focusable).map(|r| r.key);
    }

    fn focused_row(&self) -> Option<Row> {
        let key = self.focus.as_ref()?;
        self.rows().into_iter().find(|r| &r.key == key)
    }

    fn focused_step(&self) -> Option<&StepVm> {
        let row = self.focused_row()?;
        if row.kind != RowKind::Step {
            return None;
        }
        let n: usize = row.key.rsplit_once(".n")?.1.parse().ok()?;
        crate::reader::steps_in(self.current()?).into_iter().find(|s| s.n == n)
    }

    fn move_focus(&mut self, d: isize) {
        let rows: Vec<Row> = self.rows().into_iter().filter(|r| r.focusable).collect();
        if rows.is_empty() {
            return;
        }
        let at = self.focus.as_ref().and_then(|k| rows.iter().position(|r| &r.key == k));
        let next = match at {
            None => 0,
            Some(i) => (i as isize + d).clamp(0, rows.len() as isize - 1) as usize,
        };
        self.focus = Some(rows[next].key.clone());
        // With the detail open, moving onto another step shows that step (上一步 / 下一步).
        if self.opts.selected.is_some() && rows[next].kind == RowKind::Step {
            self.select_focused();
        }
    }

    fn enter(&mut self) {
        let Some(row) = self.focused_row() else { return };
        match row.kind {
            RowKind::Round | RowKind::Segment => {
                let id = row.key.clone();
                let open = row.open.unwrap_or(false);
                self.opts.expand.insert(id, !open);
                self.rebuild();
            }
            RowKind::Step => match self.focused_step().and_then(|s| s.subagent.clone().map(|id| (id, s.title.clone())))
            {
                Some((id, title)) => self.enter_subagent(&id, &title),
                None => self.select_focused(),
            },
            RowKind::Reads => {
                // 乙 merges reads (key `t3.n4-9`); Enter opens the first one.
                let first = row.key.split(".n").nth(1).and_then(|r| r.split('-').next());
                if let Some(n) = first.and_then(|s| s.trim().parse().ok()) {
                    let index = self.current().map_or(0, |t| t.index);
                    self.select(index, n);
                }
            }
            RowKind::Note | RowKind::Thinking if row.seq.is_some() => self.show_page(Page::Raw),
            RowKind::Note if row.tag == "分支" => {
                if let Some(to) = self.current().and_then(|t| t.rewound_from) {
                    self.push();
                    self.go_turn(Some(to));
                }
            }
            _ => {}
        }
    }

    fn select_focused(&mut self) {
        let Some(step) = self.focused_step() else { return };
        let n = step.n;
        let index = self.current().map_or(0, |t| t.index);
        self.select(index, n);
    }

    /// Select a step, and keep its round and segment open after the selection moves on.
    fn select(&mut self, turn_index: usize, n: usize) {
        if self.opts.selected != Some((turn_index, n)) {
            self.output_more = (None, 0);
            self.copy_menu = false;
        }
        self.opts.selected = Some((turn_index, n));
        self.model = build(&self.traj, &self.rules, &self.opts);
        if let Some(t) = self.model.turns.iter().find(|t| t.index == turn_index) {
            for id in containers_of(t, n) {
                self.opts.expand.insert(id, true);
            }
        }
        self.rebuild();
        self.focus = Some(format!("t{turn_index}.n{n}"));
    }

    /// Show the turn at this position in `model.turns` (a click in the outline).
    pub fn show_turn(&mut self, pos: usize) {
        self.go_turn(Some(pos));
    }

    fn go_turn(&mut self, to: Option<usize>) {
        let Some(to) = to.filter(|&i| i < self.model.turns.len()) else { return };
        if to == self.turn {
            return;
        }
        self.following = false;
        self.turn = to;
        self.opts.selected = None;
        self.copy_menu = false;
        self.rebuild();
        self.focus_first();
    }

    fn jump_highlight(&mut self, d: isize) {
        let n = self.model.highlights.len();
        if n == 0 {
            return;
        }
        let next = match self.highlight {
            None if d > 0 => 0,
            None => n - 1,
            Some(i) => (i as isize + d).rem_euclid(n as isize) as usize,
        };
        self.highlight = Some(next);
        let h = self.model.highlights[next].clone();
        if let Some(pos) = self.model.turns.iter().position(|t| t.index == h.turn)
            && pos != self.turn
        {
            self.turn = pos;
            self.opts.selected = None;
            self.rebuild();
            self.focus_first();
        }
        if let Some(step) = h.step {
            self.select(h.turn, step);
        }
    }

    fn push(&mut self) {
        self.history.push(Place::Here {
            turn: self.turn,
            focus: self.focus.clone(),
            selected: self.opts.selected,
            page: self.page,
            file: self.changes_file,
        });
    }

    fn back(&mut self) {
        match self.history.pop() {
            None => {}
            Some(Place::Here { turn, focus, selected, page, file }) => {
                self.turn = turn;
                self.page = page;
                self.changes_file = file;
                if self.opts.selected != selected {
                    self.opts.selected = selected;
                    self.rebuild();
                }
                self.focus = focus;
            }
            Some(Place::Up(level)) => {
                let l = *level;
                let lent = mem::take(&mut self.traj.subagents);
                self.traj = l.traj;
                self.traj.subagents = lent;
                self.opts = l.opts;
                self.model = l.model;
                self.turn = l.turn;
                self.page = l.page;
                self.focus = l.focus;
                self.highlight = l.highlight;
                self.output_more = (None, 0);
                self.copy_menu = false;
                self.clear_search();
                if self.depth() == 0 {
                    *self.top_strip.borrow_mut() = None;
                    if let Some(t) = self.pending_whole.take() {
                        self.replace(t);
                    }
                    for (d, subs) in mem::take(&mut self.pending) {
                        self.grow(d, subs);
                    }
                }
            }
        }
    }

    /// Open a subagent's own reader (03 §6.1); Backspace comes back to the same place.
    /// Does nothing if the subagent's file was not found.
    pub fn enter_subagent(&mut self, agent_id: &str, title: &str) {
        let Some(mut sub) = self.traj.subagent(agent_id).cloned() else { return };
        let call_seq = self.traj.events.iter().find_map(|e| match &e.kind {
            EventKind::ToolCall(c) if c.result.as_ref().and_then(|r| r.agent_id.as_deref()) == Some(agent_id) => {
                Some(e.seq)
            }
            _ => None,
        });
        if self.depth() == 0 {
            *self.top_strip.borrow_mut() = Some(self.strip());
        }
        // Reading something else now: stop following the latest turn.
        self.following = false;
        // Subagent files sit side by side, so one subagent can link to another it started:
        // lend it the list, and take it back on the way out.
        sub.subagents = mem::take(&mut self.traj.subagents);
        let opts = ReaderOpts { subagent: true, tz_offset_min: self.opts.tz_offset_min, ..Default::default() };
        let model = build(&sub, &self.rules, &opts);
        let turn = model.turns.iter().position(|t| t.prompt_seq.is_some()).unwrap_or(0);
        let up = Level {
            traj: mem::replace(&mut self.traj, sub),
            opts: mem::replace(&mut self.opts, opts),
            model: mem::replace(&mut self.model, model),
            turn: mem::replace(&mut self.turn, turn),
            page: mem::replace(&mut self.page, Page::Convo),
            focus: self.focus.take(),
            highlight: self.highlight.take(),
            entered: format!("子代理 {title}"),
            call_seq,
        };
        self.history.push(Place::Up(Box::new(up)));
        // The panel is about the session's own events: closed, and an answer on its way dropped.
        self.ask = None;
        self.awaited = None;
        self.output_more = (None, 0);
        self.copy_menu = false;
        self.clear_search();
        self.focus_first();
    }

    /// How many subagents deep the reader is: 0 in the session you opened.
    pub fn depth(&self) -> usize {
        self.history.iter().filter(|p| matches!(p, Place::Up(_))).count()
    }

    /// The breadcrumb inside a subagent: `["主会话", "子代理 …"]`; empty at the top.
    pub fn trail(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .history
            .iter()
            .filter_map(|p| match p {
                Place::Up(l) => Some(l.entered.clone()),
                Place::Here { .. } => None,
            })
            .collect();
        if !out.is_empty() {
            out.insert(0, "主会话".into());
        }
        out
    }

    /// The rows of the turn on screen, folded as the model says.
    pub fn rows(&self) -> Vec<Row> {
        let Some(t) = self.current() else { return Vec::new() };
        let mut out = Vec::new();
        if t.prompt_seq.is_some() {
            let who = match t.origin {
                _ if self.model.subagent => "主代理",
                TurnOrigin::Human => "你",
                TurnOrigin::System => "系统",
            };
            let title = if t.origin == TurnOrigin::System { t.headline.clone() } else { t.prompt.clone() };
            out.push(row(RowKind::Prompt, 0, format!("t{}.p", t.index), who, title));
            out[0].seq = t.prompt_seq;
        }
        if let (Some(p), Some(first)) = (t.prompt_seq, out.first_mut()) {
            first.hit = self.hit_set.contains(&p);
        }
        for b in &t.blocks {
            push_block(&mut out, t.index, b, 0, &self.hit_set);
        }
        out.extend(self.quiet_after(t));
        if let Some(f) = &self.focus {
            for r in &mut out {
                r.focused = r.focusable && &r.key == f;
            }
        }
        if self.labels_dir.is_some() {
            let marks = self.marks();
            for r in out.iter_mut().filter(|r| r.seq.is_some()) {
                if let Some(m) = marks.get(&r.seq) {
                    r.marks = m.clone();
                }
            }
        }
        self.add_tracks(t, &mut out);
        out
    }

    /// 离开: how long nothing happened between this turn's end and the next turn, when that is
    /// longer than a wait for you counts ([`crate::overview::AWAY_AFTER`]).
    fn quiet_after(&self, t: &TurnVm) -> Option<Row> {
        let strip = self.strip();
        if !strip.timed {
            return None;
        }
        let pos = strip.turns.iter().position(|x| x.index == t.index)?;
        let (a, b) = (strip.turns[pos].b, strip.turns.get(pos + 1)?.a);
        if b - a <= crate::overview::AWAY_AFTER {
            return None;
        }
        let tz = self.opts.tz_offset_min;
        let mut r = row(
            RowKind::Note,
            0,
            format!("t{}.quiet", t.index),
            "",
            format!("{}没有动静", crate::reader::duration_text(b - a)),
        );
        r.tag = "离开".into();
        r.right = format!("{}–{}", crate::reader::clock(a, tz), crate::reader::clock(b, tz));
        Some(r)
    }

    /// Each round's and step's place in the turn, and a round's time on its right.
    fn add_tracks(&self, t: &TurnVm, out: &mut [Row]) {
        let strip = self.strip();
        if !strip.timed {
            return;
        }
        let Some(st) = strip.turns.iter().find(|x| x.index == t.index) else { return };
        let span = (st.b - st.a).max(1) as f32;
        let f = |ms: tscope_model::Millis| ((ms - st.a) as f32 / span).clamp(0.0, 1.0);
        let steps: HashMap<u32, &StepVm> = crate::reader::steps_in(t).into_iter().map(|s| (s.seq, s)).collect();
        // A step's stretch: from its call to its result.
        let stretch = |s: &StepVm| {
            let at = self.traj.events.get(s.seq as usize).and_then(|e| e.ts)?;
            Some((at, at + s.duration_ms.unwrap_or(0)))
        };
        let kind_of = |s: &StepVm| {
            if s.status == StepStatus::Failed {
                Kind::Fail
            } else if s.subagent.is_some() {
                Kind::Subagent
            } else {
                Kind::Tool
            }
        };
        let mut segments: HashMap<&str, Vec<&StepVm>> = HashMap::new();
        fn walk<'a>(b: &'a Block, out: &mut HashMap<&'a str, Vec<&'a StepVm>>) {
            match b {
                Block::Segment(sg) => {
                    let mut v = Vec::new();
                    fn steps<'a>(b: &'a Block, v: &mut Vec<&'a StepVm>) {
                        match b {
                            Block::Step(s) => v.push(s),
                            Block::Reads { steps: ss, .. } => v.extend(ss),
                            Block::Segment(x) => x.items.iter().for_each(|b| steps(b, v)),
                            Block::Round(x) => x.blocks.iter().for_each(|b| steps(b, v)),
                            _ => {}
                        }
                    }
                    sg.items.iter().for_each(|b| steps(b, &mut v));
                    out.insert(sg.id.as_str(), v);
                }
                Block::Round(r) => r.blocks.iter().for_each(|b| walk(b, out)),
                _ => {}
            }
        }
        t.blocks.iter().for_each(|b| walk(b, &mut segments));
        for r in out.iter_mut() {
            match r.kind {
                RowKind::Segment => {
                    let Some(ss) = segments.get(r.key.as_str()) else { continue };
                    let parts: Vec<(Kind, f32, f32)> =
                        ss.iter().filter_map(|s| stretch(s).map(|(a, b)| (kind_of(s), f(a), f(b)))).collect();
                    let (Some(a), Some(b)) = (
                        ss.iter().filter_map(|s| stretch(s)).map(|x| x.0).min(),
                        ss.iter().filter_map(|s| stretch(s)).map(|x| x.1).max(),
                    ) else {
                        continue;
                    };
                    r.track = Some(Track { a: f(a), b: f(b), parts });
                    r.right = duration_text(b - a);
                }
                RowKind::Round => {
                    let n = r.key.rsplit_once(".r").and_then(|(_, n)| n.parse::<usize>().ok());
                    if let Some(rd) = n.and_then(|n| st.rounds.iter().find(|x| x.index + 1 == n)) {
                        let parts = rd.parts.iter().map(|p| (p.kind, f(p.a), f(p.b))).collect();
                        r.track = Some(Track { a: f(rd.a), b: f(rd.b), parts });
                        r.right = duration_text(rd.b - rd.a);
                    }
                }
                RowKind::Step => {
                    let Some(s) = r.seq.and_then(|q| steps.get(&q)) else { continue };
                    let Some((at, end)) = stretch(s) else { continue };
                    r.track = Some(Track { a: f(at), b: f(end), parts: vec![(kind_of(s), f(at), f(end))] });
                }
                _ => {}
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OutlineKind {
    Turn,
    Subagent,
    Compaction,
    Away,
}

/// One line of the outline (03 §2.2): a turn, and under it the subagents it started and the
/// compactions and breaks inside it, in order.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OutlineItem {
    pub kind: OutlineKind,
    /// Position in `model.turns` of the turn the item belongs to.
    pub turn: usize,
    /// The turn number, for turns.
    pub lead: String,
    pub title: String,
    pub sub: String,
    /// The turn's first tag ("测试失败 2 次，已修复").
    pub tag: Option<String>,
    pub flagged: bool,
    /// The turn on screen, or an item inside it.
    pub on: bool,
    /// The conversation row the item points at.
    pub row: Option<String>,
    /// For subagents: the id to enter.
    pub agent: Option<String>,
}

impl ReaderNav {
    pub fn outline(&self) -> Vec<OutlineItem> {
        let mut out = Vec::new();
        for (pos, t) in self.model.turns.iter().enumerate() {
            let on = pos == self.turn;
            let mut sub = Vec::new();
            if let Some(c) = &t.clock {
                sub.push(c.clone());
            }
            if let Some(d) = t.duration_ms {
                sub.push(duration_text(d));
            }
            sub.push(format!("{} 步", t.n_steps));
            out.push(OutlineItem {
                kind: OutlineKind::Turn,
                turn: pos,
                lead: t.index.to_string(),
                title: if t.prompt_seq.is_none() { "开场".to_string() } else { t.headline.clone() },
                sub: sub.join(" · "),
                tag: t.tags.first().cloned(),
                flagged: t.ends_failed || t.tags.iter().any(|g| g.contains("中断")),
                on,
                row: None,
                agent: None,
            });
            let mut inner = Vec::new();
            for b in &t.blocks {
                outline_events(b, t.index, &mut inner);
            }
            for (kind, row, title, agent) in inner {
                let sub = match (&kind, &agent) {
                    (OutlineKind::Subagent, Some(id)) => {
                        self.traj.subagent(id).map(subagent_counts).unwrap_or_default()
                    }
                    _ => String::new(),
                };
                let seq = row.rsplit_once(".x").and_then(|(_, seq)| seq.parse::<usize>().ok());
                let ts = seq.and_then(|seq| self.traj.events.get(seq)).and_then(|e| e.ts);
                let title = match kind {
                    // How long you were gone: from the last event before it that has a time.
                    OutlineKind::Away => {
                        let before = seq.and_then(|seq| self.traj.events[..seq].iter().rev().find_map(|e| e.ts));
                        match (before, ts) {
                            (Some(a), Some(b)) if b > a => format!("离开 {} · {title}", duration_text(b - a)),
                            _ => format!("离开 · {title}"),
                        }
                    }
                    _ => title,
                };
                let title = match ts.map(|ts| crate::reader::clock(ts, self.opts.tz_offset_min)) {
                    Some(c) => format!("{c} {title}"),
                    None => title,
                };
                out.push(OutlineItem {
                    kind,
                    turn: pos,
                    lead: String::new(),
                    title,
                    sub,
                    tag: None,
                    flagged: false,
                    on,
                    row: Some(row),
                    agent,
                });
            }
        }
        out
    }

    /// A click in the outline: show that turn; a subagent opens. Returns the row to bring into
    /// view, if the item points at one.
    pub fn open_outline(&mut self, item: &OutlineItem) -> Option<String> {
        self.go_turn(Some(item.turn));
        match (&item.kind, &item.agent) {
            (OutlineKind::Subagent, Some(id)) => {
                let title = item.title.clone();
                self.enter_subagent(id, &title);
                None
            }
            _ => item.row.clone(),
        }
    }
}

/// "23 步 · 报错 1 次" for a subagent's own run.
fn subagent_counts(t: &Trajectory) -> String {
    let calls: Vec<_> = t
        .events
        .iter()
        .filter_map(|e| match &e.kind {
            tscope_model::EventKind::ToolCall(c) => Some(c),
            _ => None,
        })
        .collect();
    let errors = calls.iter().filter(|c| c.result.as_ref().is_some_and(|r| r.is_error)).count();
    if errors > 0 { format!("{} 步 · 报错 {errors} 次", calls.len()) } else { format!("{} 步", calls.len()) }
}

type OutlineEvent = (OutlineKind, String, String, Option<String>);

fn outline_events(b: &Block, turn: usize, out: &mut Vec<OutlineEvent>) {
    match b {
        Block::Note { seq, kind: NoteKind::Compaction, text } => {
            out.push((OutlineKind::Compaction, format!("t{turn}.x{seq}"), text.clone(), None))
        }
        Block::Note { seq, kind: NoteKind::Away, text } => {
            out.push((OutlineKind::Away, format!("t{turn}.x{seq}"), text.clone(), None))
        }
        Block::Step(s) => {
            if let Some(id) = &s.subagent {
                out.push((OutlineKind::Subagent, format!("t{turn}.n{}", s.n), s.title.clone(), Some(id.clone())));
            }
        }
        Block::Reads { steps, .. } => {
            for s in steps {
                outline_events(&Block::Step(s.clone()), turn, out);
            }
        }
        Block::Segment(sg) => sg.items.iter().for_each(|b| outline_events(b, turn, out)),
        Block::Round(r) => r.blocks.iter().for_each(|b| outline_events(b, turn, out)),
        _ => {}
    }
}

/// Round and segment ids that contain step `n`.
fn containers_of(t: &TurnVm, n: usize) -> Vec<String> {
    fn walk(b: &Block, n: usize, path: &mut Vec<String>) -> bool {
        match b {
            Block::Step(s) => s.n == n,
            Block::Reads { steps, .. } => steps.iter().any(|s| s.n == n),
            Block::Segment(s) => {
                path.push(s.id.clone());
                if s.items.iter().any(|b| walk(b, n, path)) {
                    return true;
                }
                path.pop();
                false
            }
            Block::Round(r) => {
                path.push(r.id.clone());
                if r.blocks.iter().any(|b| walk(b, n, path)) {
                    return true;
                }
                path.pop();
                false
            }
            _ => false,
        }
    }
    let mut path = Vec::new();
    for b in &t.blocks {
        if walk(b, n, &mut path) {
            break;
        }
    }
    path
}

fn row(kind: RowKind, depth: u8, key: String, lead: &str, title: String) -> Row {
    Row {
        kind,
        depth,
        key,
        lead: lead.to_string(),
        tag: String::new(),
        title,
        fact: String::new(),
        right: String::new(),
        detail: None,
        mono: false,
        failed: false,
        open: None,
        selected: false,
        focused: false,
        focusable: false,
        hit: false,
        seq: None,
        marks: Vec::new(),
        track: None,
    }
}

fn step_row(turn: usize, s: &StepVm, depth: u8) -> Row {
    let (tag, title, mono) = crate::reader::step_text(s);
    let mut r = row(RowKind::Step, depth, format!("t{turn}.n{}", s.n), &s.n.to_string(), title);
    r.tag = tag;
    r.mono = mono;
    r.fact = s.outcome.clone().unwrap_or_default();
    r.right = s.duration_ms.map(duration_text).unwrap_or_default();
    r.failed = s.status == StepStatus::Failed;
    r.selected = s.selected;
    r.focusable = true;
    r.seq = Some(s.seq);
    r
}

/// Whether a block is, or holds, one of these events.
fn holds(b: &Block, seqs: &HashSet<u32>) -> bool {
    if seqs.is_empty() {
        return false;
    }
    match b {
        Block::Text { seq, .. } | Block::Thinking { seq, .. } | Block::Note { seq, .. } => seqs.contains(seq),
        Block::Step(s) => seqs.contains(&s.seq),
        Block::Reads { steps, .. } => steps.iter().any(|s| seqs.contains(&s.seq)),
        Block::Segment(s) => s.items.iter().any(|b| holds(b, seqs)),
        Block::Round(r) => r.blocks.iter().any(|b| holds(b, seqs)),
    }
}

/// Round and segment ids that contain event `seq`.
fn containers_of_seq(t: &TurnVm, seq: u32) -> Vec<String> {
    let one: HashSet<u32> = [seq].into();
    let mut path = Vec::new();
    let mut blocks = &t.blocks;
    'down: loop {
        for b in blocks {
            match b {
                Block::Round(r) if holds(b, &one) => {
                    path.push(r.id.clone());
                    blocks = &r.blocks;
                    continue 'down;
                }
                Block::Segment(s) if holds(b, &one) => {
                    path.push(s.id.clone());
                    blocks = &s.items;
                    continue 'down;
                }
                _ => {}
            }
        }
        return path;
    }
}

fn push_block(out: &mut Vec<Row>, turn: usize, b: &Block, depth: u8, hits: &HashSet<u32>) {
    let at = out.len();
    push_block_rows(out, turn, b, depth, hits);
    if let Some(r) = out.get_mut(at) {
        r.hit = holds(b, hits);
    }
}

fn push_block_rows(out: &mut Vec<Row>, turn: usize, b: &Block, depth: u8, hits: &HashSet<u32>) {
    match b {
        Block::Text { seq, text, last } => {
            let kind = if *last { RowKind::Reply } else { RowKind::Text };
            out.push(row(kind, depth, format!("t{turn}.x{seq}"), "", text.trim().to_string()));
        }
        // Rows that are not the body (design/v4 b3-states, B1 欠的): a small tag in front, a line,
        // and on the right what Enter opens.
        Block::Thinking { seq, chars, head } => {
            let title = if *chars == 0 || head.is_empty() {
                "这段没有记录正文，只保存了签名".to_string()
            } else {
                head.clone()
            };
            let mut r = row(RowKind::Thinking, depth, format!("t{turn}.x{seq}"), "", title);
            r.tag = "思考".into();
            if *chars > 0 {
                r.right = format!("{} 字 ▸", crate::reader::group_digits(*chars as u64));
                r.focusable = true;
                r.seq = Some(*seq);
            }
            out.push(r);
        }
        Block::Note { seq, kind, text } => {
            let mut r = row(RowKind::Note, depth, format!("t{turn}.x{seq}"), "", text.clone());
            r.tag = match kind {
                NoteKind::Interrupt => "中断",
                NoteKind::Compaction => "压缩",
                NoteKind::Away => "离开",
                NoteKind::Branch => "分支",
                NoteKind::LocalCommand => "命令",
                NoteKind::Prompt => "消息",
                NoteKind::Unknown => "未识别",
                NoteKind::Broken => "坏行",
                NoteKind::Meta => "",
            }
            .to_string();
            r.failed = matches!(kind, NoteKind::Broken | NoteKind::Interrupt);
            r.mono = matches!(kind, NoteKind::LocalCommand);
            // The 回头重来 card: Enter shows the route that was left.
            if matches!(kind, NoteKind::Branch) && text.starts_with("回头重来") {
                r.focusable = true;
                r.right = "看那条 ▸".into();
            }
            // A record nothing recognises (01 RDR-9), a broken line, a compaction: Enter shows
            // the record on the 原文 page.
            if matches!(kind, NoteKind::Unknown | NoteKind::Broken | NoteKind::Compaction) {
                r.focusable = true;
                r.seq = Some(*seq);
                r.right = "在原文里看 ▸".into();
            }
            out.push(r);
        }
        Block::Step(s) => out.push(step_row(turn, s, depth)),
        Block::Reads { title, steps } => {
            let first = steps.first().map_or(0, |s| s.n);
            let last = steps.last().map_or(0, |s| s.n);
            let mut r = row(
                RowKind::Reads,
                depth,
                format!("t{turn}.n{first}-{last}"),
                "",
                title.trim_start_matches("读 ").to_string(),
            );
            r.tag = "读了".into();
            r.right = format!("第 {first}–{last} 步 ▸");
            r.focusable = true;
            out.push(r);
        }
        Block::Segment(s) => {
            let mut r = row(RowKind::Segment, depth, s.id.clone(), "", s.title.clone());
            r.tag = s.activity.to_string();
            r.fact = s.summary.clone();
            r.right = format!("{} 步", s.n_steps);
            r.failed = s.failed;
            r.open = Some(s.expanded);
            r.focusable = true;
            out.push(r);
            if s.expanded {
                for it in &s.items {
                    push_block(out, turn, it, depth + 1, hits);
                }
            }
        }
        Block::Round(rv) => {
            let mut r = row(RowKind::Round, depth, rv.id.clone(), &format!("第 {} 轮", rv.index), rv.title.clone());
            r.right = format!("{} 步", rv.n_steps);
            r.failed = rv.failed;
            r.open = Some(rv.expanded);
            r.focusable = true;
            out.push(r);
            if rv.expanded {
                for it in &rv.blocks {
                    push_block(out, turn, it, depth + 1, hits);
                }
            }
        }
    }
}

// ---- design/v4: what both front ends draw around the conversation ---------------------------

/// One line of 值得看的地方: what it is, what happened there, where.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Moment {
    pub label: &'static str,
    /// The step's result ("✗ 2 项失败"), or what you wrote (你纠正).
    pub text: String,
    /// "第 12 步", "第 3 回合".
    pub at: String,
    pub seq: u32,
    pub turn: usize,
    /// The step the detail pane shows.
    pub on: bool,
}

/// The last change before a step that failed (失败前最后一次改这里).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LastEdit {
    pub step: usize,
    pub seq: u32,
    pub path: String,
    pub added: u32,
    pub removed: u32,
    /// (mark, line number, text): a few lines around the change.
    pub lines: Vec<(crate::changes::Mark, Option<u32>, String)>,
}

/// The step the detail pane shows, with what is said above its output.
#[derive(Debug)]
pub struct Pane {
    /// The turn's index.
    pub turn: usize,
    pub step: StepVm,
    /// Nothing is picked: the turn's first highlighted step, else its first.
    pub preview: bool,
    /// "第 2 回合 · 第 2 轮 · 第 12 步".
    pub head: String,
    pub tag: String,
    /// The command, else the step's title.
    pub title: String,
    /// "✗ 1 项失败", "退出码 101", "14 秒", "18:08:50"; true: said in red.
    pub facts: Vec<(String, bool)>,
    pub detail: io::Result<StepDetail>,
    /// Lines of output, and which of `output_head`'s lines report the failure.
    pub lines: usize,
    pub bad: Vec<usize>,
    pub last_edit: Option<LastEdit>,
    /// The steps before and after it in the turn (上一步 / 下一步).
    pub prev: Option<usize>,
    pub next: Option<usize>,
    /// Your note on this step, whole (beside the step only "笔记" shows).
    pub note: Option<String>,
}

/// "18:08:50".
pub fn clock_secs(ts: tscope_model::Millis, tz_offset_min: i32) -> String {
    let secs = ts.div_euclid(1000) + tz_offset_min as i64 * 60;
    let day = secs.rem_euclid(86_400);
    format!("{:02}:{:02}:{:02}", day / 3600, (day % 3600) / 60, day % 60)
}

/// Which lines of a failed run's output say what failed: the failing test, the panic and its
/// assertion with the lines indented under them, the summary.
pub fn failing_lines(text: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut inside = false;
    for (i, l) in text.lines().enumerate() {
        let t = l.trim_start();
        let lead = |p: &str| t.starts_with(p);
        let bad = t.contains("FAILED")
            || t.contains("panicked at")
            || lead("error")
            || lead("Error")
            || lead("assertion")
            || lead("FAIL")
            || lead("✗")
            || lead("E   ");
        let more =
            inside && !t.is_empty() && (l.starts_with(' ') || l.starts_with('\t') || lead("left") || lead("right"));
        if bad || more {
            out.push(i);
        }
        inside = (bad || more) && !lead("test result");
    }
    out
}

impl ReaderNav {
    fn cache_key(&self) -> CacheKey {
        (self.traj.path.clone(), self.traj.events.len(), self.depth())
    }

    /// The session strip (design/v4 §v4.1), made once per session state.
    pub fn strip(&self) -> Arc<Strip> {
        let key = self.cache_key();
        let mut c = self.strip_cache.borrow_mut();
        match &*c {
            Some((k, s)) if *k == key => s.clone(),
            _ => {
                let s = Arc::new(crate::strip::build(&self.model, &self.traj));
                *c = Some((key, s.clone()));
                s
            }
        }
    }

    /// The 改动 page's changes, read once per session state.
    pub fn changes_shared(&self) -> Arc<crate::changes::Changes> {
        let key = self.cache_key();
        let mut c = self.changes_cache.borrow_mut();
        match &*c {
            Some((k, s)) if *k == key => s.clone(),
            _ => {
                let s = Arc::new(self.changes());
                *c = Some((key, s.clone()));
                s
            }
        }
    }

    /// Clock times over the current turn's rounds: (fraction of the turn, "18:05"), its start,
    /// round minutes inside, its end.
    pub fn axis(&self) -> Vec<(f32, String)> {
        let strip = self.strip();
        let Some(t) = self.current() else { return Vec::new() };
        let Some(st) = strip.turns.iter().find(|x| x.index == t.index) else { return Vec::new() };
        let span = st.b - st.a;
        if !strip.timed || span < 60_000 {
            return Vec::new();
        }
        let tz = self.opts.tz_offset_min;
        let minutes = span / 60_000;
        let every = [1, 2, 5, 10, 15, 30, 60, 120, 240].into_iter().find(|m| minutes / m <= 3).unwrap_or(480) * 60_000;
        let shift = tz as i64 * 60_000;
        let (first, last) = (crate::reader::clock(st.a, tz), crate::reader::clock(st.b, tz));
        let mut out = vec![(0.0, first.clone())];
        let mut at = (st.a + shift).div_euclid(every) * every + every - shift;
        while at < st.b {
            let f = (at - st.a) as f32 / span as f32;
            let text = crate::reader::clock(at, tz);
            if (0.12..=0.88).contains(&f) && text != first && text != last {
                out.push((f, text));
            }
            at += every;
        }
        if last != first {
            out.push((1.0, last));
        }
        out
    }

    /// 值得看的地方, each with what happened there.
    pub fn moments(&self) -> Vec<Moment> {
        let shown = self.pane_step();
        self.model
            .highlights
            .iter()
            .map(|h| {
                let turn = self.model.turns.iter().find(|t| t.index == h.turn);
                let step =
                    h.step.and_then(|n| turn.and_then(|t| crate::reader::steps_in(t).into_iter().find(|s| s.n == n)));
                let text = match h.kind {
                    crate::reader::HighlightKind::Corrected => turn.map(|t| t.headline.clone()),
                    _ => step.and_then(|s| s.outcome.clone()),
                }
                .unwrap_or_else(|| h.evidence.lines().next().unwrap_or_default().to_string());
                Moment {
                    label: h.kind.label(),
                    text,
                    at: match h.step {
                        Some(n) => format!("第 {n} 步"),
                        None => format!("第 {} 回合", h.turn),
                    },
                    seq: h.seq,
                    turn: h.turn,
                    on: h.step.is_some() && shown == h.step.map(|n| (h.turn, n)),
                }
            })
            .collect()
    }

    /// (turn, step) the detail pane shows: the picked step, else on the conversation the
    /// turn's preview.
    fn pane_step(&self) -> Option<(usize, usize)> {
        self.selected().or_else(|| {
            if self.page != Page::Convo {
                return None;
            }
            let t = self.current()?;
            let steps = crate::reader::steps_in(t);
            let flagged = self.model.highlights.iter().filter(|h| h.turn == t.index).find_map(|h| h.step);
            flagged.or(steps.first().map(|s| s.n)).map(|n| (t.index, n))
        })
    }

    /// The turn's header: "第 2 回合 · 你 · 18:05", and what it did: (text, said in red).
    pub fn header(&self) -> Option<(String, Vec<(String, bool)>)> {
        let turn = self.current()?;
        let who = match turn.prompt_seq {
            None => "开场",
            _ if self.model.subagent => "主代理",
            _ if turn.origin == TurnOrigin::System => "系统",
            _ => "你",
        };
        let mut facts = vec![format!("第 {} 回合 · {who}", turn.index)];
        if let Some(c) = &turn.clock {
            facts.push(c.clone());
        }
        let mut sub = Vec::new();
        if let Some(d) = turn.duration_ms {
            sub.push((format!("做了 {}", duration_text(d)), false));
        }
        if turn.rounds_shown {
            sub.push((format!("{} 轮", turn.n_rounds), false));
        }
        sub.push((format!("{} 步", turn.n_steps), false));
        sub.extend(turn.tags.iter().map(|g| (g.clone(), g.contains("失败") || g.contains("中断"))));
        if turn.flat {
            sub.push(("逐条（按 v 切回）".into(), false));
        }
        Some((facts.join(" · "), sub))
    }

    /// The step the detail pane shows (design/v4: on the conversation it is always open).
    pub fn pane(&self) -> Option<Pane> {
        let (ti, n) = self.pane_step()?;
        let preview = self.selected().is_none();
        let turn = self.model.turns.iter().find(|t| t.index == ti)?;
        let steps = crate::reader::steps_in(turn);
        let at = steps.iter().position(|s| s.n == n)?;
        let step = steps[at].clone();
        let more = if !preview && self.output_more.0 == self.opts.selected { self.output_more.1 } else { 0 };
        let detail = step_detail(&self.traj, step.seq, more);
        let round = turn.calls.iter().find(|c| c.seq == step.seq).map(|c| c.round + 1);
        let mut head = vec![format!("第 {ti} 回合")];
        if let (Some(r), true) = (round, turn.n_rounds > 1) {
            head.push(format!("第 {r} 轮"));
        }
        head.push(format!("第 {n} 步"));
        let failed = step.status == StepStatus::Failed;
        let mut facts = Vec::new();
        if let Some(o) = &step.outcome {
            facts.push((o.clone(), failed));
        }
        if let Ok(d) = &detail
            && let Some(code) = d.exit_code
            && code != 0
            && !step.outcome.as_deref().unwrap_or_default().contains("退出码")
        {
            facts.push((format!("退出码 {code}"), failed));
        }
        if let Some(d) = step.duration_ms {
            facts.push((duration_text(d), false));
        }
        if let Some(ts) = self.traj.events.get(step.seq as usize).and_then(|e| e.ts) {
            facts.push((clock_secs(ts, self.opts.tz_offset_min), false));
        }
        let (lines, bad) = match &detail {
            Ok(d) => (d.output_text.lines().count(), if failed { failing_lines(&d.output_head) } else { Vec::new() }),
            Err(_) => (0, Vec::new()),
        };
        let title =
            step.detail.as_deref().and_then(|c| c.lines().next()).map(str::to_string).unwrap_or_else(|| {
                step.title.strip_prefix(&format!("{} ", step.tag)).unwrap_or(&step.title).to_string()
            });
        Some(Pane {
            turn: ti,
            preview,
            head: head.join(" · "),
            tag: step.tag.to_string(),
            title,
            facts,
            lines,
            bad,
            last_edit: if failed { self.last_edit(ti, step.seq) } else { None },
            prev: at.checked_sub(1).map(|i| steps[i].n),
            next: steps.get(at + 1).map(|s| s.n),
            note: self.note_on(Some(step.seq)),
            detail,
            step,
        })
    }

    /// The change made last in turn `ti` before event `seq`, with a few lines of it.
    fn last_edit(&self, ti: usize, seq: u32) -> Option<LastEdit> {
        use crate::changes::Mark;
        let changes = self.changes_shared();
        let cv = changes
            .files
            .iter()
            .flat_map(|f| &f.changes)
            .filter(|c| c.change.turn == ti && c.change.seq < seq && c.change.by.is_none())
            .max_by_key(|c| (c.change.seq, c.change.nth))?;
        let mut lines = Vec::new();
        for h in &cv.hunks {
            let (mut old, mut new) = (h.old_start, h.new_start);
            for (mark, text) in &h.lines {
                let n = match mark {
                    Mark::Removed => old,
                    _ => new,
                };
                lines.push((*mark, n, text.clone()));
                if *mark != Mark::Added {
                    old = old.map(|x| x + 1);
                }
                if *mark != Mark::Removed {
                    new = new.map(|x| x + 1);
                }
            }
        }
        // From the line before the first change, at most a dozen lines.
        let first = lines.iter().position(|l| l.0 != Mark::Same).unwrap_or(0);
        let from = first.saturating_sub(1);
        let lines: Vec<_> = lines.into_iter().skip(from).take(12).collect();
        Some(LastEdit {
            step: cv.change.step,
            seq: cv.change.seq,
            path: cv.change.path.clone(),
            added: cv.change.added,
            removed: cv.change.removed,
            lines,
        })
    }
}
