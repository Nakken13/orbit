//! Times of the transcripts, and the days they fall on for the user.

use std::ptr::null;

use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

const DAY: u64 = 86_400_000;
/// Days from 0000-03-01 to 1970-01-01.
const EPOCH: u64 = 719_468;

/// Milliseconds since 1970 of `2026-01-01T00:00:00.000Z`, the only form that Claude Code writes.
pub fn parse(text: &str) -> Option<u64> {
    let (date, time) = text.strip_suffix('Z')?.split_once('T')?;
    let (time, fraction) = time.split_once('.').unwrap_or((time, "0"));
    let number = |text: &str| -> Option<u64> {
        text.bytes().all(|b| b.is_ascii_digit()).then(|| text.parse().ok()).flatten()
    };
    let three = |text: &str, by: char| -> Option<[u64; 3]> {
        let mut parts = text.split(by).map(number);
        let all = [parts.next()??, parts.next()??, parts.next()??];
        parts.next().is_none().then_some(all)
    };
    let [year, month, day] = three(date, '-')?;
    let [hour, minute, second] = three(time, ':')?;
    // Of a longer fraction, the first three digits.
    let ms = number(fraction).and_then(|_| number(&format!("{fraction:0<3}")[..3]))?;
    let valid = (1970..=9999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour < 24
        && minute < 60
        && second <= 60;
    if !valid {
        return None;
    }
    Some((((days(year, month, day)? * 24 + hour) * 60 + minute) * 60 + second) * 1000 + ms)
}

/// Days since 1970 of a date that exists.
fn days(year: u64, month: u64, day: u64) -> Option<u64> {
    // Years start in March here, which puts the leap day at the end of one.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = year * 365 + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day - 1;
    days.checked_sub(EPOCH)
}

/// Days since 1970 in the time zone of Windows, with the summer time of that date.
pub fn local_day(ms: u64) -> u32 {
    let day = local(ms).and_then(|t| days(t.wYear.into(), t.wMonth.into(), t.wDay.into()));
    day.unwrap_or(ms / DAY) as u32
}

/// `2026-01-01 14:05` in the time zone of Windows.
pub fn local_minute(ms: u64) -> Option<String> {
    let t = local(ms)?;
    Some(format!("{:04}-{:02}-{:02} {:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute))
}

fn local(ms: u64) -> Option<SYSTEMTIME> {
    let ticks = ms.saturating_mul(10_000).saturating_add(116_444_736_000_000_000);
    let time = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut universal = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    // SAFETY: every pointer is to a live structure, and none means the time zone in use.
    let known = unsafe {
        FileTimeToSystemTime(&time, &mut universal) != 0
            && SystemTimeToTzSpecificLocalTime(null(), &universal, &mut local) != 0
    };
    known.then_some(local)
}

/// `2026-01-01`, from days since 1970.
pub fn name(day: u32) -> String {
    let days = u64::from(day) + EPOCH;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (year, month) = (era * 400 + year + month / 10, if month < 10 { month + 3 } else { month - 9 });
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_to_the_millisecond() {
        for (text, ms) in [
            ("1970-01-01T00:00:00.000Z", 0),
            ("2000-02-29T12:00:00.5Z", 951_825_600_500),
            ("2026-01-01T00:00:01Z", 1_767_225_601_000),
            ("2026-12-30T17:27:53.1239Z", 1_798_651_673_123),
        ] {
            assert_eq!(parse(text), Some(ms), "{text}");
        }
    }

    #[test]
    fn anything_else_is_not_a_time() {
        for text in [
            "",
            "yesterday",
            "2026-01-01",
            "2026-01-01T00:00:00+02:00",
            "2026-13-01T00:00:00Z",
            "2026-01-32T00:00:00Z",
            "2026-01-01T24:00:00Z",
            "2026-01-01T00:00:00:00Z",
            "2026-+1-01T00:00:00Z",
            "2026-01-01T00:00:00.\u{e9}Z",
            "99999-01-01T00:00:00Z",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    #[test]
    fn days_have_the_name_of_their_date() {
        for (day, date) in
            [(0, "1970-01-01"), (11_016, "2000-02-29"), (11_017, "2000-03-01"), (20_454, "2026-01-01")]
        {
            assert_eq!(name(day), date);
        }
    }

    #[test]
    fn a_local_day_is_at_most_one_day_from_the_universal_one() {
        for ms in [0, 951_825_600_500, 1_798_651_673_123] {
            assert!(u64::from(local_day(ms)).abs_diff(ms / DAY) <= 1);
        }
        // Whatever the time zone, a day later is the next day, except around a change of summer time.
        let noon = 1_798_632_000_000;
        assert_eq!(local_day(noon + DAY), local_day(noon) + 1);
    }
}
