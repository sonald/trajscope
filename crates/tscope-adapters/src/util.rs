use tscope_model::Millis;

/// Parse an RFC 3339 timestamp such as `2026-12-12T06:35:43.123Z` or `…+08:00` into
/// milliseconds since the epoch. Returns `None` for anything else.
pub fn parse_iso_millis(s: &str) -> Option<Millis> {
    let b = s.as_bytes();
    if b.len() < 19
        || b[4] != b'-'
        || b[7] != b'-'
        || (b[10] != b'T' && b[10] != b' ')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let num = |r: std::ops::Range<usize>| -> Option<i64> { s.get(r)?.parse().ok() };
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, se) = (num(11..13)?, num(14..16)?, num(17..19)?);
    let mut i = 19;
    let mut ms = 0i64;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        let frac = &s[start..i];
        let digits: String = frac.chars().chain("000".chars()).take(3).collect();
        ms = digits.parse().ok()?;
    }
    let offset_min = match b.get(i) {
        None | Some(b'Z') | Some(b'z') => 0,
        Some(b'+') | Some(b'-') => {
            let sign = if b[i] == b'-' { -1 } else { 1 };
            let oh = num(i + 1..i + 3)?;
            let om = num(i + 4..i + 6).or_else(|| num(i + 3..i + 5))?;
            sign * (oh * 60 + om)
        }
        _ => return None,
    };
    let days = days_from_civil(y, mo, d);
    Some(((days * 86_400 + h * 3600 + mi * 60 + se - offset_min * 60) * 1000) + ms)
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// First `n` lines of `s`, each line and the whole cut to `max_chars` characters.
pub fn head_lines(s: &str, n: usize, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, line) in s.lines().take(n).enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(line);
    }
    cut_chars(&out, max_chars)
}

/// Last `n` lines of `s`, cut to `max_chars` characters from the end.
pub fn tail_lines(s: &str, n: usize, max_chars: usize) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let from = lines.len().saturating_sub(n);
    let joined = lines[from..].join("\n");
    let count = joined.chars().count();
    if count <= max_chars { joined } else { joined.chars().skip(count - max_chars).collect() }
}

pub fn cut_chars(s: &str, max_chars: usize) -> String {
    match s.char_indices().nth(max_chars) {
        Some((i, _)) => s[..i].to_string(),
        None => s.to_string(),
    }
}

/// Lines added and removed when `old` is replaced by `new`: lines the two share at the start
/// and the end are kept, not counted (the same rule as the 改动 page's hunks).
pub fn replaced_counts(old: &str, new: &str) -> (u32, u32) {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
    ((b.len() - head - tail) as u32, (a.len() - head - tail) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_utc_and_offsets() {
        assert_eq!(parse_iso_millis("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso_millis("1970-01-01T00:00:01.5Z"), Some(1500));
        assert_eq!(parse_iso_millis("2026-12-12T06:35:43.123Z"), Some(1_797_057_343_123));
        assert_eq!(parse_iso_millis("2026-12-12T14:35:43.123+08:00"), Some(1_797_057_343_123));
        assert_eq!(parse_iso_millis("not a time"), None);
    }

    #[test]
    fn head_and_tail() {
        let s = "a\nb\nc\nd";
        assert_eq!(head_lines(s, 2, 100), "a\nb");
        assert_eq!(tail_lines(s, 2, 100), "c\nd");
        assert_eq!(cut_chars("中文字符", 2), "中文");
    }
}
