use crate::{EpochUnit, TimeZoneSpec};
use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Time};
use jiff::fmt::strtime;
use jiff::tz::{Offset, TimeZone};
use speedate::DateTime as SpeedDateTime;

// Formats speedate doesn't handle; all are interpreted as UTC when no input timezone is given
const CUSTOM_UNZONED_FORMATS: [&str; 5] = [
    "%d %b %Y %H:%M:%S%.f", // 03 Feb 2020 01:03:10.534
    "%F %T%.f UTC",         // 2019-11-22 09:03:44.00 UTC
    "%T UTC %F",            // 04:10:39 UTC 2020-02-17
    "%B %d, %Y %H:%M",      // May 23, 2020 12:00
    "%a %b %e %T UTC %Y",   // Sun Oct 27 22:03:19 UTC 2019 (Go UnixDate)
];

// Formats with an embedded timezone offset
const CUSTOM_ZONED_FORMATS: [&str; 2] = [
    "%d/%b/%Y:%T %z",       // 27/Oct/2019:22:03:19 +0000 (nginx access log)
    "%a %b %d %Y %T GMT%z", // Sun Oct 27 2019 22:03:19 GMT-0700 (JS Date.toString(), suffix stripped)
];

/// Resolves a civil date-time in the input timezone, or as UTC when none is given.
fn resolve_unzoned(civil: DateTime, input_timezone: Option<&TimeZoneSpec>) -> Option<Timestamp> {
    match input_timezone {
        Some(tz) => tz.civil_to_timestamp(civil),
        None => crate::civil_to_timestamp(&TimeZone::UTC, civil),
    }
}

fn parse_custom_unzoned_format(
    input: &str,
    input_timezone: Option<&TimeZoneSpec>,
) -> Option<Timestamp> {
    CUSTOM_UNZONED_FORMATS.iter().find_map(|format| {
        let civil = strtime::parse(format, input).ok()?.to_datetime().ok()?;
        resolve_unzoned(civil, input_timezone)
    })
}

fn parse_custom_zoned_format(input: &str) -> Option<Timestamp> {
    CUSTOM_ZONED_FORMATS
        .iter()
        .find_map(|format| strtime::parse(format, input).ok()?.to_timestamp().ok())
}

// Strips " (Timezone Name)" suffix produced by JS Date.toString()
fn strip_js_tz_name(input: &str) -> Option<String> {
    if input.ends_with(')') {
        input.rfind(" (").map(|pos| input[..pos].to_string())
    } else {
        None
    }
}

fn speedate_to_timestamp(
    dt: &SpeedDateTime,
    input_timezone: Option<&TimeZoneSpec>,
) -> Option<Timestamp> {
    let date = Date::new(
        i16::try_from(dt.date.year).ok()?,
        i8::try_from(dt.date.month).ok()?,
        i8::try_from(dt.date.day).ok()?,
    )
    .ok()?;
    let time = Time::new(
        i8::try_from(dt.time.hour).ok()?,
        i8::try_from(dt.time.minute).ok()?,
        i8::try_from(dt.time.second).ok()?,
        i32::try_from(dt.time.microsecond).ok()? * 1000,
    )
    .ok()?;
    let civil = date.to_datetime(time);
    match dt.time.tz_offset {
        Some(offset_secs) => crate::civil_to_timestamp(
            &TimeZone::fixed(Offset::from_seconds(offset_secs).ok()?),
            civil,
        ),
        None => resolve_unzoned(civil, input_timezone),
    }
}

fn replace_comma_decimal(input: &str) -> Option<String> {
    let chars: Vec<char> = input.chars().collect();
    let mut changed = false;
    let result: String = chars
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            if c == ','
                && i > 0
                && chars[i - 1].is_ascii_digit()
                && i + 1 < chars.len()
                && chars[i + 1].is_ascii_digit()
            {
                changed = true;
                '.'
            } else {
                c
            }
        })
        .collect();
    if changed { Some(result) } else { None }
}

const EPOCH_OUT_OF_RANGE: &str = "Epoch value is outside the years -9999 to 9999";

fn is_integer(input: &str) -> bool {
    let digits = input.strip_prefix(['-', '+']).unwrap_or(input);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// An all-digit input read as a compact date, `YYYYMMDD` or `YYYYMMDDHHMMSS`, that could
/// also have been an epoch value.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct CompactDate {
    date: Date,
    time: Option<Time>,
}

impl CompactDate {
    // Only years 1900 to 2100 count, which keeps the epoch values this displaces to seconds in
    // August 1970 and milliseconds in the years 2572 to 2635.
    pub fn parse(input: &str) -> Option<Self> {
        if !input.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let number = |range: std::ops::Range<usize>| input[range].parse::<i8>().ok();
        let time = match input.len() {
            8 => None,
            14 => Some(Time::new(number(8..10)?, number(10..12)?, number(12..14)?, 0).ok()?),
            _ => return None,
        };
        let year = input[..4].parse().ok()?;
        let date = Date::new(year, number(4..6)?, number(6..8)?).ok()?;
        (1900..=2100).contains(&year).then_some(Self { date, time })
    }

    /// The unit the same digits would have as an epoch value.
    pub fn epoch_unit(self) -> EpochUnit {
        match self.time {
            None => EpochUnit::Seconds,
            Some(_) => EpochUnit::Millis,
        }
    }

    /// The timestamp the same digits would have as an epoch value.
    pub fn as_epoch(self) -> Option<Timestamp> {
        let digits = match self.time {
            None => self.date.strftime("%Y%m%d").to_string(),
            Some(time) => self
                .date
                .to_datetime(time)
                .strftime("%Y%m%d%H%M%S")
                .to_string(),
        };
        epoch_value_to_timestamp(digits.parse().ok()?, self.epoch_unit())
    }

    // As for other dates, a missing time of day comes from `now`.
    fn to_timestamp(self, now: Timestamp, tz: Option<&TimeZoneSpec>) -> Option<Timestamp> {
        let time = self.time.unwrap_or_else(|| {
            let zone = tz.map_or(TimeZone::UTC, TimeZoneSpec::time_zone);
            now.to_zoned_datetime(zone).time()
        });
        resolve_unzoned(self.date.to_datetime(time), tz)
    }
}

impl std::fmt::Display for CompactDate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.time {
            None => write!(f, "{}", self.date),
            Some(time) => write!(f, "{} {time}", self.date),
        }
    }
}

// Infers an epoch value's unit from its magnitude:
//   abs(value) < 1e11  → seconds    (covers 1970 → ~year 5138)
//   abs(value) < 1e14  → millis     (covers 1973 → ~year 5138)
//   abs(value) < 1e17  → micros     (covers 1973 → ~year 5138)
//   abs(value) >= 1e17 → nanos      (covers 1973 → 2262, capped by i64::MAX)
// Supports a leading minus sign for pre-1970 values.
fn infer_epoch_unit(value: i64) -> EpochUnit {
    match value.unsigned_abs() {
        v if v < 100_000_000_000 => EpochUnit::Seconds,
        v if v < 100_000_000_000_000 => EpochUnit::Millis,
        v if v < 100_000_000_000_000_000 => EpochUnit::Micros,
        _ => EpochUnit::Nanos,
    }
}

fn epoch_value_to_timestamp(value: i64, unit: EpochUnit) -> Option<Timestamp> {
    match unit {
        EpochUnit::Auto => return epoch_value_to_timestamp(value, infer_epoch_unit(value)),
        EpochUnit::Seconds => Timestamp::from_second(value),
        EpochUnit::Millis => Timestamp::from_millisecond(value),
        EpochUnit::Micros => Timestamp::from_microsecond(value),
        EpochUnit::Nanos => Timestamp::from_nanosecond(i128::from(value)),
    }
    .ok()
}

// Parses ISO 8601's basic format, such as 20201230T153000Z, 20201230T1530+0530 or, with no
// zone, 20201230T153000. The `T` means it can't be an epoch value.
fn parse_iso_basic(input: &str, input_timezone: Option<&TimeZoneSpec>) -> Option<Timestamp> {
    let (date, time) = input.split_once(['T', 't'])?;
    if date.len() != 8 || !date.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // jiff would ignore a zone in brackets, such as [America/New_York], giving the wrong time.
    if time.contains('[') {
        return None;
    }
    if time.contains(['Z', 'z', '+', '-']) {
        input.parse().ok()
    } else {
        resolve_unzoned(input.parse().ok()?, input_timezone)
    }
}

fn parse_with_speedate(input: &str, input_timezone: Option<&TimeZoneSpec>) -> Option<Timestamp> {
    SpeedDateTime::parse_str(input)
        .ok()
        .and_then(|dt| speedate_to_timestamp(&dt, input_timezone))
}

pub fn parse_input(
    input: Option<&str>,
    now: Timestamp,
    epoch_unit: Option<EpochUnit>,
    input_timezone: Option<&TimeZoneSpec>,
) -> Result<Timestamp, &'static str> {
    input.map(str::trim).filter(|i| !i.is_empty()).map_or_else(
        || Ok(now),
        |i| {
            if is_integer(i) {
                if epoch_unit.is_none()
                    && let Some(compact) = CompactDate::parse(i)
                {
                    return compact
                        .to_timestamp(now, input_timezone)
                        .ok_or("Date and time don't exist, or occur twice, in the input timezone");
                }
                let unit = epoch_unit.unwrap_or(EpochUnit::Auto);
                let value = i
                    .parse()
                    .map_err(|_| "Number is too large to be an epoch value")?;
                return epoch_value_to_timestamp(value, unit).ok_or(EPOCH_OUT_OF_RANGE);
            }
            parse_with_speedate(i, input_timezone)
                .or_else(|| parse_iso_basic(i, input_timezone))
                .or_else(|| parse_custom_unzoned_format(i, input_timezone))
                .or_else(|| {
                    replace_comma_decimal(i).and_then(|normalized| {
                        parse_with_speedate(&normalized, input_timezone)
                            .or_else(|| parse_custom_unzoned_format(&normalized, input_timezone))
                    })
                })
                .or_else(|| parse_custom_zoned_format(i))
                .or_else(|| strip_js_tz_name(i).and_then(|s| parse_custom_zoned_format(&s)))
                .or_else(|| {
                    let tz = input_timezone.map_or(TimeZone::UTC, TimeZoneSpec::time_zone);
                    crate::fallback::parse(i, &tz, now)
                })
                .ok_or("Input format not recognized")
        },
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unreadable_literal)]

    use super::*;

    fn expected_from_millis(millis: i64) -> Result<Timestamp, &'static str> {
        Timestamp::from_millisecond(millis).map_err(|_| "invalid millis")
    }

    // A fixed "now" for inputs that take part of their value from it: 2026-12-14T15:49:07.75Z
    fn now() -> Timestamp {
        Timestamp::from_millisecond(1_797_263_347_750).unwrap()
    }

    fn parse(input: &str) -> Result<Timestamp, &'static str> {
        parse_input(Some(input), now(), None, None)
    }

    #[test]
    fn missing_input() {
        assert_eq!(parse_input(None, now(), None, None), Ok(now()));
    }

    #[test]
    fn empty_input() {
        assert_eq!(parse(" "), Ok(now()));
    }

    #[test]
    fn epoch_millis_input() {
        assert_eq!(parse("1572213799747"), expected_from_millis(1572213799747),);
    }

    #[test]
    fn epoch_micros_input() {
        assert_eq!(
            parse("1572213799747000"),
            expected_from_millis(1572213799747),
        );
    }

    #[test]
    fn epoch_nanos_input() {
        assert_eq!(
            parse("1572213799747000000"),
            expected_from_millis(1572213799747),
        );
    }

    // Boundary: smallest 16-digit microsecond value → 2001-09-09T01:46:40 UTC
    #[test]
    fn epoch_micros_min_16_digit() {
        assert_eq!(
            parse("1000000000000000"),
            expected_from_millis(1000000000000),
        );
    }

    // Boundary: smallest 19-digit nanosecond value → 2001-09-09T01:46:40 UTC
    #[test]
    fn epoch_nanos_min_19_digit() {
        assert_eq!(
            parse("1000000000000000000"),
            expected_from_millis(1000000000000),
        );
    }

    // Pre-2001: 15-digit microsecond timestamp (2000-01-01T00:00:00 UTC)
    // Previously rejected by the digit-count heuristic; now handled by range-based detection.
    #[test]
    fn epoch_micros_pre_2001() {
        assert_eq!(parse("946684800000000"), expected_from_millis(946684800000),);
    }

    // Pre-2001: 18-digit nanosecond timestamp (2000-01-01T00:00:00 UTC)
    #[test]
    fn epoch_nanos_pre_2001() {
        assert_eq!(
            parse("946684800000000000"),
            expected_from_millis(946684800000),
        );
    }

    // 10-digit seconds timestamp now explicitly handled by parse_epoch_auto
    #[test]
    fn epoch_seconds_auto() {
        assert_eq!(parse("1572213799"), expected_from_millis(1572213799000),);
    }

    // Pre-epoch negative seconds
    #[test]
    fn epoch_negative_seconds() {
        assert_eq!(parse("-1"), expected_from_millis(-1000));
    }

    // Forced unit: 14-digit input interpreted as microseconds
    #[test]
    fn epoch_forced_micros_14_digit() {
        assert_eq!(
            parse_input(Some("10000000000000"), now(), Some(EpochUnit::Micros), None),
            expected_from_millis(10000000000),
        );
    }

    // Forced unit: seconds for a very short value
    #[test]
    fn epoch_forced_seconds_short() {
        assert_eq!(
            parse_input(Some("60"), now(), Some(EpochUnit::Seconds), None),
            expected_from_millis(60000),
        );
    }

    // Forced unit: past jiff's range, which ends in the year 9999
    #[test]
    fn epoch_forced_seconds_out_of_range() {
        assert_eq!(
            parse_input(Some("253402300800"), now(), Some(EpochUnit::Seconds), None),
            Err("Epoch value is outside the years -9999 to 9999"),
        );
    }

    // A unit only says how to read numbers, so dates still parse
    #[test]
    fn epoch_unit_leaves_dates_alone() {
        for unit in [EpochUnit::Millis, EpochUnit::Auto] {
            assert_eq!(
                parse_input(Some("2019-10-27T22:03:19.747Z"), now(), Some(unit), None),
                expected_from_millis(1572213799747),
            );
        }
    }

    #[test]
    fn epoch_unit_overrides_compact_date() {
        for (unit, millis) in [
            (EpochUnit::Auto, 20201230000),
            (EpochUnit::Seconds, 20201230000),
            (EpochUnit::Millis, 20201230),
        ] {
            assert_eq!(
                parse_input(Some("20201230"), now(), Some(unit), None),
                expected_from_millis(millis),
            );
        }
    }

    #[test]
    fn compact_date_matches_dashed_date() {
        assert_eq!(parse("20201230"), parse("2020-12-30"));
        let tokyo = crate::parse_timezone_spec("Asia/Tokyo").unwrap();
        assert_eq!(
            parse_input(Some("20201230"), now(), None, Some(&tokyo)),
            parse_input(Some("2020-12-30"), now(), None, Some(&tokyo)),
        );
    }

    #[test]
    fn compact_date_time() {
        assert_eq!(parse("20201230153000"), parse("2020-12-30T15:30:00Z"));
    }

    #[test]
    fn iso_basic_format() {
        for (basic, extended) in [
            ("20201230T153000Z", "2020-12-30T15:30:00Z"),
            ("20201230T153000", "2020-12-30T15:30:00Z"),
            ("20201230T153000.123Z", "2020-12-30T15:30:00.123Z"),
            ("20201230T153000,123Z", "2020-12-30T15:30:00.123Z"),
            ("20201230T1530Z", "2020-12-30T15:30:00Z"),
            ("20201230T153000-0800", "2020-12-30T15:30:00-08:00"),
            ("20201230T153000+05:30", "2020-12-30T15:30:00+05:30"),
            ("20201230T153000+05", "2020-12-30T15:30:00+05:00"),
            ("18500102T030405Z", "1850-01-02T03:04:05Z"),
        ] {
            let expected = parse(extended);
            assert!(expected.is_ok(), "{extended}");
            assert_eq!(parse(basic), expected, "{basic}");
        }
    }

    #[test]
    fn iso_basic_format_uses_input_timezone_without_a_zone() {
        let tokyo = crate::parse_timezone_spec("Asia/Tokyo").unwrap();
        let parse = |input| parse_input(Some(input), now(), None, Some(&tokyo));
        assert_eq!(parse("20201230T153000"), parse("2020-12-30T06:30:00Z"));
        assert_eq!(parse("20201230T153000Z"), parse("2020-12-30T15:30:00Z"));
    }

    #[test]
    fn iso_basic_format_rejects_invalid_dates() {
        for input in [
            "20201330T153000Z",
            "20201230T253000Z",
            "20201230T",
            "2020123T153000Z",
            "20201230T153000[America/New_York]",
            "20201230T153000Z[UTC]",
        ] {
            assert!(parse(input).is_err(), "{input}");
        }
    }

    #[test]
    fn compact_date_year_limits() {
        assert_eq!(parse("19000101"), parse("1900-01-01"));
        assert_eq!(parse("21001231"), parse("2100-12-31"));
    }

    // Skipped, then repeated, when the clocks change
    #[test]
    fn compact_date_in_dst_gap_or_fold() {
        let new_york = crate::parse_timezone_spec("America/New_York").unwrap();
        for input in ["20200308023000", "20201101013000"] {
            assert_eq!(
                parse_input(Some(input), now(), None, Some(&new_york)),
                Err("Date and time don't exist, or occur twice, in the input timezone"),
            );
        }
    }

    #[test]
    fn epoch_too_large() {
        assert_eq!(
            parse("9223372036854775808"),
            Err("Number is too large to be an epoch value"),
        );
    }

    // Not a real date, outside 1900 to 2100, signed, or another length: still an epoch value
    #[test]
    fn other_digits_stay_epoch() {
        for (input, millis) in [
            ("20201330", 20201330000),
            ("18991231", 18991231000),
            ("21010101", 21010101000),
            ("-20201230", -20201230000),
            ("+20201230", 20201230000),
            ("19000229", 19000229000),
            ("2020", 2020000),
            ("202012301530", 202012301530),
            ("20201230250000", 20201230250000),
        ] {
            assert_eq!(parse(input), expected_from_millis(millis), "{input}");
        }
    }

    #[test]
    fn rfc3339_input() {
        assert_eq!(
            parse("2019-10-27T15:03:19.747-07:00"),
            expected_from_millis(1572213799747),
        );
    }

    #[test]
    fn rfc3339_input_no_partial_seconds() {
        assert_eq!(
            parse("2019-10-27T15:03:19-07:00"),
            expected_from_millis(1572213799000),
        );
    }

    #[test]
    fn rfc3339_input_zulu() {
        assert_eq!(
            parse("2019-10-27T22:03:19.747Z"),
            expected_from_millis(1572213799747),
        );
    }

    #[test]
    fn rfc3339_input_space_instead_of_t() {
        assert_eq!(
            parse("2019-10-27 15:03:19.747-07:00"),
            expected_from_millis(1572213799747),
        );
    }

    #[test]
    fn rfc3339_input_lowercase_t() {
        assert_eq!(
            parse("2019-10-27t15:03:19.747-07:00"),
            expected_from_millis(1572213799747),
        );
    }

    #[test]
    fn rfc3339_no_offset_assumed_utc() {
        assert_eq!(
            parse("2019-10-27T22:03:19.747"),
            expected_from_millis(1572213799747),
        );
    }

    #[test]
    fn rfc3339_no_offset_no_millis_assumed_utc() {
        assert_eq!(
            parse("2019-10-27T22:03:19"),
            expected_from_millis(1572213799000),
        );
    }

    #[test]
    fn rfc3339_lowercase_t_no_offset_assumed_utc() {
        assert_eq!(
            parse("2019-10-27t22:03:19.747"),
            expected_from_millis(1572213799747),
        );
    }

    #[test]
    fn rfc3339_space_separator_no_offset_assumed_utc() {
        assert_eq!(
            parse("2019-10-27 22:03:19.747"),
            expected_from_millis(1572213799747),
        );
    }

    #[test]
    fn custom_unzoned_rfc3339_like_with_space_and_comma() {
        assert_eq!(
            parse("2020-12-17 00:00:34,247"),
            expected_from_millis(1608163234247),
        );
    }

    #[test]
    fn rfc3339_input_comma_decimal_zulu() {
        assert_eq!(
            parse("2019-10-27T22:03:19,747Z"),
            expected_from_millis(1572213799747),
        );
    }

    #[test]
    fn rfc3339_input_comma_decimal_with_offset() {
        assert_eq!(
            parse("2019-10-27T15:03:19,747-07:00"),
            expected_from_millis(1572213799747),
        );
    }

    #[test]
    fn date_spelled_short_month_time_with_dot_input() {
        assert_eq!(
            parse("03 Feb 2020 01:03:10.534"),
            expected_from_millis(1580691790534),
        );
    }

    #[test]
    fn date_spelled_short_month_time_with_comma_input() {
        assert_eq!(
            parse("03 Feb 2020 01:03:10,534"),
            expected_from_millis(1580691790534),
        );
    }

    #[test]
    fn year_space_date_space_utc() {
        assert_eq!(
            parse("2019-11-22 09:03:44.00 UTC"),
            expected_from_millis(1574413424000),
        );
    }

    #[test]
    fn time_space_utc_space_date() {
        assert_eq!(
            parse("04:10:39 UTC 2020-02-17"),
            expected_from_millis(1581912639000),
        );
    }

    #[test]
    fn test_casssandra_zoned_no_millis() {
        assert_eq!(
            parse("2015-03-07 00:59:56+0100"),
            expected_from_millis(1425686396000),
        );
    }

    #[test]
    fn test_casssandra_zoned_millis() {
        assert_eq!(
            parse("2015-03-07 00:59:56.001+0100"),
            expected_from_millis(1425686396001),
        );
    }

    #[test]
    fn test_mysql_datetime() {
        assert_eq!(
            parse("2021-01-20 18:13:37.842000"),
            expected_from_millis(1611166417842),
        );
    }

    #[test]
    fn english_input() {
        assert_eq!(
            parse("May 23, 2020 12:00"),
            expected_from_millis(1590235200000),
        );
    }

    #[test]
    fn invalid_input() {
        assert_eq!(parse("not a date"), Err("Input format not recognized"),);
    }

    // nginx/Apache combined access log: 27/Oct/2019:22:03:19 +0000
    #[test]
    fn nginx_access_log_format() {
        assert_eq!(
            parse("27/Oct/2019:22:03:19 +0000"),
            expected_from_millis(1572213799000),
        );
    }

    #[test]
    fn nginx_access_log_format_nonzero_offset() {
        assert_eq!(
            parse("27/Oct/2019:15:03:19 -0700"),
            expected_from_millis(1572213799000),
        );
    }

    // HTTP date (RFC 7231): always GMT
    #[test]
    fn http_date_rfc7231() {
        assert_eq!(
            parse("Sun, 27 Oct 2019 22:03:19 GMT"),
            expected_from_millis(1572213799000),
        );
    }

    // RFC 2822 with numeric offset
    #[test]
    fn rfc2822_numeric_utc_offset() {
        assert_eq!(
            parse("Sun, 27 Oct 2019 22:03:19 +0000"),
            expected_from_millis(1572213799000),
        );
    }

    #[test]
    fn rfc2822_nonzero_offset() {
        assert_eq!(
            parse("Sun, 27 Oct 2019 15:03:19 -0700"),
            expected_from_millis(1572213799000),
        );
    }

    // Go UnixDate / output of Unix `date` command: Sun Oct 27 22:03:19 UTC 2019
    #[test]
    fn go_unix_date_format() {
        assert_eq!(
            parse("Sun Oct 27 22:03:19 UTC 2019"),
            expected_from_millis(1572213799000),
        );
    }

    // JavaScript Date.toString(): Sun Oct 27 2019 22:03:19 GMT+0000 (Coordinated Universal Time)
    #[test]
    fn javascript_date_tostring_utc() {
        assert_eq!(
            parse("Sun Oct 27 2019 22:03:19 GMT+0000 (Coordinated Universal Time)"),
            expected_from_millis(1572213799000),
        );
    }

    #[test]
    fn javascript_date_tostring_nonzero_offset() {
        assert_eq!(
            parse("Sun Oct 27 2019 15:03:19 GMT-0700 (Pacific Daylight Time)"),
            expected_from_millis(1572213799000),
        );
    }

    // 2019-10-27T22:03:19 UTC is 2019-10-27T15:03:19 in America/Los_Angeles (PDT = UTC-7)
    #[test]
    fn naive_input_with_input_tz_named() {
        let tz = crate::parse_timezone_spec("America/Los_Angeles").unwrap();
        assert_eq!(
            parse_input(Some("2019-10-27T15:03:19"), now(), None, Some(&tz)),
            expected_from_millis(1572213799000),
        );
    }

    #[test]
    fn naive_input_with_input_tz_fixed_offset() {
        let tz = crate::parse_timezone_spec("-07:00").unwrap();
        assert_eq!(
            parse_input(Some("2019-10-27T15:03:19"), now(), None, Some(&tz)),
            expected_from_millis(1572213799000),
        );
    }

    #[test]
    fn custom_unzoned_format_with_input_tz() {
        // "03 Feb 2020 01:03:10.534" is normally treated as UTC → 1580691790534
        // With +09:00, it's 9 hours earlier in UTC → 1580691790534 - 9*3600*1000 = 1580659390534
        let tz = crate::parse_timezone_spec("+09:00").unwrap();
        assert_eq!(
            parse_input(Some("03 Feb 2020 01:03:10.534"), now(), None, Some(&tz)),
            expected_from_millis(1580691790534 - 9 * 3600 * 1000),
        );
    }

    #[test]
    fn dateparser_path_with_input_tz() {
        // "May 23, 2020 12:00" + America/New_York (EDT = UTC-4) → 2020-05-23T16:00:00Z
        let tz = crate::parse_timezone_spec("America/New_York").unwrap();
        let result = parse_input(Some("May 23, 2020 12:00"), now(), None, Some(&tz)).unwrap();
        assert_eq!(result.as_millisecond(), 1590249600000);
    }

    #[test]
    fn input_tz_does_not_affect_zoned_input() {
        // Input already carries its own offset — override must be ignored
        let tz = crate::parse_timezone_spec("Asia/Tokyo").unwrap();
        assert_eq!(
            parse_input(
                Some("2019-10-27T15:03:19.747-07:00"),
                now(),
                None,
                Some(&tz)
            ),
            expected_from_millis(1572213799747),
        );
    }

    #[test]
    fn input_tz_does_not_affect_epoch_input() {
        let tz = crate::parse_timezone_spec("Asia/Tokyo").unwrap();
        assert_eq!(
            parse_input(Some("1572213799747"), now(), None, Some(&tz)),
            expected_from_millis(1572213799747),
        );
    }

    // The examples documented in dateparser 0.3.1, which timeturner used to fall back to.
    // Expected values match what chrono-based dateparser returned for them. Inputs
    // missing a date, time or year take it from now(), as dateparser did.
    const DATEPARSER_EXAMPLES_UTC: [(&str, &str); 106] = [
        ("2021-05-01T01:17:02.604456Z", "2021-05-01T01:17:02.604456Z"),
        ("2017-11-25T22:34:50Z", "2017-11-25T22:34:50Z"),
        ("Wed, 02 Jun 2021 06:31:39 GMT", "2021-06-02T06:31:39Z"),
        ("2019-11-29 08:08-08", "2019-11-29T16:08:00Z"),
        ("2019-11-29 08:08:05-08", "2019-11-29T16:08:05Z"),
        ("2021-05-02 23:31:36.0741-07", "2021-05-03T06:31:36.0741Z"),
        ("2021-05-02 23:31:39.12689-07", "2021-05-03T06:31:39.12689Z"),
        (
            "2019-11-29 08:15:47.624504-08",
            "2019-11-29T16:15:47.624504Z",
        ),
        ("2017-07-19 03:21:51+00:00", "2017-07-19T03:21:51Z"),
        ("2014-04-26 05:24:37 PM", "2014-04-26T17:24:37Z"),
        ("2021-04-30 21:14", "2021-04-30T21:14:00Z"),
        ("2021-04-30 21:14:10", "2021-04-30T21:14:10Z"),
        ("2021-04-30 21:14:10.052282", "2021-04-30T21:14:10.052282Z"),
        ("2014-04-26 17:24:37.123", "2014-04-26T17:24:37.123Z"),
        (
            "2014-04-26 17:24:37.3186369",
            "2014-04-26T17:24:37.3186369Z",
        ),
        ("2012-08-03 18:31:59.257000000", "2012-08-03T18:31:59.257Z"),
        ("2017-11-25 13:31:15 PST", "2017-11-25T21:31:15Z"),
        ("2017-11-25 13:31 PST", "2017-11-25T21:31:00Z"),
        ("2014-12-16 06:20:00 UTC", "2014-12-16T06:20:00Z"),
        ("2014-12-16 06:20:00 GMT", "2014-12-16T06:20:00Z"),
        ("2014-04-26 13:13:43 +0800", "2014-04-26T05:13:43Z"),
        ("2014-04-26 13:13:44 +09:00", "2014-04-26T04:13:44Z"),
        (
            "2012-08-03 18:31:59.257000000 +0000",
            "2012-08-03T18:31:59.257Z",
        ),
        (
            "2015-09-30 18:48:56.35272715 UTC",
            "2015-09-30T18:48:56.35272715Z",
        ),
        ("2021-02-21", "2021-02-21T15:49:07.75Z"),
        ("2021-02-21 PST", "2021-02-21T15:49:07.75Z"),
        ("2021-02-21 UTC", "2021-02-21T15:49:07.75Z"),
        ("2020-07-20+08:00", "2020-07-20T15:49:07.75Z"),
        ("01:06:06", "2026-12-14T01:06:06Z"),
        ("4:00pm", "2026-12-14T16:00:00Z"),
        ("6:00 AM", "2026-12-14T06:00:00Z"),
        ("01:06:06 PST", "2026-12-14T09:06:06Z"),
        ("4:00pm PST", "2026-12-15T00:00:00Z"),
        ("6:00 AM PST", "2026-12-14T14:00:00Z"),
        ("6:00pm UTC", "2026-12-14T18:00:00Z"),
        ("2021-Feb-21", "2021-02-21T15:49:07.75Z"),
        ("May 6 at 9:24 PM", "2026-05-06T21:24:00Z"),
        ("May 27 02:45:27", "2026-05-27T02:45:27Z"),
        ("May 8, 2009 5:57:51 PM", "2009-05-08T17:57:51Z"),
        ("September 17, 2012 10:09am", "2012-09-17T10:09:00Z"),
        ("September 17, 2012, 10:10:09", "2012-09-17T10:10:09Z"),
        ("May 02, 2021 15:51:31 UTC", "2021-05-02T15:51:31Z"),
        ("May 02, 2021 15:51 UTC", "2021-05-02T15:51:00Z"),
        ("May 26, 2021, 12:49 AM PDT", "2021-05-26T07:49:00Z"),
        ("September 17, 2012 at 10:09am PST", "2012-09-17T18:09:00Z"),
        ("May 25, 2021", "2021-05-25T15:49:07.75Z"),
        ("oct 7, 1970", "1970-10-07T15:49:07.75Z"),
        ("oct 7, 70", "1970-10-07T15:49:07.75Z"),
        ("oct. 7, 1970", "1970-10-07T15:49:07.75Z"),
        ("oct. 7, 70", "1970-10-07T15:49:07.75Z"),
        ("October 7, 1970", "1970-10-07T15:49:07.75Z"),
        ("12 Feb 2006, 19:17", "2006-02-12T19:17:00Z"),
        ("12 Feb 2006 19:17", "2006-02-12T19:17:00Z"),
        ("14 May 2019 19:11:40.164", "2019-05-14T19:11:40.164Z"),
        ("7 oct 70", "1970-10-07T15:49:07.75Z"),
        ("7 oct 1970", "1970-10-07T15:49:07.75Z"),
        ("03 February 2013", "2013-02-03T15:49:07.75Z"),
        ("1 July 2013", "2013-07-01T15:49:07.75Z"),
        ("4/8/2014 22:05", "2014-04-08T22:05:00Z"),
        ("04/08/2014 22:05", "2014-04-08T22:05:00Z"),
        ("4/8/14 22:05", "2014-04-08T22:05:00Z"),
        ("04/2/2014 03:00:51", "2014-04-02T03:00:51Z"),
        ("8/8/1965 12:00:00 AM", "1965-08-08T00:00:00Z"),
        ("8/8/1965 01:00:01 PM", "1965-08-08T13:00:01Z"),
        ("8/8/1965 01:00 PM", "1965-08-08T13:00:00Z"),
        ("8/8/1965 1:00 PM", "1965-08-08T13:00:00Z"),
        ("8/8/1965 12:00 AM", "1965-08-08T00:00:00Z"),
        ("4/02/2014 03:00:51", "2014-04-02T03:00:51Z"),
        ("03/19/2012 10:11:59", "2012-03-19T10:11:59Z"),
        (
            "03/19/2012 10:11:59.3186369",
            "2012-03-19T10:11:59.3186369Z",
        ),
        ("3/31/2014", "2014-03-31T15:49:07.75Z"),
        ("03/31/2014", "2014-03-31T15:49:07.75Z"),
        ("08/21/71", "1971-08-21T15:49:07.75Z"),
        ("8/1/71", "1971-08-01T15:49:07.75Z"),
        ("2014/4/8 22:05", "2014-04-08T22:05:00Z"),
        ("2014/04/08 22:05", "2014-04-08T22:05:00Z"),
        ("2014/04/2 03:00:51", "2014-04-02T03:00:51Z"),
        ("2014/4/02 03:00:51", "2014-04-02T03:00:51Z"),
        ("2012/03/19 10:11:59", "2012-03-19T10:11:59Z"),
        (
            "2012/03/19 10:11:59.3186369",
            "2012-03-19T10:11:59.3186369Z",
        ),
        ("2014/3/31", "2014-03-31T15:49:07.75Z"),
        ("2014/03/31", "2014-03-31T15:49:07.75Z"),
        ("3-31-2014", "2014-03-31T15:49:07.75Z"),
        ("03-3-2014", "2014-03-03T15:49:07.75Z"),
        ("08-21-71", "1971-08-21T15:49:07.75Z"),
        ("8-1-71", "1971-08-01T15:49:07.75Z"),
        ("4-8-2014 22:05", "2014-04-08T22:05:00Z"),
        ("04-08-2014 22:05", "2014-04-08T22:05:00Z"),
        ("4-8-14 22:05", "2014-04-08T22:05:00Z"),
        ("04-2-2014 03:00:51", "2014-04-02T03:00:51Z"),
        ("8-8-1965 12:00:00 AM", "1965-08-08T00:00:00Z"),
        ("8-8-1965 01:00:01 PM", "1965-08-08T13:00:01Z"),
        ("8-8-1965 01:00 PM", "1965-08-08T13:00:00Z"),
        ("8-8-1965 1:00 PM", "1965-08-08T13:00:00Z"),
        ("8-8-1965 12:00 AM", "1965-08-08T00:00:00Z"),
        ("4-02-2014 03:00:51", "2014-04-02T03:00:51Z"),
        ("03-19-2012 10:11:59", "2012-03-19T10:11:59Z"),
        (
            "03-19-2012 10:11:59.3186369",
            "2012-03-19T10:11:59.3186369Z",
        ),
        ("3.31.2014", "2014-03-31T15:49:07.75Z"),
        ("03.31.2014", "2014-03-31T15:49:07.75Z"),
        ("08.21.71", "1971-08-21T15:49:07.75Z"),
        ("2014.03.30", "2014-03-30T15:49:07.75Z"),
        ("2014.03", "1970-01-01T00:33:34.03Z"),
        ("171113 14:14:20", "2017-11-13T14:14:20Z"),
        ("2014年04月08日11时25分18秒", "2014-04-08T11:25:18Z"),
        ("2014年04月08日", "2014-04-08T15:49:07.75Z"),
    ];

    #[test]
    fn dateparser_examples() {
        for (input, expected) in DATEPARSER_EXAMPLES_UTC {
            assert_eq!(
                parse(input),
                Ok(expected.parse().unwrap()),
                "input: {input}"
            );
        }
    }

    // The same examples read with --input-timezone America/New_York, where that changes
    // the result: inputs with a zone or offset of their own are unaffected.
    const DATEPARSER_EXAMPLES_NEW_YORK: [(&str, &str); 76] = [
        ("2014-04-26 05:24:37 PM", "2014-04-26T21:24:37Z"),
        ("2021-04-30 21:14", "2021-05-01T01:14:00Z"),
        ("2021-04-30 21:14:10", "2021-05-01T01:14:10Z"),
        ("2021-04-30 21:14:10.052282", "2021-05-01T01:14:10.052282Z"),
        ("2014-04-26 17:24:37.123", "2014-04-26T21:24:37.123Z"),
        (
            "2014-04-26 17:24:37.3186369",
            "2014-04-26T21:24:37.3186369Z",
        ),
        ("2012-08-03 18:31:59.257000000", "2012-08-03T22:31:59.257Z"),
        ("2014-12-16 06:20:00 UTC", "2014-12-16T11:20:00Z"),
        (
            "2015-09-30 18:48:56.35272715 UTC",
            "2015-09-30T22:48:56.35272715Z",
        ),
        ("01:06:06", "2026-12-14T06:06:06Z"),
        ("4:00pm", "2026-12-14T21:00:00Z"),
        ("6:00 AM", "2026-12-14T11:00:00Z"),
        ("May 6 at 9:24 PM", "2026-05-07T01:24:00Z"),
        ("May 27 02:45:27", "2026-05-27T06:45:27Z"),
        ("May 8, 2009 5:57:51 PM", "2009-05-08T21:57:51Z"),
        ("September 17, 2012 10:09am", "2012-09-17T14:09:00Z"),
        ("September 17, 2012, 10:10:09", "2012-09-17T14:10:09Z"),
        ("May 25, 2021", "2021-05-25T14:49:07.75Z"),
        ("oct 7, 1970", "1970-10-07T14:49:07.75Z"),
        ("oct 7, 70", "1970-10-07T14:49:07.75Z"),
        ("oct. 7, 1970", "1970-10-07T14:49:07.75Z"),
        ("oct. 7, 70", "1970-10-07T14:49:07.75Z"),
        ("October 7, 1970", "1970-10-07T14:49:07.75Z"),
        ("12 Feb 2006, 19:17", "2006-02-13T00:17:00Z"),
        ("12 Feb 2006 19:17", "2006-02-13T00:17:00Z"),
        ("14 May 2019 19:11:40.164", "2019-05-14T23:11:40.164Z"),
        ("7 oct 70", "1970-10-07T14:49:07.75Z"),
        ("7 oct 1970", "1970-10-07T14:49:07.75Z"),
        ("1 July 2013", "2013-07-01T14:49:07.75Z"),
        ("4/8/2014 22:05", "2014-04-09T02:05:00Z"),
        ("04/08/2014 22:05", "2014-04-09T02:05:00Z"),
        ("4/8/14 22:05", "2014-04-09T02:05:00Z"),
        ("04/2/2014 03:00:51", "2014-04-02T07:00:51Z"),
        ("8/8/1965 12:00:00 AM", "1965-08-08T04:00:00Z"),
        ("8/8/1965 01:00:01 PM", "1965-08-08T17:00:01Z"),
        ("8/8/1965 01:00 PM", "1965-08-08T17:00:00Z"),
        ("8/8/1965 1:00 PM", "1965-08-08T17:00:00Z"),
        ("8/8/1965 12:00 AM", "1965-08-08T04:00:00Z"),
        ("4/02/2014 03:00:51", "2014-04-02T07:00:51Z"),
        ("03/19/2012 10:11:59", "2012-03-19T14:11:59Z"),
        (
            "03/19/2012 10:11:59.3186369",
            "2012-03-19T14:11:59.3186369Z",
        ),
        ("3/31/2014", "2014-03-31T14:49:07.75Z"),
        ("03/31/2014", "2014-03-31T14:49:07.75Z"),
        ("08/21/71", "1971-08-21T14:49:07.75Z"),
        ("8/1/71", "1971-08-01T14:49:07.75Z"),
        ("2014/4/8 22:05", "2014-04-09T02:05:00Z"),
        ("2014/04/08 22:05", "2014-04-09T02:05:00Z"),
        ("2014/04/2 03:00:51", "2014-04-02T07:00:51Z"),
        ("2014/4/02 03:00:51", "2014-04-02T07:00:51Z"),
        ("2012/03/19 10:11:59", "2012-03-19T14:11:59Z"),
        (
            "2012/03/19 10:11:59.3186369",
            "2012-03-19T14:11:59.3186369Z",
        ),
        ("2014/3/31", "2014-03-31T14:49:07.75Z"),
        ("2014/03/31", "2014-03-31T14:49:07.75Z"),
        ("3-31-2014", "2014-03-31T14:49:07.75Z"),
        ("08-21-71", "1971-08-21T14:49:07.75Z"),
        ("8-1-71", "1971-08-01T14:49:07.75Z"),
        ("4-8-2014 22:05", "2014-04-09T02:05:00Z"),
        ("04-08-2014 22:05", "2014-04-09T02:05:00Z"),
        ("4-8-14 22:05", "2014-04-09T02:05:00Z"),
        ("04-2-2014 03:00:51", "2014-04-02T07:00:51Z"),
        ("8-8-1965 12:00:00 AM", "1965-08-08T04:00:00Z"),
        ("8-8-1965 01:00:01 PM", "1965-08-08T17:00:01Z"),
        ("8-8-1965 01:00 PM", "1965-08-08T17:00:00Z"),
        ("8-8-1965 1:00 PM", "1965-08-08T17:00:00Z"),
        ("8-8-1965 12:00 AM", "1965-08-08T04:00:00Z"),
        ("4-02-2014 03:00:51", "2014-04-02T07:00:51Z"),
        ("03-19-2012 10:11:59", "2012-03-19T14:11:59Z"),
        (
            "03-19-2012 10:11:59.3186369",
            "2012-03-19T14:11:59.3186369Z",
        ),
        ("3.31.2014", "2014-03-31T14:49:07.75Z"),
        ("03.31.2014", "2014-03-31T14:49:07.75Z"),
        ("08.21.71", "1971-08-21T14:49:07.75Z"),
        ("2014.03.30", "2014-03-30T14:49:07.75Z"),
        ("2014.03", "1970-01-01T05:33:34.03Z"),
        ("171113 14:14:20", "2017-11-13T19:14:20Z"),
        ("2014年04月08日11时25分18秒", "2014-04-08T15:25:18Z"),
        ("2014年04月08日", "2014-04-08T14:49:07.75Z"),
    ];

    #[test]
    fn dateparser_examples_with_input_tz() {
        let tz = crate::parse_timezone_spec("America/New_York").unwrap();
        for (input, expected) in DATEPARSER_EXAMPLES_NEW_YORK {
            assert_eq!(
                parse_input(Some(input), now(), None, Some(&tz)),
                Ok(expected.parse().unwrap()),
                "input: {input}"
            );
        }
    }
}
