//! P0-4: tantivy + jieba on Claude Code sessions. Prints only sizes, times and hit counts.
//!
//!   cargo run --release -- <projects root> [query ...]
//!
//! Two fields: `text` (jieba, for Chinese and words) and `code` (lower-cased trigrams, for
//! substrings of identifiers and paths such as `parse_dur`). The index goes to a temp dir.

use std::path::PathBuf;
use std::time::Instant;

use tantivy::collector::Count;
use tantivy::query::{BooleanQuery, Occur, Query, QueryParser, TermQuery};
use tantivy::schema::{IndexRecordOption, Schema, TextFieldIndexing, TextOptions};
use tantivy::tokenizer::{LowerCaser, NgramTokenizer, TextAnalyzer};
use tantivy::{doc, Index, Term};
use tscope_model::EventKind;

fn dir_size(p: &std::path::Path) -> u64 {
    std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.metadata().map_or(0, |m| m.len())).sum()
}

fn main() -> tantivy::Result<()> {
    let mut args = std::env::args().skip(1);
    let root = PathBuf::from(args.next().expect("usage: fts-check <root> [query ...]"));
    let mut queries: Vec<String> = args.collect();
    if queries.is_empty() {
        queries = vec!["parse_dur".into(), "分段".into(), "cargo test".into()];
    }

    let mut sb = Schema::builder();
    let text_opts = TextOptions::default().set_indexing_options(
        TextFieldIndexing::default().set_tokenizer("jieba").set_index_option(IndexRecordOption::WithFreqsAndPositions),
    );
    let code_opts = TextOptions::default()
        .set_indexing_options(TextFieldIndexing::default().set_tokenizer("tri").set_index_option(IndexRecordOption::Basic));
    let text = sb.add_text_field("text", text_opts);
    let code = sb.add_text_field("code", code_opts);
    let schema = sb.build();

    let dir = tempfile::tempdir()?;
    let index = Index::create_in_dir(dir.path(), schema)?;
    index.tokenizers().register("jieba", tantivy_jieba::JiebaTokenizer::new());
    let tri = TextAnalyzer::builder(NgramTokenizer::new(3, 3, false).unwrap()).filter(LowerCaser).build();
    index.tokenizers().register("tri", tri.clone());

    let t0 = Instant::now();
    let mut writer = index.writer(256 << 20)?;
    let (mut docs, mut bytes, mut files) = (0u64, 0u64, 0u64);
    let mut add = |w: &mut tantivy::IndexWriter, prose: &str, code_s: &str| -> tantivy::Result<()> {
        if prose.is_empty() && code_s.is_empty() {
            return Ok(());
        }
        bytes += (prose.len() + code_s.len()) as u64;
        docs += 1;
        w.add_document(doc!(text => format!("{prose}\n{code_s}"), code => code_s.to_string()))?;
        Ok(())
    };
    for f in tscope_adapters::claude_code::discover(&root) {
        let Ok(t) = tscope_adapters::claude_code::read_session(&f) else { continue };
        files += 1;
        let mut all = vec![&t];
        all.extend(t.subagents.iter().map(|s| &s.trajectory));
        for tr in all {
            for e in &tr.events {
                match &e.kind {
                    EventKind::Prompt { text: s, .. } | EventKind::AgentText { text: s } => add(&mut writer, s, "")?,
                    EventKind::ToolCall(c) => {
                        let mut parts: Vec<&str> = Vec::new();
                        for s in [&c.command, &c.path, &c.pattern, &c.description].into_iter().flatten() {
                            parts.push(s);
                        }
                        if let Some(r) = &c.result {
                            parts.push(&r.head);
                            parts.push(&r.tail);
                        }
                        add(&mut writer, "", &parts.join("\n"))?;
                    }
                    _ => {}
                }
            }
        }
    }
    writer.commit()?;
    let build = t0.elapsed();
    let reader = index.reader()?;
    let searcher = reader.searcher();
    println!(
        "文件 {files}，文档 {docs}，正文 {:.1} MB，建索引 {:.2} 秒，索引 {:.1} MB",
        bytes as f64 / 1e6,
        build.as_secs_f64(),
        dir_size(dir.path()) as f64 / 1e6
    );

    let parser = QueryParser::for_index(&index, vec![text]);
    for q in &queries {
        // Words: jieba over `text`.
        let t1 = Instant::now();
        let words = parser.parse_query(&format!("\"{}\"", q.replace('"', "")))?;
        let n_words = searcher.search(&words, &Count)?;
        let d1 = t1.elapsed();
        // Substring: every trigram of the query must occur in `code`.
        let t2 = Instant::now();
        let mut tok = tri.clone();
        let mut stream = tok.token_stream(q);
        let mut terms: Vec<(Occur, Box<dyn Query>)> = Vec::new();
        while let Some(tk) = stream.next() {
            let term = Term::from_field_text(code, &tk.text);
            terms.push((Occur::Must, Box::new(TermQuery::new(term, IndexRecordOption::Basic))));
        }
        let n_sub = if terms.is_empty() { 0 } else { searcher.search(&BooleanQuery::new(terms), &Count)? };
        let d2 = t2.elapsed();
        println!(
            "查询 {:?}：分词命中 {n_words}（{:.2} ms），子串命中 {n_sub}（{:.2} ms）",
            q,
            d1.as_secs_f64() * 1e3,
            d2.as_secs_f64() * 1e3
        );
    }
    Ok(())
}
