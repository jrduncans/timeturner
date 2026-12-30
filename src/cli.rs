use crate::converting::{self, ConversionResult};
use crate::parsing::{self, CompactDate};
use crate::{DEFAULT_OUTPUTS, DurationUnit, EpochUnit, OutputFormat, TimeZoneSpec};
use clap::{ArgAction, Parser, ValueEnum};
use jiff::Timestamp;
use std::ffi::OsString;
use std::process::ExitCode;

// `args_override_self` lets an option typed after a shell alias's own (or after the Alfred
// workflow's configured options) win over it.
#[derive(Debug, Parser)]
#[command(
    name = "timeturner",
    about = "Manipulate date-time strings",
    version,
    args_override_self = true
)]
pub struct Opt {
    /// Output in JSON for Alfred Workflow integration
    #[arg(long)]
    pub alfred: bool,

    // Alfred shows only each option's first paragraph, in one line of about 85 characters. So does
    // `-h`; `--help` shows it all.
    /// Also show the duration in this unit
    #[arg(short, long)]
    pub duration_unit: Option<DurationUnit>,

    /// Always read numbers as an epoch in this unit, or "auto" to choose by size
    ///
    /// Short names work too: s, ms, us and ns. Without this option, digits that form a date are
    /// read as that date. Inputs that aren't numbers aren't affected.
    #[arg(short = 'u', long)]
    pub epoch_unit: Option<EpochUnit>,

    #[arg(
        long,
        allow_hyphen_values = true,
        value_parser = crate::parse_timezone_spec,
        help = "Timezone of inputs that don't include one (default: UTC)",
        long_help = "Timezone of inputs that don't include one (default: UTC)\n\n\
            An IANA name or fixed offset, e.g. America/New_York, -05:00.",
    )]
    pub input_timezone: Option<TimeZoneSpec>,

    #[arg(
        long,
        allow_hyphen_values = true,
        value_parser = crate::parse_timezone_spec,
        help = "Timezone of the zoned output (default: your system's)",
        long_help = "Timezone of the zoned output (default: your system's)\n\n\
            An IANA name or fixed offset, e.g. America/New_York, -05:00.",
    )]
    pub output_timezone: Option<TimeZoneSpec>,

    /// Which outputs to show, separated by commas (default: utc,zoned,millis,duration)
    // `Set`, because the default for a list adds to an earlier `-o` instead of overriding it.
    #[arg(short = 'o', long, value_delimiter = ',', action = ArgAction::Set, num_args = 1)]
    pub outputs: Option<Vec<OutputFormat>>,

    /// The date-time to convert (default: now). Digits forming a date as YYYYMMDD or
    /// YYYYMMDDHHMMSS are read as that date; other numbers are an epoch, in a unit chosen by size
    #[arg(allow_negative_numbers = true)]
    pub input: Option<String>,
}

impl Opt {
    pub fn convert(&self) -> Result<Vec<ConversionResult>, &'static str> {
        let now = Timestamp::now();
        let timestamp = parsing::parse_input(
            self.input.as_deref(),
            now,
            self.epoch_unit,
            self.input_timezone.as_ref(),
        )?;
        Ok(converting::convert(
            timestamp,
            now,
            self.outputs.as_deref().unwrap_or(DEFAULT_OUTPUTS),
            self.output_timezone.as_ref(),
            self.duration_unit,
        ))
    }

    /// The date the input was read as, if it could also have been an epoch value.
    pub fn ambiguous_date(&self) -> Option<CompactDate> {
        match self.epoch_unit {
            Some(_) => None,
            None => CompactDate::parse(self.input.as_deref()?.trim()),
        }
    }
}

/// The name an epoch unit has on the command line.
pub fn unit_name(unit: EpochUnit) -> String {
    unit.to_possible_value()
        .map_or_else(String::new, |value| value.get_name().to_string())
}

/// Runs timeturner with the given command line, including the program's name.
pub fn run(args: impl IntoIterator<Item = OsString>) -> ExitCode {
    let args: Vec<OsString> = args.into_iter().collect();
    let is_alfred = args
        .iter()
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == "--alfred");
    if is_alfred {
        // The workflow's script passes these on from Alfred: the keyword that was typed, and the
        // Aliases setting.
        let variable = |name| std::env::var(name).unwrap_or_default();
        let options = crate::alfred::alias_options(
            &variable("aliases"),
            &variable("alfred_workflow_keyword"),
        );
        println!("{}", crate::alfred::respond(&args, &options));
        return ExitCode::SUCCESS;
    }

    let opt = Opt::parse_from(args);
    match opt.convert() {
        Ok(results) => {
            // On stderr, so that scripts reading the results aren't affected.
            if let Some(date) = opt.ambiguous_date() {
                let unit = unit_name(date.epoch_unit());
                eprintln!("note: read as the date {date}; for epoch {unit}, use -u {unit}");
            }
            for result in results {
                println!("{}", result.converted_text);
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
