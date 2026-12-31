//! Runs the binary, for behavior that depends on where output goes.

use std::process::Command;

// Returns stdout and stderr.
fn timeturner(args: &[&str]) -> (String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_timeturner"))
        .args(args)
        .output()
        .expect("timeturner runs");
    assert!(output.status.success(), "{args:?}");
    let text = |bytes| String::from_utf8(bytes).expect("output is UTF-8");
    (text(output.stdout), text(output.stderr))
}

#[test]
fn compact_date_prints_a_note_to_stderr() {
    let (stdout, stderr) = timeturner(&["-o", "utc", "20201230153000"]);
    assert_eq!(stdout, "2020-12-30T15:30:00.000Z\n");
    assert_eq!(
        stderr,
        "note: read as the date 2020-12-30 15:30:00; for epoch millis, use -u millis\n",
    );
}

#[test]
fn epoch_unit_turns_off_the_note() {
    let (stdout, stderr) = timeturner(&["-o", "utc", "-u", "auto", "20201230"]);
    assert_eq!(stdout, "1970-08-22T19:27:10.000Z\n");
    assert_eq!(stderr, "");
}

#[test]
fn alfred_shows_the_epoch_reading_only_when_ambiguous() {
    let (stdout, stderr) = timeturner(&["--alfred", "20201230"]);
    assert!(stdout.contains("Read as epoch seconds instead"));
    assert_eq!(stderr, "");

    for args in [
        &["--alfred", "-u", "auto", "20201230"][..],
        &["--alfred", "1575149020890"],
        &["--alfred", "20201230T153000Z"],
    ] {
        assert!(!timeturner(args).0.contains("Read as epoch"), "{args:?}");
    }
}

#[test]
fn the_last_of_a_repeated_option_wins() {
    let (stdout, _) = timeturner(&["-u", "ms", "-o", "utc", "-u", "s", "-o", "millis", "5"]);
    assert_eq!(stdout, "5000\n");
}

#[test]
fn negative_epoch() {
    assert_eq!(timeturner(&["-o", "millis", "-1"]).0, "-1000\n");
}

// Alfred passes the typed keyword and the workflow's settings as environment variables.
#[test]
fn alfred_applies_the_keywords_alias() {
    let output = Command::new(env!("CARGO_BIN_EXE_timeturner"))
        .args(["--alfred", "--", "5"])
        .env("alfred_workflow_keyword", "ttm")
        .env("aliases", "ttm = -u millis -o seconds,millis")
        .output()
        .expect("timeturner runs");
    let stdout = String::from_utf8(output.stdout).expect("output is UTF-8");
    assert!(stdout.contains(r#""title":"5""#), "{stdout}");
}
