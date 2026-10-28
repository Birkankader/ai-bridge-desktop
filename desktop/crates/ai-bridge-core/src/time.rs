//! Dates without a date library: ISO-8601 in and out, the way JavaScript's `Date` does it.
//!
//! `new Date(ms).toISOString()` and `new Date(isoString).getTime()` are what the Node backend used
//! for the project list and the legacy import marker. Only the shapes Claude writes are parsed
//! (`YYYY-MM-DDTHH:MM:SS[.fff](Z|+HH:MM|-HH:MM)`, or a bare date).

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's `days_from_civil`).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `(year, month, day)` for days since 1970-01-01 (`civil_from_days`).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// `new Date(ms).toISOString()`
pub fn iso_from_millis(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let rem = ms.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3_600_000,
        rem % 3_600_000 / 60_000,
        rem % 60_000 / 1_000,
        rem % 1_000
    )
}

/// `Date.now()` as milliseconds since the epoch.
pub fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// `new Date().toISOString()`
pub fn iso_now() -> String {
    iso_from_millis(now_millis())
}

fn digits(text: &str, from: usize, len: usize) -> Option<i64> {
    let part = text.get(from..from + len)?;
    if !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    part.parse().ok()
}

/// `new Date(text).getTime()` for ISO-8601 text; `None` where JavaScript would give `NaN`.
pub fn millis_from_iso(text: &str) -> Option<i64> {
    let text = text.trim();
    let year = digits(text, 0, 4)?;
    if text.get(4..5)? != "-" {
        return None;
    }
    let month = digits(text, 5, 2)?;
    if text.get(7..8)? != "-" {
        return None;
    }
    let day = digits(text, 8, 2)?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let mut ms = days_from_civil(year, month, day) * 86_400_000;
    let rest = &text[10..];
    if rest.is_empty() {
        return Some(ms); // a bare date is UTC midnight
    }
    let rest = rest.strip_prefix('T').or_else(|| rest.strip_prefix(' '))?;
    let hour = digits(rest, 0, 2)?;
    if rest.get(2..3)? != ":" {
        return None;
    }
    let minute = digits(rest, 3, 2)?;
    if hour > 24 || minute > 59 {
        return None;
    }
    ms += hour * 3_600_000 + minute * 60_000;
    let mut tail = &rest[5..];
    if let Some(after_colon) = tail.strip_prefix(':') {
        let second = digits(after_colon, 0, 2)?;
        if second > 59 {
            return None;
        }
        ms += second * 1_000;
        tail = &after_colon[2..];
        if let Some(fraction) = tail.strip_prefix('.') {
            let len = fraction.bytes().take_while(u8::is_ascii_digit).count();
            if len == 0 {
                return None;
            }
            let mut padded = fraction[..len].chars().take(3).collect::<String>();
            while padded.len() < 3 {
                padded.push('0');
            }
            ms += padded.parse::<i64>().ok()?;
            tail = &fraction[len..];
        }
    }
    match tail {
        "" | "Z" | "z" => Some(ms),
        zone => {
            let sign = match zone.as_bytes().first()? {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let hours = digits(zone, 1, 2)?;
            let minutes = match zone.get(3..4) {
                Some(":") => digits(zone, 4, 2)?,
                Some(_) => digits(zone, 3, 2)?,
                None => 0,
            };
            Some(ms - sign * (hours * 3_600_000 + minutes * 60_000))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_like_to_iso_string() {
        assert_eq!(iso_from_millis(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            iso_from_millis(1_700_000_000_000),
            "2023-11-14T22:13:20.000Z"
        );
        assert_eq!(
            iso_from_millis(1_709_164_800_123),
            "2024-02-29T00:00:00.123Z"
        );
        assert_eq!(iso_from_millis(-1), "1969-12-31T23:59:59.999Z");
    }

    #[test]
    fn parses_what_claude_writes() {
        assert_eq!(
            millis_from_iso("2023-11-14T22:13:20.000Z"),
            Some(1_700_000_000_000)
        );
        assert_eq!(
            millis_from_iso("2023-11-14T22:13:20Z"),
            Some(1_700_000_000_000)
        );
        assert_eq!(
            millis_from_iso("2024-02-29T00:00:00.123Z"),
            Some(1_709_164_800_123)
        );
        assert_eq!(millis_from_iso("2023-11-14"), Some(1_699_920_000_000));
    }

    #[test]
    fn a_zone_offset_shifts_to_utc() {
        assert_eq!(
            millis_from_iso("2023-11-15T00:13:20+02:00"),
            millis_from_iso("2023-11-14T22:13:20Z")
        );
        assert_eq!(
            millis_from_iso("2023-11-14T17:13:20-0500"),
            millis_from_iso("2023-11-14T22:13:20Z")
        );
    }

    #[test]
    fn rejects_what_javascript_would_call_invalid() {
        for bad in [
            "",
            "yesterday",
            "2023-13-01",
            "2023-11-14T25:00:00Z",
            "2023/11/14",
        ] {
            assert_eq!(millis_from_iso(bad), None, "{bad}");
        }
        // Hours and minutes alone are valid in JavaScript (local time); here they are UTC.
        assert!(millis_from_iso("2023-11-14T22:13").is_some());
    }

    #[test]
    fn round_trips() {
        for ms in [0, 1, 999, 86_400_000, 1_700_000_000_123, 4_102_444_800_000] {
            assert_eq!(millis_from_iso(&iso_from_millis(ms)), Some(ms));
        }
    }
}
