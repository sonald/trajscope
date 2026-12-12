//! Full-text index over every session (05 M2-6, 02 §5): tantivy, one document per event
//! that has text (a prompt, the agent's text or thinking, a tool call with its whole input
//! and output). Two fields, as checked in P0-4: `text` split into words by jieba (Chinese
//! and words), `code` as lower-cased trigrams (substrings of names and paths: `parse_dur`).
//!
//! No text is stored: a hit carries where it is (file, event, turn, step) and where its
//! records are in the file, and the snippet is read back from the file when shown.

use std::path::Path;

use anyhow::Result;
use tantivy::collector::{Count, TopDocs};
use tantivy::query::{BooleanQuery, Occur, Query, QueryParser, TermQuery};
use tantivy::schema::{
    Field, INDEXED, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing, TextOptions, Value,
};
use tantivy::tokenizer::{LowerCaser, NgramTokenizer, TextAnalyzer};
use tantivy::{Index, IndexReader, IndexWriter, ReloadPolicy, TantivyDocument, Term};

/// One event to index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FtsDoc {
    pub seq: u32,
    /// The reader's turn and step numbers (03 §8); `step` 0 for text outside a step.
    pub turn: u32,
    pub step: u32,
    /// "prompt", "text", "thinking", "call", "note".
    pub kind: &'static str,
    pub text: String,
    /// Where the event's record is, and a tool call's result record: (offset, len).
    pub record: (u64, u32),
    pub result: Option<(u64, u32)>,
}

/// A document that matched.
#[derive(Clone, Debug, PartialEq)]
pub struct FtsHit {
    pub path: String,
    pub seq: u32,
    pub turn: u32,
    pub step: u32,
    pub kind: String,
    pub record: (u64, u32),
    pub result: Option<(u64, u32)>,
    pub score: f32,
}

struct Fields {
    path: Field,
    seq: Field,
    turn: Field,
    step: Field,
    kind: Field,
    offset: Field,
    len: Field,
    r_offset: Field,
    r_len: Field,
    text: Field,
    code: Field,
}

pub struct Fts {
    index: Index,
    f: Fields,
    writer: Option<IndexWriter>,
    reader: IndexReader,
    tri: TextAnalyzer,
}

/// Text longer than this per event is cut before indexing: a megabyte of build log adds
/// little but makes the trigram field huge.
pub const MAX_TEXT: usize = 256 * 1024;

fn schema() -> (Schema, Fields) {
    let mut sb = Schema::builder();
    let words = TextOptions::default().set_indexing_options(
        TextFieldIndexing::default().set_tokenizer("jieba").set_index_option(IndexRecordOption::WithFreqsAndPositions),
    );
    let tri = TextOptions::default().set_indexing_options(
        TextFieldIndexing::default().set_tokenizer("tri").set_index_option(IndexRecordOption::Basic),
    );
    let f = Fields {
        path: sb.add_text_field("path", STRING | STORED),
        seq: sb.add_u64_field("seq", STORED),
        turn: sb.add_u64_field("turn", STORED),
        step: sb.add_u64_field("step", STORED),
        kind: sb.add_text_field("kind", STRING | STORED),
        offset: sb.add_u64_field("offset", STORED),
        len: sb.add_u64_field("len", STORED),
        r_offset: sb.add_u64_field("r_offset", STORED | INDEXED),
        r_len: sb.add_u64_field("r_len", STORED),
        text: sb.add_text_field("text", words),
        code: sb.add_text_field("code", tri),
    };
    (sb.build(), f)
}

fn trigrams() -> TextAnalyzer {
    TextAnalyzer::builder(NgramTokenizer::new(3, 3, false).expect("3..3 ngrams")).filter(LowerCaser).build()
}

impl Fts {
    /// Also says whether the index was made new (it was missing or of another shape).
    fn open(dir: &Path, write: bool) -> Result<(Fts, bool)> {
        std::fs::create_dir_all(dir)?;
        let (schema, f) = schema();
        let (index, fresh) = match Index::open_in_dir(dir) {
            Ok(i) if i.schema() == schema => (i, false),
            // Missing, or written with another schema: start again.
            _ if write => {
                for e in std::fs::read_dir(dir)?.flatten() {
                    let _ = std::fs::remove_file(e.path());
                }
                (Index::create_in_dir(dir, schema)?, true)
            }
            Ok(i) => (i, false),
            Err(e) => return Err(e.into()),
        };
        index.tokenizers().register("jieba", tantivy_jieba::JiebaTokenizer::new());
        index.tokenizers().register("tri", trigrams());
        let writer = if write { Some(index.writer(64 << 20)?) } else { None };
        let reader = index.reader_builder().reload_policy(ReloadPolicy::Manual).try_into()?;
        Ok((Fts { index, f, writer, reader, tri: trigrams() }, fresh))
    }

    /// Open for writing (the store's writer does this, under its lock). True when the index
    /// was made new: every file's documents have to be added again.
    pub fn open_writer(dir: &Path) -> Result<(Fts, bool)> {
        Fts::open(dir, true)
    }

    pub fn open_reader(dir: &Path) -> Result<Fts> {
        Ok(Fts::open(dir, false)?.0)
    }

    fn w(&mut self) -> Result<&mut IndexWriter> {
        self.writer.as_mut().ok_or_else(|| anyhow::anyhow!("the full-text index is open read-only"))
    }

    /// Make a file's documents these (all of its earlier ones are dropped).
    pub fn replace(&mut self, path: &str, docs: &[FtsDoc]) -> Result<()> {
        let f = &self.f;
        let (pf, seq, turn, step, kind, offset, len, r_offset, r_len, text, code) =
            (f.path, f.seq, f.turn, f.step, f.kind, f.offset, f.len, f.r_offset, f.r_len, f.text, f.code);
        let w = self.w()?;
        w.delete_term(Term::from_field_text(pf, path));
        for d in docs {
            let mut t = d.text.as_str();
            if t.len() > MAX_TEXT {
                let mut cut = MAX_TEXT;
                while !t.is_char_boundary(cut) {
                    cut -= 1;
                }
                t = &t[..cut];
            }
            let mut doc = TantivyDocument::default();
            doc.add_text(pf, path);
            doc.add_u64(seq, d.seq as u64);
            doc.add_u64(turn, d.turn as u64);
            doc.add_u64(step, d.step as u64);
            doc.add_text(kind, d.kind);
            doc.add_u64(offset, d.record.0);
            doc.add_u64(len, d.record.1 as u64);
            if let Some((o, l)) = d.result {
                doc.add_u64(r_offset, o);
                doc.add_u64(r_len, l as u64);
            }
            doc.add_text(text, t);
            doc.add_text(code, t);
            w.add_document(doc)?;
        }
        Ok(())
    }

    pub fn remove(&mut self, path: &str) -> Result<()> {
        let pf = self.f.path;
        self.w()?.delete_term(Term::from_field_text(pf, path));
        Ok(())
    }

    /// Write what was added and removed, and let searches see it.
    pub fn commit(&mut self) -> Result<()> {
        self.w()?.commit()?;
        self.reader.reload()?;
        Ok(())
    }

    /// Look at the index as committed now (a reader in another process).
    pub fn reload(&self) -> Result<()> {
        self.reader.reload()?;
        Ok(())
    }

    /// Documents of one file.
    pub fn count(&self, path: &str) -> Result<usize> {
        let q = TermQuery::new(Term::from_field_text(self.f.path, path), IndexRecordOption::Basic);
        Ok(self.reader.searcher().search(&q, &tantivy::collector::Count)?)
    }

    /// Events that match `query`: as words (jieba, a phrase when there are several), or as a
    /// substring of three characters or more (every trigram present). The best `limit`, best
    /// first, and how many matched in all.
    pub fn search(&self, query: &str, limit: usize) -> Result<(Vec<FtsHit>, usize)> {
        let q = query.trim();
        if q.is_empty() {
            return Ok((Vec::new(), 0));
        }
        let mut any: Vec<(Occur, Box<dyn Query>)> = Vec::new();
        let parser = QueryParser::for_index(&self.index, vec![self.f.text]);
        if let Ok(words) = parser.parse_query(&format!("\"{}\"", q.replace(['"', '\\'], " "))) {
            any.push((Occur::Should, words));
        }
        let mut tok = self.tri.clone();
        let mut stream = tok.token_stream(q);
        let mut all: Vec<(Occur, Box<dyn Query>)> = Vec::new();
        while let Some(t) = stream.next() {
            let term = Term::from_field_text(self.f.code, &t.text);
            all.push((Occur::Must, Box::new(TermQuery::new(term, IndexRecordOption::Basic))));
        }
        if !all.is_empty() {
            any.push((Occur::Should, Box::new(BooleanQuery::new(all))));
        }
        if any.is_empty() {
            return Ok((Vec::new(), 0));
        }
        let searcher = self.reader.searcher();
        let (top, total) =
            searcher.search(&BooleanQuery::new(any), &(TopDocs::with_limit(limit).order_by_score(), Count))?;
        let mut out = Vec::with_capacity(top.len());
        for (score, addr) in top {
            let d: TantivyDocument = searcher.doc(addr)?;
            let u = |f: Field| d.get_first(f).and_then(|v| v.as_u64()).unwrap_or(0);
            let s = |f: Field| d.get_first(f).and_then(|v| v.as_str()).unwrap_or_default().to_string();
            let result = d.get_first(self.f.r_offset).and_then(|v| v.as_u64()).map(|o| (o, u(self.f.r_len) as u32));
            out.push(FtsHit {
                path: s(self.f.path),
                seq: u(self.f.seq) as u32,
                turn: u(self.f.turn) as u32,
                step: u(self.f.step) as u32,
                kind: s(self.f.kind),
                record: (u(self.f.offset), u(self.f.len) as u32),
                result,
                score,
            });
        }
        Ok((out, total))
    }
}

impl Drop for Fts {
    /// Let the writer's merges finish: a writer opened next (the app's next index job, in this
    /// process) would otherwise find the index still locked, and files still being written.
    fn drop(&mut self) {
        if let Some(w) = self.writer.take() {
            let _ = w.wait_merging_threads();
        }
    }
}
