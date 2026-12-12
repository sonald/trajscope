//! Spike: semantic-json-viewer core modules compiled without Tauri.
pub mod conversation;
pub mod document_session;
pub mod event_hint;
pub mod file_route;
pub mod file_source;
pub mod html_sanitizer;
pub mod json;
pub mod jsonl_entry;
pub mod jsonl_index;
pub mod jsonl_session;
pub mod navigation_search;
pub mod search;
pub mod semantic_detection;
pub mod tree;

/// Test-only stand-in for the one IPC DTO used by an html_sanitizer test.
#[cfg(test)]
pub mod ipc {
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct HtmlPreviewDto {
        pub html: Option<String>,
        pub reason: Option<String>,
    }
}
