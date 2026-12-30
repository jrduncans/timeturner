use super::OutputFormat;
use super::converting::ConversionResult;
use super::parsing::CompactDate;
use super::{format_rfc3339_millis, unit_name};
use jiff::tz::TimeZone;
use serde::Serialize;

#[derive(Serialize)]
struct Item {
    // Alfred may move rows that have a uid up the list as they're used.
    #[serde(skip_serializing_if = "Option::is_none")]
    uid: Option<String>,
    title: String,
    subtitle: String,
    arg: String,
}

#[derive(Serialize)]
struct Alfred {
    items: Vec<Item>,
}

/// `compact_date` is the date an ambiguous input was read as. Its reading as an epoch value is
/// added as the last row.
pub fn output_json(
    conversion_results: &[ConversionResult],
    compact_date: Option<CompactDate>,
) -> String {
    let mut items: Vec<_> = conversion_results
        .iter()
        .map(|conversion_result| Item {
            uid: Some(match &conversion_result.format {
                OutputFormat::Utc => String::from("utc"),
                OutputFormat::Zoned => String::from("zoned"),
                OutputFormat::Seconds => String::from("seconds"),
                OutputFormat::Millis => String::from("millis"),
                OutputFormat::Nanos => String::from("nanos"),
                OutputFormat::Duration => String::from("duration"),
                OutputFormat::DurationSinceUnits(duration_unit) => {
                    format!("duration_since_{duration_unit:?}").to_lowercase()
                }
            }),
            title: conversion_result.converted_text.clone(),
            subtitle: match &conversion_result.format {
                OutputFormat::Utc => String::from("RFC3339 - UTC"),
                OutputFormat::Zoned => String::from("RFC3339 - Zoned"),
                OutputFormat::Seconds => String::from("Epoch Seconds"),
                OutputFormat::Millis => String::from("Epoch Millis"),
                OutputFormat::Nanos => String::from("Epoch Nanoseconds"),
                OutputFormat::Duration => String::from("Duration"),
                OutputFormat::DurationSinceUnits(duration_unit) => {
                    format!("Duration {duration_unit:?}")
                }
            },
            arg: conversion_result.converted_text.clone(),
        })
        .collect();

    if let Some((date, epoch)) = compact_date.and_then(|date| Some((date, date.as_epoch()?))) {
        let text = format_rfc3339_millis(epoch, &TimeZone::UTC);
        items.push(Item {
            uid: None,
            title: text.clone(),
            subtitle: format!("If read as epoch {}", unit_name(date.epoch_unit())),
            arg: text,
        });
    }

    serde_json::to_string(&Alfred { items }).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn rows(input: &str) -> Vec<Value> {
        let results = [ConversionResult {
            converted_text: String::from("text"),
            format: OutputFormat::Utc,
        }];
        let json = output_json(&results, CompactDate::parse(input));
        let json: Value = serde_json::from_str(&json).unwrap();
        json["items"].as_array().unwrap().clone()
    }

    #[test]
    fn compact_date_adds_its_epoch_reading() {
        for (input, title, subtitle) in [
            (
                "20201230",
                "1970-08-22T19:27:10.000Z",
                "If read as epoch seconds",
            ),
            (
                "20201230153000",
                "2610-02-25T12:49:13.000Z",
                "If read as epoch millis",
            ),
        ] {
            let rows = rows(input);
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0]["uid"], "utc");
            assert_eq!(rows[1]["title"], title);
            assert_eq!(rows[1]["arg"], title);
            assert_eq!(rows[1]["subtitle"], subtitle);
            assert!(rows[1].get("uid").is_none());
        }
    }

    #[test]
    fn epoch_adds_no_row() {
        assert_eq!(rows("1575149020890").len(), 1);
    }
}
