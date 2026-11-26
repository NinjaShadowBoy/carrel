//! Shared UTC timestamp and civil date utilities powered by `time`.

use std::time::{SystemTime, UNIX_EPOCH};
use time::{
    Date, Duration, Month, OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339,
};

const UNIX_EPOCH_DAY: i64 = 0;

fn unix_epoch_date() -> Date {
    Date::from_calendar_date(1970, Month::January, 1).expect("1970-01-01 is valid")
}

pub fn now_utc() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

/// Exact 20-byte UTC RFC 3339 timestamp (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn format_utc_datetime(dt: OffsetDateTime) -> String {
    let utc = dt.to_offset(UtcOffset::UTC);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        utc.year(),
        u8::from(utc.month()),
        utc.day(),
        utc.hour(),
        utc.minute(),
        utc.second()
    )
}

pub fn now_iso() -> String {
    format_utc_datetime(now_utc())
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `(YYYY-MM-DDTHH:MM:SSZ, YYYYMMDD, HHMM)` from a single UTC clock read.
pub fn now_compact_parts() -> (String, String, String) {
    let utc = now_utc();
    let iso = format_utc_datetime(utc);
    let date = format!(
        "{:04}{:02}{:02}",
        utc.year(),
        u8::from(utc.month()),
        utc.day()
    );
    let time = format!("{:02}{:02}", utc.hour(), utc.minute());
    (iso, date, time)
}

pub fn format_utc_secs(secs: i64) -> String {
    OffsetDateTime::from_unix_timestamp(secs)
        .map(format_utc_datetime)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_owned())
}

pub fn format_utc_ms(ms: u64) -> String {
    let secs = i64::try_from(ms / 1000).unwrap_or(i64::MAX);
    format_utc_secs(secs)
}

pub fn format_system_time_iso(t: SystemTime) -> String {
    let secs = match t.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_secs()).unwrap_or(i64::MAX),
        Err(e) => -(i64::try_from(e.duration().as_secs()).unwrap_or(i64::MAX)),
    };
    format_utc_secs(secs)
}

fn has_strict_rfc3339_shape(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
    {
        return false;
    }
    let digits = |start: usize, len: usize| {
        b.get(start..start + len)
            .is_some_and(|slice| slice.iter().all(u8::is_ascii_digit))
    };
    if !(digits(0, 4)
        && digits(5, 2)
        && digits(8, 2)
        && digits(11, 2)
        && digits(14, 2)
        && digits(17, 2))
    {
        return false;
    }
    let mut rest = &s[19..];
    if let Some(frac) = rest.strip_prefix('.') {
        let n = frac.bytes().take_while(u8::is_ascii_digit).count();
        if n == 0 {
            return false;
        }
        rest = &frac[n..];
    }
    if rest == "Z" {
        return true;
    }
    let z = rest.as_bytes();
    rest.len() == 6
        && matches!(z[0], b'+' | b'-')
        && z[3] == b':'
        && z[1..3].iter().all(u8::is_ascii_digit)
        && z[4..6].iter().all(u8::is_ascii_digit)
}

/// Strictly parses RFC 3339 timestamps (uppercase `T`, optional fraction, `Z` or `±HH:MM`).
pub fn parse_rfc3339(s: &str) -> Option<OffsetDateTime> {
    if !has_strict_rfc3339_shape(s) {
        return None;
    }
    OffsetDateTime::parse(s, &Rfc3339).ok()
}

pub fn is_valid_rfc3339_strict(s: &str) -> bool {
    parse_rfc3339(s).is_some()
}

pub fn parse_rfc3339_secs(s: &str) -> Option<i64> {
    parse_rfc3339(s).map(|dt| dt.unix_timestamp())
}

pub fn parse_rfc3339_ms(s: &str) -> Option<i64> {
    parse_rfc3339(s).map(|dt| dt.unix_timestamp() * 1000 + i64::from(dt.millisecond()))
}

pub fn parse_rfc3339_u64_ms(s: &str) -> Option<u64> {
    let dt = parse_rfc3339(s)?;
    if dt.year() < 1970 {
        return None;
    }
    let secs = u64::try_from(dt.unix_timestamp()).ok()?;
    Some(
        secs.saturating_mul(1000)
            .saturating_add(u64::from(dt.millisecond())),
    )
}

/// Strictly parses a 10-char `YYYY-MM-DD` calendar date.
pub fn parse_date(s: &str) -> Option<Date> {
    let b = s.as_bytes();
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || b.iter()
            .enumerate()
            .any(|(i, byte)| i != 4 && i != 7 && !byte.is_ascii_digit())
    {
        return None;
    }
    let year: i32 = s[0..4].parse().ok()?;
    let month: u8 = s[5..7].parse().ok()?;
    let day: u8 = s[8..10].parse().ok()?;
    Date::from_calendar_date(year, Month::try_from(month).ok()?, day).ok()
}

pub fn format_date(d: Date) -> String {
    format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day())
}

pub fn today_date() -> String {
    format_date(now_utc().date())
}

pub fn days_from_date(d: Date) -> i64 {
    UNIX_EPOCH_DAY + (d - unix_epoch_date()).whole_days()
}

pub fn date_from_days(days: i64) -> Option<Date> {
    unix_epoch_date().checked_add(Duration::days(days))
}

pub fn monday_of_week(d: Date) -> Date {
    d - Duration::days(i64::from(d.weekday().number_days_from_monday()))
}
