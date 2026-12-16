//! Adapters: read one source into a [`tscope_model::Trajectory`]. Source files are only read.

pub mod claude_code;
pub mod codex;
pub mod dataset;
pub mod generic;
pub mod hf;
pub mod pi;
mod util;

pub use util::parse_iso_millis;
