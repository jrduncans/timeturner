//! Splits what's typed into Alfred into a date and options, and suggests completions for an
//! option that isn't finished yet.

use crate::cli::Opt;
use clap::{Arg, CommandFactory};
use jiff::tz::TimeZone;

const MAX_SUGGESTIONS: usize = 40;

const COMMON_TIMEZONES: [&str; 9] = [
    "UTC",
    "America/New_York",
    "America/Chicago",
    "America/Denver",
    "America/Los_Angeles",
    "Europe/London",
    "Europe/Paris",
    "Asia/Kolkata",
    "Asia/Tokyo",
];

#[derive(Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub title: String,
    pub subtitle: String,
    /// The whole query, with this suggestion filled in.
    pub query: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Query {
    /// Ready to run: the date, and the options as command line arguments.
    Complete {
        date: String,
        options: Vec<String>,
    },
    /// An option is unfinished.
    Incomplete(Vec<Suggestion>),
    Invalid(String),
}

/// Reads a query such as `2019-11-30 16:23:40 -d days`. A word starting with `-` and
/// a letter begins an option, so dates need no quotes and may contain offsets like `-0800`.
pub fn parse_query(query: &str) -> Query {
    let command = Opt::command();
    let args: Vec<&Arg> = command
        .get_arguments()
        .filter(|arg| !arg.is_positional() && arg.get_action().takes_values())
        .collect();

    let mut date = Vec::new();
    let mut options = Vec::new();
    let mut words = words(query).peekable();
    while let Some((start, word)) = words.next() {
        let is_last = words.peek().is_none();
        let starts_option = is_last && matches!(word, "-" | "--");
        if !starts_option && !is_option(word) {
            date.push(word);
            continue;
        }
        let (name, inline_value) = match word.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (word, None),
        };
        let Some(arg) = args.iter().find(|arg| has_name(arg, name)) else {
            let suggestions = suggest_options(&args, &query[..start], word);
            return if is_last && !suggestions.is_empty() {
                Query::Incomplete(suggestions)
            } else {
                Query::Invalid(format!("Unknown option {word}"))
            };
        };
        let (value_start, value) = match inline_value {
            Some(value) => (start + name.len() + 1, value),
            None => words.next().unwrap_or((query.len(), "")),
        };
        if !is_valid(arg, value) {
            let mut before = query[..value_start].to_string();
            if inline_value.is_none() && !before.ends_with(char::is_whitespace) {
                before.push(' ');
            }
            let suggestions = suggest_values(arg, &before, value);
            // A finished word that isn't the last one can't be completed in place.
            return if words.peek().is_none() && !suggestions.is_empty() {
                Query::Incomplete(suggestions)
            } else {
                Query::Invalid(format!("Unknown {}: {value}", describe(arg)))
            };
        }
        options.push(format!(
            "--{}={value}",
            arg.get_long().expect("options have long names")
        ));
    }
    Query::Complete {
        date: date.join(" "),
        options,
    }
}

// Words with their byte offsets.
fn words(query: &str) -> impl Iterator<Item = (usize, &str)> {
    query.split_whitespace().map(|word| {
        // `split_whitespace` returns slices of `query`.
        (word.as_ptr() as usize - query.as_ptr() as usize, word)
    })
}

fn is_option(word: &str) -> bool {
    let name = word.strip_prefix("--").or_else(|| word.strip_prefix('-'));
    name.is_some_and(|name| name.starts_with(|c: char| c.is_ascii_alphabetic()))
}

fn has_name(arg: &Arg, name: &str) -> bool {
    match name.strip_prefix("--") {
        Some(long) => arg.get_long() == Some(long),
        None => arg
            .get_short()
            .is_some_and(|short| name == format!("-{short}")),
    }
}

fn describe(arg: &Arg) -> String {
    arg.get_long().unwrap_or_default().replace('-', " ")
}

fn is_list(arg: &Arg) -> bool {
    arg.get_value_delimiter().is_some()
}

fn is_valid(arg: &Arg, value: &str) -> bool {
    let possible = arg.get_possible_values();
    if possible.is_empty() {
        return crate::parse_timezone_spec(value).is_ok();
    }
    let matches = |value: &str| possible.iter().any(|p| p.matches(value, false));
    if is_list(arg) {
        value.split(',').all(matches)
    } else {
        matches(value)
    }
}

fn suggest_options(args: &[&Arg], before: &str, typed: &str) -> Vec<Suggestion> {
    args.iter()
        .filter_map(|arg| {
            let long = format!("--{}", arg.get_long()?);
            let short = arg.get_short().map(|short| format!("-{short}"));
            (typed == "-" || long.starts_with(typed)).then(|| Suggestion {
                title: match &short {
                    Some(short) => format!("{short}  {long}"),
                    None => long.clone(),
                },
                subtitle: arg.get_help().map_or_default(ToString::to_string),
                query: format!("{before}{} ", short.unwrap_or(long)),
            })
        })
        .collect()
}

fn suggest_values(arg: &Arg, before: &str, typed: &str) -> Vec<Suggestion> {
    let possible = arg.get_possible_values();
    // In a list, only the part after the last comma is being typed.
    let (done, typed) = match typed.rfind(',') {
        Some(comma) if is_list(arg) => {
            if !is_valid(arg, &typed[..comma]) {
                return Vec::new();
            }
            typed.split_at(comma + 1)
        }
        _ => ("", typed),
    };
    let values = if possible.is_empty() {
        matching_timezones(typed)
    } else {
        possible
            .iter()
            .filter(|value| {
                value
                    .get_name_and_aliases()
                    .any(|name| name.starts_with(typed))
            })
            .map(|value| value.get_name().to_string())
            .collect()
    };
    values
        .into_iter()
        .take(MAX_SUGGESTIONS)
        .map(|value| Suggestion {
            subtitle: format!("Use as the {}", describe(arg)),
            query: format!("{before}{done}{value} "),
            title: value,
        })
        .collect()
}

// Zones whose name contains what's typed, best first: city names starting with it, then the rest.
fn matching_timezones(typed: &str) -> Vec<String> {
    if typed.is_empty() {
        let system = TimeZone::system().iana_name().map(ToString::to_string);
        let common = COMMON_TIMEZONES.iter().map(ToString::to_string);
        let mut zones: Vec<String> = Vec::new();
        for zone in system.into_iter().chain(common) {
            if !zones.contains(&zone) {
                zones.push(zone);
            }
        }
        return zones;
    }
    let simplify = |s: &str| s.to_ascii_lowercase().replace(['_', '-', ' '], "");
    let typed = simplify(typed);
    // Such as the start of an offset, "-05:00".
    if typed.is_empty() {
        return Vec::new();
    }
    let mut matches: Vec<(bool, String)> = jiff::tz::db()
        .available()
        .map(|name| name.to_string())
        .filter(|name| !name.starts_with("posix/") && !name.starts_with("right/"))
        .filter_map(|name| {
            let simple = simplify(&name);
            let city = simple.rsplit('/').next().unwrap_or(&simple);
            let starts = city.starts_with(&typed);
            simple.contains(&typed).then_some((!starts, name))
        })
        .collect();
    matches.sort();
    matches.into_iter().map(|(_, name)| name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn complete(date: &str, options: &[&str]) -> Query {
        Query::Complete {
            date: date.to_string(),
            options: options.iter().map(ToString::to_string).collect(),
        }
    }

    fn suggested(query: &str) -> Vec<String> {
        match parse_query(query) {
            Query::Incomplete(suggestions) => suggestions.into_iter().map(|s| s.query).collect(),
            other => panic!("expected suggestions, got {other:?}"),
        }
    }

    #[test]
    fn dates_without_options() {
        for date in ["", "-1", "2019-11-30 16:23:40 -0800", "Feb 3 2020 - 01:03"] {
            assert_eq!(parse_query(date), complete(date, &[]));
        }
    }

    #[test]
    fn options_before_and_after_the_date() {
        assert_eq!(
            parse_query("--input-timezone -05:00 2019-11-30 16:23:40 -d days --epoch-unit=ms"),
            complete(
                "2019-11-30 16:23:40",
                &[
                    "--input-timezone=-05:00",
                    "--duration-unit=days",
                    "--epoch-unit=ms"
                ],
            ),
        );
    }

    #[test]
    fn suggests_every_option() {
        assert_eq!(
            suggested("1 -"),
            [
                "1 -d ",
                "1 -u ",
                "1 --input-timezone ",
                "1 --output-timezone ",
                "1 -o "
            ],
        );
    }

    #[test]
    fn option_descriptions_fit_on_one_line() {
        let Query::Incomplete(suggestions) = parse_query("-") else {
            panic!("expected suggestions");
        };
        for Suggestion { subtitle, .. } in suggestions {
            assert!((1..=85).contains(&subtitle.len()), "{subtitle}");
        }
    }

    #[test]
    fn suggests_long_options() {
        assert_eq!(suggested("1 --out"), ["1 --output-timezone ", "1 -o "]);
    }

    #[test]
    fn suggests_values() {
        assert_eq!(suggested("1 -u mi"), ["1 -u millis ", "1 -u micros "]);
        assert_eq!(suggested("1 -o utc,z"), ["1 -o utc,zoned "]);
        assert_eq!(
            suggested("1 --duration-unit=da"),
            ["1 --duration-unit=days "]
        );
    }

    #[test]
    fn suggests_timezones_by_city() {
        assert_eq!(
            suggested("1 --input-timezone newyo")[0],
            "1 --input-timezone America/New_York "
        );
        assert_eq!(
            suggested("1 --output-timezone tok")[0],
            "1 --output-timezone Asia/Tokyo "
        );
        assert_eq!(
            suggested("1 --output-timezone")[0],
            "1 --output-timezone America/Los_Angeles "
        );
    }

    #[test]
    fn suggests_values_by_alias() {
        assert_eq!(suggested("1 -u u"), ["1 -u micros "]);
    }

    // Suggesting only the last item would leave the list invalid, and suggest it again
    #[test]
    fn rejects_lists_with_an_invalid_earlier_item() {
        for query in [
            "1 -o bogus,z",
            "1 -o bogus,zoned",
            "1 -o ,utc",
            "1 -o utc,,zoned",
        ] {
            assert!(matches!(parse_query(query), Query::Invalid(_)), "{query}");
        }
    }

    #[test]
    fn suggests_no_timezones_for_punctuation() {
        assert!(matches!(
            parse_query("1 --output-timezone -"),
            Query::Invalid(_)
        ));
    }

    #[test]
    fn rejects_unknown_options_and_values() {
        for query in ["1 -x", "1 -t UTC", "1 -u nope", "1 -u mi 2", "1 -h"] {
            assert!(matches!(parse_query(query), Query::Invalid(_)), "{query}");
        }
    }
}
