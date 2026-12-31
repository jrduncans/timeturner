# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Commands

Tools (Rust, hk and the linters) are managed by mise: see `mise.toml`, with exact
versions and checksums in `mise.lock`. Run `mise install` once, and `hk install`
to set up the git hooks.

```bash
# Build
cargo build --release

# Test (sets TZ=America/Los_Angeles, which the tests depend on)
mise run test

# Run a single test
TZ=America/Los_Angeles cargo test <test_name>

# Every format and lint check CI runs
hk check --all

# Apply automatic fixes (cargo fmt, clippy --fix, markdown, workflows)
hk fix --all
```

Clippy's lint levels live in `Cargo.toml`'s `[lints.clippy]` table (pedantic
warns); hk and CI add `-D warnings`, so any warning fails the check.

Renovate updates the tools in `mise.toml`, including Rust, along with `mise.lock`.
To bump Rust by hand, use `mise lock rust@<version>` (also updates `mise.toml`).

## Architecture

Timeturner is a CLI tool that parses date-time strings from multiple input formats and converts them into multiple output representations simultaneously.

**Data flow:**

```text
CLI args → cli.rs::run()
  → with --alfred: alfred.rs::respond()
      → completing.rs::parse_query() → date and options, or suggestions
  → cli.rs::Opt::convert()
      → parsing.rs::parse_input()   → Timestamp
      → converting.rs::convert()    → Vec<ConversionResult>
  → Output: one value per line, or JSON rows for Alfred
```

**Key modules:**

- `main.rs` — Entry point; delegates entirely to `cli::run()`
- `cli.rs` — Defines the options with `clap` derive macros, for both the command line and Alfred, and runs the conversion
- `lib.rs` — Defines the option enums (`DurationUnit`, `EpochUnit`, `OutputFormat`) and timezone parsing
- `parsing.rs` — Accepts 10+ input formats (RFC3339, epoch millis, natural language, etc.); uses `speedate` plus jiff `strtime` formats for edge cases (commas, UTC suffixes)
- `fallback.rs` — The last parser tried: dateparser's looser formats (US dates, month names, zone abbreviations), ported to jiff. Inputs missing a date, time or year take it from now
- `converting.rs` — Generates multiple output formats from a single `jiff::Timestamp`: RFC3339 UTC, RFC3339 local, epoch milliseconds, human-readable duration, and optional specific duration units
- `alfred.rs` — Applies the typed keyword's alias, and answers `--alfred -- <query>` with Alfred workflow JSON; errors become rows, since Alfred shows nothing else
- `completing.rs` — Splits an Alfred query into a date and options, and suggests completions from the `clap` definitions
- `alfred/info.plist` — The Alfred workflow; its settings reach `alfred.rs` as environment variables, including the keyword aliases

The `--duration-unit` flag (`-d`) changes how the human-readable duration is expressed (seconds, minutes, hours, days, weeks, or fortnights). Without it, `converting.rs` uses `humantime` to auto-format.

**Tests need `TZ=America/Los_Angeles`** — timezone-sensitive tests depend on this. `mise run test` sets it; it is deliberately not in mise.toml's `[env]`, which would change `timeturner`'s own output in this directory.
