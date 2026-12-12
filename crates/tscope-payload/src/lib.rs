//! Payload layer. The 14 modules under `src/sjv/` are copied from semantic-json-viewer
//! (sonald/llm-tools@15389d8); every change to them is listed in `UPSTREAM.md`.
//! They are declared at the crate root (via `#[path]`) so their `crate::json` style
//! imports keep working unchanged.

#![allow(clippy::all, dead_code)]

#[rustfmt::skip]
#[path = "sjv/conversation.rs"]
pub mod conversation;
#[rustfmt::skip]
#[path = "sjv/document_session.rs"]
pub mod document_session;
#[rustfmt::skip]
#[path = "sjv/event_hint.rs"]
pub mod event_hint;
#[rustfmt::skip]
#[path = "sjv/file_route.rs"]
pub mod file_route;
#[rustfmt::skip]
#[path = "sjv/file_source.rs"]
pub mod file_source;
#[rustfmt::skip]
#[path = "sjv/html_sanitizer.rs"]
pub mod html_sanitizer;
#[rustfmt::skip]
#[path = "sjv/json.rs"]
pub mod json;
#[rustfmt::skip]
#[path = "sjv/jsonl_entry.rs"]
pub mod jsonl_entry;
#[rustfmt::skip]
#[path = "sjv/jsonl_index.rs"]
pub mod jsonl_index;
#[rustfmt::skip]
#[path = "sjv/jsonl_session.rs"]
pub mod jsonl_session;
#[rustfmt::skip]
#[path = "sjv/navigation_search.rs"]
pub mod navigation_search;
#[rustfmt::skip]
#[path = "sjv/search.rs"]
pub mod search;
#[rustfmt::skip]
#[path = "sjv/semantic_detection.rs"]
pub mod semantic_detection;
#[rustfmt::skip]
#[path = "sjv/tree.rs"]
pub mod tree;

pub mod record;

/// Test-only stand-in for the one IPC DTO (`ipc.rs` is not copied: it depends on Tauri).
#[cfg(test)]
pub mod ipc {
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct HtmlPreviewDto {
        pub html: Option<String>,
        pub reason: Option<String>,
    }
}
