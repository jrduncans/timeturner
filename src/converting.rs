use crate::{DurationUnit, OutputFormat, TimeZoneSpec, format_rfc3339_millis};
use humantime::format_duration;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use std::time::Duration;

#[derive(PartialEq, Eq, Debug)]
pub struct ConversionResult {
    pub converted_text: String,
    pub format: OutputFormat,
}

pub fn convert(
    parsed_input: Timestamp,
    now: Timestamp,
    outputs: &[OutputFormat],
    display_tz: Option<&TimeZoneSpec>,
    extra_duration_unit: Option<DurationUnit>,
) -> Vec<ConversionResult> {
    let mut results: Vec<ConversionResult> = outputs
        .iter()
        .map(|fmt| {
            let text = match fmt {
                OutputFormat::Utc => format_rfc3339_millis(parsed_input, &TimeZone::UTC),
                OutputFormat::Zoned => {
                    let tz = display_tz.map_or_else(TimeZone::system, TimeZoneSpec::time_zone);
                    format_rfc3339_millis(parsed_input, &tz)
                }
                OutputFormat::Seconds => floor_div(parsed_input, 1_000_000_000).to_string(),
                OutputFormat::Millis => floor_div(parsed_input, 1_000_000).to_string(),
                OutputFormat::Nanos => i64::try_from(parsed_input.as_nanosecond())
                    .map_or_else(|_| String::from("out of range"), |n| n.to_string()),
                OutputFormat::Duration => human_duration_since(parsed_input, now),
                OutputFormat::DurationSinceUnits(_) => unreachable!(),
            };
            ConversionResult {
                converted_text: text,
                format: *fmt,
            }
        })
        .collect();

    if let Some(duration_unit) = extra_duration_unit {
        results.push(ConversionResult {
            converted_text: unit_duration_since(parsed_input, now, duration_unit),
            format: OutputFormat::DurationSinceUnits(duration_unit),
        });
    }

    results
}

// Whole units since the epoch, rounded toward negative infinity like Unix timestamps.
// (jiff's `as_second` and `as_millisecond` truncate toward zero instead.)
fn floor_div(timestamp: Timestamp, nanos_per_unit: i128) -> i64 {
    let units = timestamp.as_nanosecond().div_euclid(nanos_per_unit);
    i64::try_from(units).expect("jiff timestamps fit in i64 seconds and milliseconds")
}

pub fn human_duration_since(input: Timestamp, now: Timestamp) -> String {
    let difference_millis = floor_div(now, 1_000_000) - floor_div(input, 1_000_000);

    let in_future = difference_millis.is_negative();

    let duration = Duration::from_millis(difference_millis.unsigned_abs());
    let duration_format = format_duration(duration);

    if in_future {
        format!("in {duration_format}")
    } else {
        format!("{duration_format} ago")
    }
}

pub fn unit_duration_since(
    input: Timestamp,
    now: Timestamp,
    duration_unit: DurationUnit,
) -> String {
    let difference_millis = floor_div(now, 1_000_000) - floor_div(input, 1_000_000);

    let in_future = difference_millis.is_negative();
    let difference_millis = difference_millis.unsigned_abs();

    let duration_format = match duration_unit {
        DurationUnit::Milliseconds => format!("{difference_millis} ms"),
        DurationUnit::Seconds => rounded_division(difference_millis, "s", 1000.0),
        DurationUnit::Minutes => rounded_division(difference_millis, "m", 60.0 * 1000.0),
        DurationUnit::Hours => rounded_division(difference_millis, "h", 60.0 * 60.0 * 1000.0),
        DurationUnit::Days => {
            rounded_division(difference_millis, "days", 24.0 * 60.0 * 60.0 * 1000.0)
        }
        DurationUnit::Weeks => rounded_division(
            difference_millis,
            "weeks",
            7.0 * 24.0 * 60.0 * 60.0 * 1000.0,
        ),
        DurationUnit::Fortnights => rounded_division(
            difference_millis,
            "fortnights",
            14.0 * 24.0 * 60.0 * 60.0 * 1000.0,
        ),
    };

    if in_future {
        format!("in {duration_format}")
    } else {
        format!("{duration_format} ago")
    }
}

#[allow(clippy::cast_precision_loss)]
fn rounded_division(value: u64, units: &str, divide_by: f64) -> String {
    format!("{:.1} {units}", value as f64 / divide_by)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unreadable_literal)]

    use super::*;
    use crate::DEFAULT_OUTPUTS;

    fn datetime_from_millis(millis: i64) -> Timestamp {
        Timestamp::from_millisecond(millis).expect("valid millis")
    }

    // Tests run with TZ=America/Los_Angeles (PDT, UTC-7, on this date).
    const LOCAL_TEXT: &str = "2019-10-27T15:03:19.747-07:00";

    #[test]
    fn missing_input() {
        let now = datetime_from_millis(1572303922748);
        let date = datetime_from_millis(1572213799747);
        let result = convert(date, now, DEFAULT_OUTPUTS, None, None);

        assert_eq!(
            result,
            vec![
                ConversionResult {
                    converted_text: String::from("2019-10-27T22:03:19.747Z"),
                    format: OutputFormat::Utc
                },
                ConversionResult {
                    converted_text: String::from(LOCAL_TEXT),
                    format: OutputFormat::Zoned
                },
                ConversionResult {
                    converted_text: String::from("1572213799747"),
                    format: OutputFormat::Millis
                },
                ConversionResult {
                    converted_text: String::from("1day 1h 2m 3s 1ms ago"),
                    format: OutputFormat::Duration
                }
            ]
        );
    }

    #[test]
    fn epoch_millis_input() {
        let now = datetime_from_millis(1572123676746);
        let date = datetime_from_millis(1572213799747);
        let result = convert(date, now, DEFAULT_OUTPUTS, None, None);

        assert_eq!(
            result,
            vec![
                ConversionResult {
                    converted_text: String::from("2019-10-27T22:03:19.747Z"),
                    format: OutputFormat::Utc
                },
                ConversionResult {
                    converted_text: String::from(LOCAL_TEXT),
                    format: OutputFormat::Zoned
                },
                ConversionResult {
                    converted_text: String::from("1572213799747"),
                    format: OutputFormat::Millis
                },
                ConversionResult {
                    converted_text: String::from("in 1day 1h 2m 3s 1ms"),
                    format: OutputFormat::Duration
                }
            ]
        );
    }

    #[test]
    fn rfc3339_utc() {
        let now = datetime_from_millis(1572213929748);
        let date = datetime_from_millis(1572213799747);
        let result = convert(date, now, DEFAULT_OUTPUTS, None, None);

        assert_eq!(
            result,
            vec![
                ConversionResult {
                    converted_text: String::from("2019-10-27T22:03:19.747Z"),
                    format: OutputFormat::Utc
                },
                ConversionResult {
                    converted_text: String::from(LOCAL_TEXT),
                    format: OutputFormat::Zoned
                },
                ConversionResult {
                    converted_text: String::from("1572213799747"),
                    format: OutputFormat::Millis
                },
                ConversionResult {
                    converted_text: String::from("2m 10s 1ms ago"),
                    format: OutputFormat::Duration
                }
            ]
        );
    }

    #[test]
    fn rfc3339_offset() {
        let now = datetime_from_millis(1572213799749);
        let date = datetime_from_millis(1572213799747);
        let result = convert(date, now, DEFAULT_OUTPUTS, None, None);

        assert_eq!(
            result,
            vec![
                ConversionResult {
                    converted_text: String::from("2019-10-27T22:03:19.747Z"),
                    format: OutputFormat::Utc
                },
                ConversionResult {
                    converted_text: String::from(LOCAL_TEXT),
                    format: OutputFormat::Zoned
                },
                ConversionResult {
                    converted_text: String::from("1572213799747"),
                    format: OutputFormat::Millis
                },
                ConversionResult {
                    converted_text: String::from("2ms ago"),
                    format: OutputFormat::Duration
                }
            ]
        );
    }

    #[test]
    fn duration_millis() {
        let now = datetime_from_millis(1572123676746);
        let date = datetime_from_millis(1572213799747);
        let result = convert(
            date,
            now,
            DEFAULT_OUTPUTS,
            None,
            Some(DurationUnit::Milliseconds),
        );

        assert_eq!(
            result.last().unwrap(),
            &ConversionResult {
                converted_text: String::from("in 90123001 ms"),
                format: OutputFormat::DurationSinceUnits(DurationUnit::Milliseconds)
            }
        );
    }

    #[test]
    fn duration_seconds() {
        let now = datetime_from_millis(1572123676746);
        let date = datetime_from_millis(1572213799747);
        let result = convert(
            date,
            now,
            DEFAULT_OUTPUTS,
            None,
            Some(DurationUnit::Seconds),
        );

        assert_eq!(
            result.last().unwrap(),
            &ConversionResult {
                converted_text: String::from("in 90123.0 s"),
                format: OutputFormat::DurationSinceUnits(DurationUnit::Seconds)
            }
        );
    }

    #[test]
    fn duration_minutes() {
        let now = datetime_from_millis(1572123676746);
        let date = datetime_from_millis(1572213799747);
        let result = convert(
            date,
            now,
            DEFAULT_OUTPUTS,
            None,
            Some(DurationUnit::Minutes),
        );

        assert_eq!(
            result.last().unwrap(),
            &ConversionResult {
                converted_text: String::from("in 1502.1 m"),
                format: OutputFormat::DurationSinceUnits(DurationUnit::Minutes)
            }
        );
    }

    #[test]
    fn duration_hours() {
        let now = datetime_from_millis(1572123676746);
        let date = datetime_from_millis(1572213799747);
        let result = convert(date, now, DEFAULT_OUTPUTS, None, Some(DurationUnit::Hours));

        assert_eq!(
            result.last().unwrap(),
            &ConversionResult {
                converted_text: String::from("in 25.0 h"),
                format: OutputFormat::DurationSinceUnits(DurationUnit::Hours)
            }
        );
    }

    #[test]
    fn duration_days() {
        let now = datetime_from_millis(1572123676746);
        let date = datetime_from_millis(1572213799747);
        let result = convert(date, now, DEFAULT_OUTPUTS, None, Some(DurationUnit::Days));

        assert_eq!(
            result.last().unwrap(),
            &ConversionResult {
                converted_text: String::from("in 1.0 days"),
                format: OutputFormat::DurationSinceUnits(DurationUnit::Days)
            }
        );
    }

    #[test]
    fn duration_weeks() {
        let now = datetime_from_millis(1572123676746);
        let date = datetime_from_millis(1572213799747);
        let result = convert(date, now, DEFAULT_OUTPUTS, None, Some(DurationUnit::Weeks));

        assert_eq!(
            result.last().unwrap(),
            &ConversionResult {
                converted_text: String::from("in 0.1 weeks"),
                format: OutputFormat::DurationSinceUnits(DurationUnit::Weeks)
            }
        );
    }

    #[test]
    fn duration_fortnights() {
        let now = datetime_from_millis(1572123676746);
        let date = datetime_from_millis(1572213799747);
        let result = convert(
            date,
            now,
            DEFAULT_OUTPUTS,
            None,
            Some(DurationUnit::Fortnights),
        );

        assert_eq!(
            result.last().unwrap(),
            &ConversionResult {
                converted_text: String::from("in 0.1 fortnights"),
                format: OutputFormat::DurationSinceUnits(DurationUnit::Fortnights)
            }
        );
    }

    #[test]
    fn select_outputs_subset() {
        let now = datetime_from_millis(1572303922748);
        let date = datetime_from_millis(1572213799747);
        let result = convert(
            date,
            now,
            &[OutputFormat::Seconds, OutputFormat::Millis],
            None,
            None,
        );

        assert_eq!(
            result,
            vec![
                ConversionResult {
                    converted_text: String::from("1572213799"),
                    format: OutputFormat::Seconds
                },
                ConversionResult {
                    converted_text: String::from("1572213799747"),
                    format: OutputFormat::Millis
                },
            ]
        );
    }

    #[test]
    fn select_outputs_with_duration_unit_appends() {
        let now = datetime_from_millis(1572123676746);
        let date = datetime_from_millis(1572213799747);
        let result = convert(
            date,
            now,
            &[OutputFormat::Utc],
            None,
            Some(DurationUnit::Days),
        );

        assert_eq!(result.len(), 2);
        assert_eq!(result[0].format, OutputFormat::Utc);
        assert_eq!(
            result[1],
            ConversionResult {
                converted_text: String::from("in 1.0 days"),
                format: OutputFormat::DurationSinceUnits(DurationUnit::Days)
            }
        );
    }

    #[test]
    fn epoch_seconds_output() {
        let now = datetime_from_millis(1572303922748);
        let date = datetime_from_millis(1572213799747);
        let result = convert(date, now, &[OutputFormat::Seconds], None, None);

        assert_eq!(result[0].converted_text, "1572213799");
    }

    #[test]
    fn epoch_nanoseconds_output() {
        let now = datetime_from_millis(1572303922748);
        let date = datetime_from_millis(1572213799747);
        let result = convert(date, now, &[OutputFormat::Nanos], None, None);

        assert_eq!(result[0].converted_text, "1572213799747000000");
    }

    #[test]
    fn epoch_nanoseconds_overflow() {
        let now = datetime_from_millis(1572303922748);
        // Year 2300 is beyond the i64 nanos range (~2262)
        let far_future: Timestamp = "2300-01-01T00:00:00Z".parse().unwrap();
        let result = convert(far_future, now, &[OutputFormat::Nanos], None, None);

        assert_eq!(result[0].converted_text, "out of range");
    }

    #[test]
    fn rfc3339_zoned_with_named_tz() {
        let now = datetime_from_millis(1572303922748);
        let date = datetime_from_millis(1572213799747);
        let tz = crate::parse_timezone_spec("Asia/Tokyo").unwrap();
        let result = convert(date, now, &[OutputFormat::Zoned], Some(&tz), None);

        assert!(
            result[0].converted_text.ends_with("+09:00"),
            "got: {}",
            result[0].converted_text
        );
    }

    #[test]
    fn rfc3339_zoned_with_fixed_offset() {
        let now = datetime_from_millis(1572303922748);
        let date = datetime_from_millis(1572213799747);
        let tz = crate::parse_timezone_spec("-05:00").unwrap();
        let result = convert(date, now, &[OutputFormat::Zoned], Some(&tz), None);

        assert!(
            result[0].converted_text.ends_with("-05:00"),
            "got: {}",
            result[0].converted_text
        );
    }

    #[test]
    fn rfc3339_zoned_default_uses_local() {
        let now = datetime_from_millis(1572303922748);
        let date = datetime_from_millis(1572213799747);
        let result = convert(date, now, &[OutputFormat::Zoned], None, None);

        assert_eq!(result[0].converted_text, LOCAL_TEXT);
    }

    fn outputs(date: Timestamp, formats: &[OutputFormat], tz: Option<&str>) -> Vec<String> {
        let now = datetime_from_millis(1572303922748);
        let tz = tz.map(|tz| crate::parse_timezone_spec(tz).unwrap());
        convert(date, now, formats, tz.as_ref(), None)
            .into_iter()
            .map(|result| result.converted_text)
            .collect()
    }

    #[test]
    fn whole_seconds_keep_millis() {
        assert_eq!(
            outputs(
                datetime_from_millis(1572213799000),
                &[OutputFormat::Utc],
                None
            ),
            vec!["2019-10-27T22:03:19.000Z"]
        );
    }

    // Like Unix timestamps, pre-1970 epoch values round down, not toward zero.
    #[test]
    fn pre_epoch_values_round_down() {
        let formats = [
            OutputFormat::Seconds,
            OutputFormat::Millis,
            OutputFormat::Nanos,
        ];
        assert_eq!(
            outputs(datetime_from_millis(-1500), &formats, None),
            vec!["-2", "-1500", "-1500000000"]
        );
        assert_eq!(
            outputs(Timestamp::from_nanosecond(-1).unwrap(), &formats, None),
            vec!["-1", "-1", "-1"]
        );
    }

    #[test]
    fn zoned_with_zero_offset_uses_z() {
        assert_eq!(
            outputs(
                datetime_from_millis(1577836800000),
                &[OutputFormat::Zoned],
                Some("Europe/London")
            ),
            vec!["2020-01-01T00:00:00.000Z"]
        );
    }

    // Before standard time, Los Angeles used local mean time, UTC-07:52:58. RFC 3339
    // offsets have no seconds, so it's shown rounded to the minute.
    #[test]
    fn zoned_offset_with_seconds_rounds_to_minute() {
        assert_eq!(
            outputs(
                Timestamp::from_second(-3_000_000_000).unwrap(),
                &[OutputFormat::Zoned],
                Some("America/Los_Angeles")
            ),
            vec!["1874-12-07T10:47:02.000-07:53"]
        );
    }
}
