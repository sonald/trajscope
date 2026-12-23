//! A session as a small strip in a list (design/v4 B2): worked out when the file is indexed
//! ([`tscope_store::track`]) and kept on its row; read back here.

use tscope_store::rows::TrajRow;
pub use tscope_store::track::{AWAY_AFTER, Track, TrackTurn, of};

/// The strip kept on a trajectory's row.
pub fn of_row(t: &TrajRow) -> Track {
    Track::decode(t.track.as_deref())
}

/// A track as JSON for the terminal: turns as [a, b, model, tool, sub, after_away].
pub fn json(t: &Track) -> serde_json::Value {
    serde_json::json!({
        "ms": t.ms,
        "turns": t.turns.iter().map(|x| serde_json::json!([x.a, x.b, x.model, x.tool, x.sub, x.after_away])).collect::<Vec<_>>(),
        "fails": t.fails,
    })
}
