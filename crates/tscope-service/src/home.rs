//! What the home page shows. For now (05 M2-5) only the most recent sessions from the index;
//! M2-7 adds 接着看, 正在运行 and the week's cost.

use std::path::Path;

use anyhow::Result;

use crate::reader::clock;

/// Whether this is the first open: no index yet, or one with no files in it.
pub fn is_first_open(data: &Path) -> bool {
    match crate::index::open_store_reader(data) {
        Ok(s) => s.files().map_or(true, |f| f.is_empty()),
        Err(_) => true,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecentRow {
    pub path: String,
    pub title: String,
    /// "Claude Code", "Codex", "pi".
    pub harness: &'static str,
    /// The working folder's last part.
    pub project: String,
    /// "12-12 10:14", in the given offset.
    pub when: String,
    pub turns: u32,
    pub steps: u32,
    pub errors: u32,
}

/// The `limit` most recently active sessions in the index, newest first. Claude Code
/// subagents and Codex threads started by another (guardian reviews) are part of their
/// session, not rows of their own; a pi session forked from another is a session of its own.
pub fn recent(data: &Path, limit: usize, tz_offset_min: i32) -> Result<Vec<RecentRow>> {
    let store = crate::index::open_store_reader(data)?;
    let part_of_another =
        |t: &tscope_store::rows::TrajRow| t.agent_id.is_some() || (t.harness == "codex" && t.parent_traj_id.is_some());
    let mut rows: Vec<_> = store.all_trajectories()?.into_iter().filter(|t| !part_of_another(t)).collect();
    rows.sort_by_key(|t| std::cmp::Reverse(t.ended.or(t.started).unwrap_or(0)));
    rows.truncate(limit);
    Ok(rows
        .into_iter()
        .map(|t| {
            let harness = match t.harness.as_str() {
                "claude_code" => "Claude Code",
                "codex" => "Codex",
                "pi" => "pi",
                _ => "其他",
            };
            let project = t
                .cwd
                .as_deref()
                .and_then(|c| Path::new(c).file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let when = t.ended.or(t.started).map(|ts| date_time(ts, tz_offset_min)).unwrap_or_default();
            let title = t.title.clone().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "（没有标题）".to_string());
            RecentRow {
                path: t.path,
                title,
                harness,
                project,
                when,
                turns: t.n_turns,
                steps: t.n_tool_calls,
                errors: t.n_tool_errors,
            }
        })
        .collect())
}

/// "12-12 10:14".
pub fn date_time(ts: i64, tz_offset_min: i32) -> String {
    let secs = ts.div_euclid(1000) + tz_offset_min as i64 * 60;
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{month:02}-{day:02} {}", clock(ts, tz_offset_min))
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates() {
        // 2026-12-12T10:14:00Z
        assert_eq!(super::date_time(1_797_070_440_000, 0), "12-12 10:14");
        assert_eq!(super::date_time(1_797_070_440_000, 14 * 60), "12-13 00:14");
        assert_eq!(super::date_time(0, 0), "01-01 00:00");
    }
}
