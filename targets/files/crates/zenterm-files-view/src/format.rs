//! Pure text formatting for the table: sizes, relative timestamps, truncation.
//! All numbers are rendered with `tabular-nums` by the view, so widths never jitter.

/// Human file size: `512 B`, `1.2 KB`, `34 KB`, `5.0 MB` (1024 based, one decimal under 10).
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut v = bytes as f64 / 1024.0;
    let mut unit = 0;
    while v >= 1024.0 && unit + 1 < UNITS.len() {
        v /= 1024.0;
        unit += 1;
    }
    if v < 10.0 {
        format!("{v:.1} {}", UNITS[unit])
    } else {
        format!("{:.0} {}", v.round(), UNITS[unit])
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `(year, month 1–12, day)` of a day count since 1970-01-01 (proleptic Gregorian).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// Relative timestamp of `modified_ms` as seen at `now_ms` (both Unix epoch ms, UTC):
/// `just now`, `5 min ago`, `3 h ago`, `yesterday`, `4 days ago`, `Mar 4`, `Mar 4, 2023`.
/// Future times (clock skew) read `just now`.
pub fn relative_time(modified_ms: Option<i64>, now_ms: i64) -> String {
    let Some(t) = modified_ms else {
        return "—".into();
    };
    let secs = (now_ms - t) / 1000;
    const MIN: i64 = 60;
    const HOUR: i64 = 60 * MIN;
    const DAY: i64 = 24 * HOUR;
    match secs {
        s if s < MIN => "just now".into(),
        s if s < HOUR => format!("{} min ago", s / MIN),
        s if s < DAY => format!("{} h ago", s / HOUR),
        s if s < 2 * DAY => "yesterday".into(),
        s if s < 7 * DAY => format!("{} days ago", s / DAY),
        _ => {
            let (y, m, d) = civil_from_days(t.div_euclid(86_400_000));
            let (now_y, _, _) = civil_from_days(now_ms.div_euclid(86_400_000));
            let mon = MONTHS[(m - 1) as usize];
            if y == now_y {
                format!("{mon} {d}")
            } else {
                format!("{mon} {d}, {y}")
            }
        }
    }
}

/// Truncate to `max` characters with a trailing `…`.
pub fn truncate_tail(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Thousands-separated count (`50,000`).
pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1024), "1.0 KB");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(34 * 1024 + 100), "34 KB");
        assert_eq!(human_size(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(human_size(3 * 1024 * 1024 * 1024), "3.0 GB");
    }

    #[test]
    fn relative_times() {
        let now = 1_764_000_000_000; // 2025-11-24
        assert_eq!(relative_time(None, now), "—");
        assert_eq!(relative_time(Some(now + 5_000), now), "just now");
        assert_eq!(relative_time(Some(now - 30_000), now), "just now");
        assert_eq!(relative_time(Some(now - 5 * 60_000), now), "5 min ago");
        assert_eq!(relative_time(Some(now - 3 * 3_600_000), now), "3 h ago");
        assert_eq!(relative_time(Some(now - 30 * 3_600_000), now), "yesterday");
        assert_eq!(relative_time(Some(now - 4 * 86_400_000), now), "4 days ago");
        assert_eq!(relative_time(Some(now - 40 * 86_400_000), now), "Oct 15");
        assert_eq!(relative_time(Some(0), now), "Jan 1, 1970");
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
    }

    #[test]
    fn text_helpers() {
        assert_eq!(truncate_tail("term-1", 16), "term-1");
        assert_eq!(truncate_tail("a-very-long-terminal-name", 16), "a-very-long-ter…");
        assert_eq!(thousands(50_000), "50,000");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }
}
