use super::OutputFormat;
use super::cli::{Opt, unit_name};
use super::completing::{Query, Suggestion, parse_query};
use super::converting::ConversionResult;
use clap::Parser;
use serde::Serialize;
use std::ffi::OsString;

#[derive(Serialize, Default)]
struct Item {
    #[serde(skip_serializing_if = "Option::is_none")]
    uid: Option<String>,
    title: String,
    subtitle: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    arg: Option<String>,
    // With `valid` false, choosing the row types this into Alfred instead of pasting.
    #[serde(skip_serializing_if = "Option::is_none")]
    autocomplete: Option<String>,
    valid: bool,
}

#[derive(Serialize)]
struct Alfred {
    // Keeps rows in our order, rather than by how often each is used.
    skipknowledge: bool,
    items: Vec<Item>,
}

/// The options for a keyword in the workflow's Aliases setting, which has lines such as
/// `ttm = -u millis`.
pub fn alias_options(aliases: &str, keyword: &str) -> Vec<String> {
    aliases
        .lines()
        .filter_map(|line| line.split_once('='))
        .filter(|(name, _)| !keyword.is_empty() && name.trim().eq_ignore_ascii_case(keyword))
        .flat_map(|(_, options)| options.split_whitespace())
        .map(ToString::to_string)
        .collect()
}

/// Answers `timeturner --alfred -- <query>`, where the query is everything typed in Alfred. Its
/// options win over the alias's. Errors become rows too, since Alfred shows nothing else.
pub fn respond(args: &[OsString], alias_options: &[String]) -> String {
    let args: Vec<String> = args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let (base, query) = split_args(&args);
    let base = [base, alias_options].concat();
    let items = match parse_query(&query) {
        Query::Complete { date, options } => convert(&base, options, date, &query),
        Query::Incomplete(suggestions) => suggestions.into_iter().map(suggestion_item).collect(),
        Query::Invalid(message) => vec![error_item(message)],
    };
    serde_json::to_string(&Alfred {
        skipknowledge: true,
        items,
    })
    .expect("rows are valid JSON")
}

// Without a `--`, as in workflows before 3.0, the query is whatever follows `--alfred`.
fn split_args(args: &[String]) -> (&[String], String) {
    let (end, start) = if let Some(i) = args.iter().position(|arg| arg == "--") {
        (i, i + 1)
    } else {
        let flag = args.iter().position(|arg| arg == "--alfred").unwrap_or(0);
        (flag + 1, flag + 1)
    };
    (&args[..end], args[start..].join(" "))
}

fn convert(base: &[String], options: Vec<String>, date: String, query: &str) -> Vec<Item> {
    let args = base
        .iter()
        .cloned()
        .chain(options)
        .chain([String::from("--"), date]);
    let opt = match Opt::try_parse_from(args) {
        Ok(opt) => opt,
        Err(err) => {
            let message = err.to_string();
            let first_line = message.lines().next().unwrap_or_default();
            return vec![error_item(first_line.trim_start_matches("error: ").into())];
        }
    };
    let mut items: Vec<Item> = match opt.convert() {
        Ok(results) => results.iter().map(result_item).collect(),
        Err(message) => return vec![error_item(message.into())],
    };
    if let Some(compact) = opt.ambiguous_date() {
        let unit = unit_name(compact.epoch_unit());
        items.push(Item {
            title: format!("Read as epoch {unit} instead"),
            subtitle: format!("Now read as the date {compact}. To switch, add -u {unit}"),
            autocomplete: Some(format!("{} -u {unit}", query.trim_end())),
            ..Item::default()
        });
    }
    items
}

fn suggestion_item(suggestion: Suggestion) -> Item {
    Item {
        title: suggestion.title,
        subtitle: suggestion.subtitle,
        autocomplete: Some(suggestion.query),
        ..Item::default()
    }
}

fn error_item(message: String) -> Item {
    Item {
        title: message,
        subtitle: String::from("Type - to see the options"),
        ..Item::default()
    }
}

fn result_item(result: &ConversionResult) -> Item {
    let (uid, subtitle) = match &result.format {
        OutputFormat::Utc => ("utc".into(), "RFC3339 - UTC".into()),
        OutputFormat::Zoned => ("zoned".into(), "RFC3339 - Zoned".into()),
        OutputFormat::Seconds => ("seconds".into(), "Epoch Seconds".into()),
        OutputFormat::Millis => ("millis".into(), "Epoch Millis".into()),
        OutputFormat::Nanos => ("nanos".into(), "Epoch Nanoseconds".into()),
        OutputFormat::Duration => ("duration".into(), "Duration".into()),
        OutputFormat::DurationSinceUnits(unit) => (
            format!("duration_since_{unit:?}").to_lowercase(),
            format!("Duration {unit:?}"),
        ),
    };
    Item {
        uid: Some(uid),
        title: result.converted_text.clone(),
        subtitle,
        arg: Some(result.converted_text.clone()),
        autocomplete: None,
        valid: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn rows(args: &[&str]) -> Vec<Value> {
        let args: Vec<OsString> = args.iter().map(Into::into).collect();
        let json: Value = serde_json::from_str(&respond(&args, &[])).unwrap();
        json["items"].as_array().unwrap().clone()
    }

    #[test]
    fn typed_options_win_over_configured_ones() {
        let rows = rows(&[
            "timeturner",
            "--alfred",
            "-u",
            "millis",
            "-o",
            "utc",
            "--",
            "5 -u s -o millis",
        ]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["title"], "5000");
    }

    const ALIASES: &str =
        "ttm = -u millis\r\n\n tt=-o utc -d days\r\ntt\nt t = -o nanos\n= -o nanos";

    #[test]
    fn alias_options_for_the_typed_keyword() {
        assert_eq!(alias_options(ALIASES, "ttm"), ["-u", "millis"]);
        assert_eq!(alias_options(ALIASES, "tt"), ["-o", "utc", "-d", "days"]);
        for keyword in ["timeturner", "t", ""] {
            assert!(alias_options(ALIASES, keyword).is_empty(), "{keyword}");
        }
    }

    #[test]
    fn typed_options_win_over_an_alias() {
        let args = ["timeturner", "--alfred", "--", "20201230 -u s"].map(OsString::from);
        let json = respond(&args, &alias_options(ALIASES, "ttm"));
        assert!(json.contains("1970-08-22T19:27:10.000Z"), "{json}");
    }

    #[test]
    fn old_workflow_arguments() {
        let rows = rows(&["timeturner", "--alfred", "2019-11-30 16:23:40"]);
        assert_eq!(rows[0]["title"], "2019-11-30T16:23:40.000Z");
        assert_eq!(rows.len(), 4);
    }

    #[test]
    fn ambiguous_date_offers_epoch() {
        let rows = rows(&["timeturner", "--alfred", "--", "20201230 -d days"]);
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[5]["autocomplete"], "20201230 -d days -u seconds");
        assert_eq!(rows[5]["valid"], false);
    }

    #[test]
    fn configured_unit_settles_the_ambiguity() {
        let rows = rows(&["timeturner", "--alfred", "-u", "millis", "--", "20201230"]);
        assert_eq!(rows[0]["title"], "1970-01-01T05:36:41.230Z");
        assert_eq!(rows.len(), 4);
    }

    #[test]
    fn errors_become_rows() {
        for args in [
            &["timeturner", "--alfred", "--", "nonsense"][..],
            &["timeturner", "--alfred", "-u", "bad", "--", "1"],
        ] {
            let rows = rows(args);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0]["valid"], false);
        }
    }
}
