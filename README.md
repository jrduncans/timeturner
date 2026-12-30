# timeturner

Command line utility for manipulating date-time strings

## Installation

To install with **Homebrew**:

`brew install jrduncans/timeturner/timeturner`

To install with **mise**:

`mise use -g github:jrduncans/timeturner`

To install with **cargo**:

`cargo install timeturner`

For use in **Alfred** download the [latest release](https://github.com/jrduncans/timeturner/releases/latest)

## Usage

`timeturner 1575149020890`

```text
2019-11-30T21:23:40.890Z
2019-11-30T13:23:40.890-08:00
1575149020890
3years 3months 21days 22h 29m 35s 867ms ago
```

`timeturner 2019-11-30T13:27:45-08:00`

```text
2019-11-30T21:27:45.000Z
2019-11-30T13:27:45.000-08:00
1575149265000
3years 3months 21days 22h 29m 13s 981ms ago
```

`timeturner '03 Feb 2020 01:03:10.534'`

```text
2020-02-03T01:03:10.534Z
2020-02-02T17:03:10.534-08:00
1580691790534
3years 1month 18days 16h 1m 26s 481ms ago
```

`timeturner 1575149020890 -d days`

```text
2019-11-30T21:23:40.890Z
2019-11-30T13:23:40.890-08:00
1575149020890
3years 3months 21days 22h 34m 3s 15ms ago
1209.0 days ago
```

### Numbers

An input that's only digits is read as an epoch value, in seconds, milliseconds, microseconds or nanoseconds depending on its size. The exception is digits that form a date from the years 1900 to 2100, as `YYYYMMDD` or `YYYYMMDDHHMMSS`, which are read as that date, with a note:

`timeturner 20191130212340`

```text
note: read as the date 2019-11-30 21:23:40; for epoch millis, use -u millis
2019-11-30T21:23:40.000Z
2019-11-30T13:23:40.000-08:00
1575149020000
3years 3months 21days 22h 29m 35s ago
```

The standard compact form with a `T`, such as `20191130T212340Z`, is always read as a date, without a note.

The note goes to stderr, so it doesn't affect scripts that read the output. In Alfred, choose the extra last result to switch to the epoch reading.

Use `--epoch-unit` / `-u` to always read numbers as an epoch, in `seconds`, `millis`, `micros` or `nanos`, or with `auto`, in a unit chosen by size. Other inputs aren't affected, so it's safe to use in a shell alias. An option given again after the alias wins over the alias's:

`alias ttm='timeturner -u millis'`

### Timezone options

Inputs without timezone information are assumed to be UTC by default. Use `--input-timezone` to treat them as a different zone:

`timeturner --input-timezone America/New_York '2019-11-30 16:23:40'`

```text
2019-11-30T21:23:40.000Z
2019-11-30T13:23:40.000-08:00
1575149020000
3years 3months 21days 22h 29m 35s ago
```

The zoned output line uses your system's local timezone by default. Use `--output-timezone` to specify a different one:

`timeturner --output-timezone Asia/Tokyo 1575149020890`

```text
2019-11-30T21:23:40.890Z
2019-12-01T06:23:40.890+09:00
1575149020890
3years 3months 21days 22h 29m 35s 867ms ago
```

Both flags accept IANA timezone names (`America/New_York`, `Europe/London`) and fixed offsets (`-05:00`, `+09:30`).

### Selecting outputs

Use `--outputs` / `-o` to choose which lines are produced. The available values are:

| Value      | Output                              |
|------------|-------------------------------------|
| `utc`      | RFC3339 in UTC                      |
| `zoned`    | RFC3339 in the local/specified zone |
| `seconds`  | Epoch seconds                       |
| `millis`   | Epoch milliseconds                  |
| `nanos`    | Epoch nanoseconds                   |
| `duration` | Human-readable duration since/until |

Default: `utc,zoned,millis,duration`

`timeturner -o seconds,nanos 1575149020890`

```text
1575149020
1575149020890000000
```

`--outputs` and `--duration-unit` are independent — `-d` always appends its line:

`timeturner -o utc -d days 1575149020890`

```text
2019-11-30T21:23:40.890Z
1209.0 days ago
```

## Alfred Usage

![Converting epoch milliseconds in Alfred](alfred/images/results.png)

Type `timeturner`, then the date-time to convert, or nothing for the current time. Press Return on a result to paste it.

### Options

The command line's options work in Alfred too, before or after the date-time, which needs no quotes:

`timeturner 2019-11-30 16:23:40 --input-timezone America/New_York -d days`

Type `-` to list the options. Choosing one fills it in, then lists its values. For a timezone, type part of a city's name, such as `york`.

![Listing the options in Alfred](alfred/images/options.png)

### Keywords and aliases

A keyword can have its own options, like a shell alias. The workflow comes with one, `ttm`, which always reads numbers as epoch milliseconds, like the shell's `alias ttm='timeturner -u millis'`. To change it or add others, choose **Configure Workflow…** in Alfred's preferences. Each keyword goes in **Keywords**, and its options go on a line in **Aliases**:

```text
Keywords   timeturner||ttm||tt

Aliases    ttm = -u millis
           tt = -d days
```

A keyword with no line in **Aliases**, such as `timeturner` here, has no extra options. Options you type win over an alias's.

Before version 3, `tt` was a keyword by default. To keep using it, add it to **Keywords**.

If you go back and edit only the keyword, Alfred keeps showing the old results until you also change the text after it.
