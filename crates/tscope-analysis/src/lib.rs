//! Analysis over trajectories (02 §6.2): rule detectors (05 M5-2), alignment (M5-3), the LLM
//! module (M5-5) and the judge column (M5-7). Nothing here reads trajectory files: callers hand in the texts a rule needs.
//! The LLM module keeps its answers in a sidecar file it is given.

pub mod align;
pub mod detect;
pub mod judge;
pub mod llm;
pub mod redact;
