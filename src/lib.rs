use crate::converting::ConversionResult;
use clap::ValueEnum;
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::{Offset, TimeZone};

mod alfred;
mod converting;
mod fallback;
mod parsing;

pub enum OutputMode {
    ValuePerLine,
    Alfred,
}

#[derive(PartialEq, Eq, Debug, Clone, Copy, ValueEnum)]
pub enum DurationUnit {
    Milliseconds,
    Seconds,
    Minutes,
    Hours,
    Days,
    Weeks,
    Fortnights,
}

#[derive(PartialEq, Eq, Debug, Clone, Copy, ValueEnum)]
pub enum EpochUnit {
    /// Chosen by the size of the value.
    Auto,
    #[value(alias = "s")]
    Seconds,
    #[value(alias = "ms")]
    Millis,
    #[value(alias = "us")]
    Micros,
    #[value(alias = "ns")]
    Nanos,
}

#[derive(PartialEq, Eq, Debug, Clone, Copy, ValueEnum)]
pub enum OutputFormat {
    Utc,
    Zoned,
    Seconds,
    Millis,
    Nanos,
    Duration,
    #[value(skip)]
    DurationSinceUnits(DurationUnit),
}

pub const DEFAULT_OUTPUTS: &[OutputFormat] = &[
    OutputFormat::Utc,
    OutputFormat::Zoned,
    OutputFormat::Millis,
    OutputFormat::Duration,
];

#[derive(Debug, Clone)]
pub enum TimeZoneSpec {
    Named(TimeZone),
    Fixed(Offset),
}

impl TimeZoneSpec {
    #[must_use]
    pub fn time_zone(&self) -> TimeZone {
        match self {
            TimeZoneSpec::Named(tz) => tz.clone(),
            TimeZoneSpec::Fixed(off) => TimeZone::fixed(*off),
        }
    }

    /// Resolves a civil date-time in this zone, or `None` if it falls in a DST gap or fold.
    #[must_use]
    pub fn civil_to_timestamp(&self, civil: DateTime) -> Option<Timestamp> {
        civil_to_timestamp(&self.time_zone(), civil)
    }
}

/// Resolves a civil date-time in `tz`, or `None` if it falls in a DST gap or fold.
pub(crate) fn civil_to_timestamp(tz: &TimeZone, civil: DateTime) -> Option<Timestamp> {
    tz.to_ambiguous_timestamp(civil).unambiguous().ok()
}

/// Formats as RFC 3339 with millisecond precision, using `Z` for a zero offset.
#[must_use]
pub fn format_rfc3339_millis(timestamp: Timestamp, tz: &TimeZone) -> String {
    let offset = tz.to_offset(timestamp);
    if offset == Offset::UTC {
        format!("{timestamp:.3}")
    } else {
        format!("{:.3}", timestamp.display_with_offset(offset))
    }
}

/// Parses an IANA timezone name (e.g. `"America/New_York"`) or a fixed UTC offset
/// (e.g. `"+05:30"`, `"-08:00"`, `"+0530"`, `"-0800"`, `"Z"`, `"UTC"`) into a `TimeZoneSpec`.
///
/// # Errors
///
/// Returns an error string if the input is not a recognized IANA name or fixed offset.
///
pub fn parse_timezone_spec(s: &str) -> Result<TimeZoneSpec, String> {
    if s.eq_ignore_ascii_case("Z") || s.eq_ignore_ascii_case("UTC") {
        return Ok(TimeZoneSpec::Fixed(Offset::UTC));
    }
    if let Some(offset) = try_parse_fixed_offset(s) {
        return Ok(TimeZoneSpec::Fixed(offset));
    }
    TimeZone::get(s)
        .map(TimeZoneSpec::Named)
        .map_err(|_| format!("Unknown timezone: {s}"))
}

fn try_parse_fixed_offset(s: &str) -> Option<Offset> {
    let (sign, rest) = match s.chars().next()? {
        '+' => (1i32, &s[1..]),
        '-' => (-1i32, &s[1..]),
        _ => return None,
    };
    let (hours, minutes) = match rest.split_once(':') {
        Some(parts) => parts,
        None if rest.len() == 4 => rest.split_at_checked(2)?,
        None => return None,
    };
    let hours = parse_digits(hours)?;
    let minutes = parse_digits(minutes).filter(|&m| m < 60)?;
    let total_secs = sign * (hours * 3600 + minutes * 60);
    // jiff allows offsets up to 25:59:59; keep to less than a day, as RFC 3339 output expects.
    if total_secs.abs() >= 24 * 3600 {
        return None;
    }
    Offset::from_seconds(total_secs).ok()
}

// Reads one or two digits, without the sign that `str::parse` would allow.
fn parse_digits(s: &str) -> Option<i32> {
    let valid = (1..=2).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    valid.then(|| s.parse().ok())?
}

/// Takes an optional input and prints conversions to different date-time formats.
/// If an input string is not given, then `now` is used.
/// If the input format cannot be handled, a string suitable for display to the user
/// is given as the error result.
///
/// # Errors
///
/// Will return an error string if `input` cannot be parsed to a date.
pub fn run(
    input: Option<&str>,
    output_mode: &OutputMode,
    extra_duration_unit: Option<DurationUnit>,
    epoch_unit: Option<EpochUnit>,
    input_timezone: Option<&TimeZoneSpec>,
    output_timezone: Option<&TimeZoneSpec>,
    outputs: Option<&[OutputFormat]>,
) -> Result<(), &'static str> {
    let outputs = outputs.unwrap_or(DEFAULT_OUTPUTS);
    let now = Timestamp::now();
    let parsed_input = parsing::parse_input(input, now, epoch_unit, input_timezone)?;
    let conversion_results = converting::convert(
        parsed_input,
        now,
        outputs,
        output_timezone,
        extra_duration_unit,
    );

    // The date an all-digit input was read as, if it could also have been an epoch value.
    let compact_date = match epoch_unit {
        Some(_) => None,
        None => input.and_then(|i| parsing::CompactDate::parse(i.trim())),
    };

    match output_mode {
        OutputMode::ValuePerLine => {
            // On stderr, so that scripts reading the results aren't affected.
            if let Some(date) = compact_date {
                let unit = unit_name(date.epoch_unit());
                eprintln!("note: read as the date {date}; for epoch {unit}, use -u {unit}");
            }
            output_value_per_line(&conversion_results);
        }
        OutputMode::Alfred => println!(
            "{}",
            crate::alfred::output_json(&conversion_results, compact_date)
        ),
    }

    Ok(())
}

/// The name an epoch unit has on the command line.
pub(crate) fn unit_name(unit: EpochUnit) -> String {
    unit.to_possible_value()
        .map_or_else(String::new, |value| value.get_name().to_string())
}

fn output_value_per_line(conversion_results: &[ConversionResult]) {
    for conversion_result in conversion_results {
        println!("{}", conversion_result.converted_text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_timezone_spec_iana() {
        assert!(matches!(
            parse_timezone_spec("America/New_York"),
            Ok(TimeZoneSpec::Named(_))
        ));
    }

    #[test]
    fn parse_timezone_spec_z() {
        let Ok(TimeZoneSpec::Fixed(off)) = parse_timezone_spec("Z") else {
            panic!("expected Fixed");
        };
        assert_eq!(off.seconds(), 0);
    }

    #[test]
    fn parse_timezone_spec_utc_lowercase() {
        assert!(matches!(
            parse_timezone_spec("utc"),
            Ok(TimeZoneSpec::Fixed(_))
        ));
    }

    #[test]
    fn parse_timezone_spec_positive_colon() {
        let Ok(TimeZoneSpec::Fixed(off)) = parse_timezone_spec("+05:30") else {
            panic!("expected Fixed");
        };
        assert_eq!(off.seconds(), 5 * 3600 + 30 * 60);
    }

    #[test]
    fn parse_timezone_spec_negative_colon() {
        let Ok(TimeZoneSpec::Fixed(off)) = parse_timezone_spec("-08:00") else {
            panic!("expected Fixed");
        };
        assert_eq!(off.seconds(), -8 * 3600);
    }

    #[test]
    fn parse_timezone_spec_no_colon() {
        let Ok(TimeZoneSpec::Fixed(off)) = parse_timezone_spec("+0530") else {
            panic!("expected Fixed");
        };
        assert_eq!(off.seconds(), 5 * 3600 + 30 * 60);
    }

    #[test]
    fn parse_timezone_spec_negative_no_colon() {
        let Ok(TimeZoneSpec::Fixed(off)) = parse_timezone_spec("-0800") else {
            panic!("expected Fixed");
        };
        assert_eq!(off.seconds(), -8 * 3600);
    }

    #[test]
    fn parse_timezone_spec_rejects_day_long_offset() {
        assert!(parse_timezone_spec("+24:00").is_err());
    }

    #[test]
    fn parse_timezone_spec_rejects_malformed_offsets() {
        for spec in ["+00:99", "+0099", "+05:-30", "+-5:30", "+1éx", "+05:", "+"] {
            assert!(parse_timezone_spec(spec).is_err(), "{spec}");
        }
    }

    #[test]
    fn parse_timezone_spec_invalid() {
        assert!(parse_timezone_spec("Nope/Nowhere").is_err());
    }
}
