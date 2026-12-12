//! Adapters: read one source into a [`tscope_model::Trajectory`]. Source files are only read.

pub mod claude_code;
pub mod codex;
mod util;

pub use util::parse_iso_millis;
