//! Analysis over trajectories (02 §6.2): rule detectors (05 M5-2), alignment (M5-3), the LLM
//! module (M5-5). Nothing here reads files: callers hand in the texts a rule needs.

pub mod align;
pub mod detect;
