//! The loosest formats, tried after every other parser fails.
//!
//! Ported from the `dateparser` crate (0.3.1), which depends on chrono. Like dateparser,
//! an input without a zone is read in the given timezone, and an input missing its date,
//! time or year takes the missing part from `now` in that zone.

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::fmt::{rfc2822, strtime};
use jiff::tz::{Offset, TimeZone};

// Month-first formats come before year-first ones: "4/8/14" is April 8, 2014, not
// August 14 of the year 4. `%b` matches abbreviated month names and `%B` full ones.
const DATE_FORMATS: [&str; 20] = [
    "%m/%d/%y",     // 4/8/14
    "%m/%d/%Y",     // 04/08/2014
    "%m-%d-%y",     // 8-1-71
    "%m-%d-%Y",     // 3-31-2014
    "%m.%d.%y",     // 08.21.71
    "%m.%d.%Y",     // 03.31.2014
    "%b %d %y",     // oct 7, 70
    "%B %d %y",     // October 7, 70
    "%b %d %Y",     // May 25, 2021
    "%B %d %Y",     // October 7, 1970
    "%d %b %y",     // 7 oct 70
    "%d %B %y",     // 7 October 70
    "%d %b %Y",     // 12 Feb 2006
    "%d %B %Y",     // 03 February 2013
    "%Y-%m-%d",     // 2021-02-21
    "%Y-%b-%d",     // 2021-Feb-21
    "%Y-%B-%d",     // 2021-February-21
    "%Y/%m/%d",     // 2014/03/31
    "%Y.%m.%d",     // 2014.03.30
    "%Y年%m月%d日", // 2014年04月08日
];

const TIME_FORMATS: [&str; 4] = [
    "%H:%M:%S%.f",    // 10:11:59.3186369
    "%H:%M",          // 22:05
    "%I:%M:%S%.f %p", // 01:00:01 PM
    "%I:%M %p",       // 10:09am
];

// Date-time formats other than a date format, a space and a time format.
const OTHER_DATETIME_FORMATS: [&str; 2] = [
    "%Y年%m月%d日%H时%M分%S秒", // 2014年04月08日11时25分18秒
    "%y%m%d %H:%M:%S",          // 171113 14:14:20 (MySQL log)
];

// Month and day with a time, but no year: May 27 02:45:27
const MONTH_DAYS: [&str; 2] = ["%b %d", "%B %d"];

pub fn parse(input: &str, tz: &TimeZone, now: Timestamp) -> Option<Timestamp> {
    rfc2822::parse(input)
        .ok()
        .map(|zoned| zoned.timestamp())
        .or_else(|| parse_in(input, tz, now))
        .or_else(|| parse_with_zone_suffix(input, now))
}

// Parses an input with no zone of its own as a civil date-time in `tz`.
fn parse_in(input: &str, tz: &TimeZone, now: Timestamp) -> Option<Timestamp> {
    let civil = parse_civil(&normalize(input), &now.to_zoned_datetime(tz.clone()))?;
    crate::civil_to_timestamp(tz, civil)
}

// Parses an input that ends with a zone abbreviation or offset, such as
// "2017-11-25 13:31 PST", "2019-11-29 08:08-08" or "2020-07-20+08:00".
fn parse_with_zone_suffix(input: &str, now: Timestamp) -> Option<Timestamp> {
    // Longest suffix first, so "+00:00" is taken whole rather than as "-00".
    input
        .char_indices()
        .map(|(i, _)| i)
        .filter(|&i| (3..=6).contains(&(input.len() - i)))
        .find_map(|i| {
            let offset = parse_zone(&input[i..])?;
            let rest = input[..i].trim_end();
            if rest.is_empty() {
                return None;
            }
            parse_in(rest, &TimeZone::fixed(offset), now)
        })
}

// Reads a zone as dateparser does: `[+-]HH[[:]MM]`, or a name, where unknown names mean UTC
// (as RFC 2822 recommends for unknown zones).
fn parse_zone(zone: &str) -> Option<Offset> {
    if zone.chars().all(|c| c.is_ascii_alphabetic()) {
        let hours = match zone.to_ascii_lowercase().as_str() {
            "edt" => -4,
            "est" | "cdt" => -5,
            "cst" | "mdt" => -6,
            "mst" | "pdt" => -7,
            "pst" => -8,
            _ => 0,
        };
        return Some(Offset::constant(hours));
    }
    let (sign, digits) = match zone.as_bytes().first()? {
        b'+' => (1, &zone[1..]),
        b'-' => (-1, &zone[1..]),
        _ => return None,
    };
    let digits = digits.replacen(':', "", 1);
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (hours, minutes): (i32, i32) = match digits.len() {
        2 => (digits.parse().ok()?, 0),
        4 => (digits[..2].parse().ok()?, digits[2..].parse().ok()?),
        _ => return None,
    };
    if minutes > 59 {
        return None;
    }
    Offset::from_seconds(sign * (hours * 3600 + minutes * 60)).ok()
}

// Drops the punctuation and filler words that dateparser's month-name formats allowed:
// "September 17, 2012 at 10:09am" → "September 17 2012 10:09am", "oct. 7, 70" → "oct 7 70".
fn normalize(input: &str) -> String {
    input
        .replace(',', " ")
        .split_whitespace()
        .filter(|word| !word.eq_ignore_ascii_case("at"))
        .map(|word| match word.strip_suffix('.') {
            Some(name) if name.chars().all(|c| c.is_ascii_alphabetic()) => name,
            _ => word,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// Parses a full date-time, or fills in what's missing from `now`: the time of day for a
// date, the date for a time of day, or the year for a month and day with a time.
fn parse_civil(input: &str, now: &jiff::ZonedDateTime) -> Option<DateTime> {
    let date_times = DATE_FORMATS
        .iter()
        .flat_map(|date| {
            TIME_FORMATS
                .iter()
                .map(move |time| format!("{date} {time}"))
        })
        .chain(OTHER_DATETIME_FORMATS.iter().map(ToString::to_string));
    let month_day_times = MONTH_DAYS.iter().flat_map(|month_day| {
        TIME_FORMATS
            .iter()
            .map(move |time| format!("{month_day} {time}"))
    });

    first_parse(date_times, input, |tm| tm.to_datetime().ok())
        .or_else(|| {
            first_parse(DATE_FORMATS, input, |tm| tm.to_date().ok())
                .map(|date| date.to_datetime(now.time()))
        })
        .or_else(|| {
            first_parse(TIME_FORMATS, input, |tm| tm.to_time().ok())
                .map(|time| now.date().to_datetime(time))
        })
        .or_else(|| {
            first_parse(month_day_times, input, |tm| {
                tm.set_year(Some(now.year())).ok()?;
                tm.to_datetime().ok()
            })
        })
}

fn first_parse<F, T>(
    formats: impl IntoIterator<Item = F>,
    input: &str,
    mut convert: impl FnMut(&mut strtime::BrokenDownTime) -> Option<T>,
) -> Option<T>
where
    F: AsRef<str>,
{
    formats.into_iter().find_map(|format| {
        let mut tm = strtime::parse(format.as_ref(), input).ok()?;
        convert(&mut tm)
    })
}
