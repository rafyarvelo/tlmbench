# Working with an agent

A coding agent (Claude Code or another that can run commands and read web pages) can do most TelemetryBench setup
from a terminal: read a recording, write a folder's checks, channel settings, recipes and import profiles, write a
descriptor or a plugin, and wire the checks into CI. It needs nothing from the app: the `tlmbench` command line reads
the same files the app does, and every file it writes is one the app reads too.

## What an agent works from

| Need | Where |
| --- | --- |
| What's in a recording | `tlmbench info <file>` (channels, units, rates, time range, gaps), `tlmbench inspect <file>` (a CSV, HDF5 or MAT file's columns as the import dialog sees them), `tlmbench query stats` / `query rows` / `derive` |
| Every key of a `.tlmbench/` file | [`.tlmbench/` configuration files](../reference/config.md), generated from the source |
| The expression language | [Expression functions](../reference/expressions.md) and the manual's [function reference](../manual/05-channels.md) |
| Worked examples | [`examples/recordings/.tlmbench/`](../../examples/recordings/.tlmbench) |
| Is it right? | `tlmbench validate <folder> --sample <recording>`: every file reads, every recipe computes, every check can run |
| Run it | `tlmbench check <recordings> --report junit,html --out reports/` |
| Every command and option | [Command line reference](../reference/cli.md), or `tlmbench <command> --help` |
| Plugins | [Plugins](plugins.md) and the templates in [`plugins/`](../../plugins) |
| Python | [Python API](../python-api.md) |

The loop that keeps an agent honest: **look at the data, write the file, validate it against a real recording, run
it, read the result**. `validate --sample` catches a misspelled channel or a check that can't run before anyone opens
the app, and `check`'s exit code says whether it passed (0 pass, 1 a check failed, 2 a file couldn't be read or a check
couldn't run, 3 a configuration error).

Things an agent should know (each prompt below says them where it matters):

- Nothing is written next to the recordings except a folder's `.tlmbench/`. An agent should not change or move
  recordings, and should write only into `.tlmbench/` (or a separate folder it is given).
- Channel names come from the file. Use the names `tlmbench info` prints, not guesses.
- Times in a check's `grace` and `settle` and in the command line's options are seconds; times stored in files (an
  event's `start`, a time map's `knots`) are nanoseconds.
- The app reads a folder's `.tlmbench/` when the folder is opened in Explorer: open it again to see a change.

## Prompts to copy

Paste one into a fresh agent session started in (or pointed at) your data folder, and replace the `<…>` parts. Each
one names the pages the agent should read, so it needs no other context. The links point at `main` on GitHub; an
agent working in a clone of this repository can read the same files under `docs/`.

### Get to know a recording

```text
I use TelemetryBench (https://github.com/rafyarvelo/tlmbench). Its `tlmbench` command line is installed. Read the
command line chapter of the manual (https://github.com/rafyarvelo/tlmbench/blob/main/docs/manual/16-command-line.md).

Then look at <recording> with `tlmbench info` and `tlmbench query stats`, and tell me: what channels it has, their
units and rates, how long it runs, any gaps or stretches where a channel is flat, missing or out of its usual range,
and anything that looks like a fault. Use `tlmbench query rows --filter` or `tlmbench derive` to back each finding
with the times it happens. Don't write any files.
```

### Write a folder's checks

```text
I use TelemetryBench (https://github.com/rafyarvelo/tlmbench) and its `tlmbench` command line is installed. I want
checks for the recordings in <folder>. Read first:
- the `.tlmbench/` file reference: https://github.com/rafyarvelo/tlmbench/blob/main/docs/reference/config.md
- the expression functions: https://github.com/rafyarvelo/tlmbench/blob/main/docs/manual/05-channels.md
- the rules and checks chapter: https://github.com/rafyarvelo/tlmbench/blob/main/docs/manual/08-rules-and-checks.md

Run `tlmbench info` on a few recordings to learn the channel names and ranges. Then write a check set to
<folder>/.tlmbench/checks/<set-name>.toml with checks for: <what must hold, e.g. "battery above 21 V while armed,
motor temperatures under 80 °C, GPS fix held in flight">. Use `when` for conditions, `grace` for short spikes, and
group the checks. Write nothing outside <folder>/.tlmbench/ and don't touch the recordings.

Then run `tlmbench validate <folder> --sample <one recording>` until it says ok, and
`tlmbench check <folder> --set "<set name>"`. Show me the results and, for each failure, whether it is a real problem
in the data or a check that needs changing.
```

### Describe the channels (units, limits, labels)

```text
I use TelemetryBench (https://github.com/rafyarvelo/tlmbench). Read the channels.toml section of
https://github.com/rafyarvelo/tlmbench/blob/main/docs/reference/config.md. Run `tlmbench info` on <recording> and write
<folder>/.tlmbench/channels.toml with each channel's unit, decimals and, where I give them, limits: <limits, e.g.
"battery_v warn below 22.2, alarm below 21; esc_temp_* warn above 60, alarm above 75">. Give mode and state channels
value labels (<e.g. flight_mode 0 Manual, 1 Hold, 2 Mission>) and `step = true`. Unknown keys are refused, so use only
the keys on that page. Run `tlmbench validate <folder>` until it says ok.
```

### Derived channels (recipes)

```text
I use TelemetryBench (https://github.com/rafyarvelo/tlmbench). Read the recipes section of
https://github.com/rafyarvelo/tlmbench/blob/main/docs/reference/config.md and the function reference in
https://github.com/rafyarvelo/tlmbench/blob/main/docs/manual/05-channels.md. Write recipes to
<folder>/.tlmbench/recipes/ for: <e.g. "electrical power from battery_v and current_a, the magnitude of accel_x/y/z,
a 1 s moving average of vibration">. Try each expression with `tlmbench derive <recording> --expr "…"` first, then
run `tlmbench validate <folder> --sample <recording>` until it says ok.
```

### Read a CSV family the same way every time (import profile)

```text
I use TelemetryBench (https://github.com/rafyarvelo/tlmbench). Read the profiles section of
https://github.com/rafyarvelo/tlmbench/blob/main/docs/reference/config.md. Run `tlmbench inspect <one CSV>` to see its
columns as TelemetryBench reads them. Write <folder>/.tlmbench/profiles/<name>.toml so files with this header open
with: <e.g. "time from the column `t` in ms; `volts` named battery_v in V; skip the `comment` column; the check set
'Bench limits' runs on them">. The `header` must list the column names exactly as `inspect` prints them. Check with
`tlmbench validate <folder> --sample <the CSV>` and `tlmbench info <the CSV>`.
```

### A layout for a folder's recordings

```text
I use TelemetryBench (https://github.com/rafyarvelo/tlmbench). Read the layouts section (`views/<name>.tlmview.json`)
of https://github.com/rafyarvelo/tlmbench/blob/main/docs/reference/config.md and the examples in
https://github.com/rafyarvelo/tlmbench/tree/main/examples/recordings/.tlmbench/views. Run `tlmbench info <recording>`
for the channel names. Write <folder>/.tlmbench/views/<name>.tlmview.json, a layout named "<name>" with: <e.g. "the
four motor speeds in a 2 × 2 grid of charts, then battery_v and current_a in one chart with a table below, then a
Gauges pane of the cell voltages">. Name channels exactly as `info` prints them, and leave out what should stay at
its default. Check it with `tlmbench validate <folder> --sample <recording>`: it notes any channel the recording
lacks. Write nothing outside <folder>/.tlmbench/.
```

### Decode a binary format (descriptor)

```text
I use TelemetryBench (https://github.com/rafyarvelo/tlmbench). Read the descriptor section of
https://github.com/rafyarvelo/tlmbench/blob/main/docs/developers/formats.md and the decoders section of
https://github.com/rafyarvelo/tlmbench/blob/main/docs/reference/config.md. My files <name pattern> hold <the record
layout: e.g. "little-endian records of 24 bytes: u64 time in microseconds, then four f32 channels a, b, c, d"; or a
header file / struct definition I attach>. Write <folder>/.tlmbench/decoders/<name>.toml, then check it with
`tlmbench info <file>` and `tlmbench query stats <file>`: the times must rise and the values must look plausible.
If they don't, look at the bytes (`xxd -l 128 <file>`) and fix the offsets.
```

### A plugin for a format a descriptor can't describe

```text
I want a TelemetryBench decoder plugin for <format>. Clone https://github.com/rafyarvelo/tlmbench and read
docs/developers/plugins.md and crates/plugin/wit/tlmbench.wit. Start from plugins/template-decoder (or
template-payload if a descriptor frames the packets and only the payload needs code), as plugins.md says. Write the
format code with unit tests against <sample file>, build it for wasm32-wasip2, and check it with
`tlmbench plugins --check <the .wasm> <sample file>` until the channels and times are right. Keep it inside the
plugin's own folder; the plugin runs sandboxed and can't read files or the network.
```

### Run the checks in CI

```text
I use TelemetryBench (https://github.com/rafyarvelo/tlmbench) and my repository keeps recordings' checks in
<path>/.tlmbench/. Read the `tlmbench check` section of
https://github.com/rafyarvelo/tlmbench/blob/main/docs/manual/16-command-line.md. Add a <GitHub Actions / GitLab CI /
…> job that downloads the `tlmbench` CLI archive for Linux from the project's Releases page, runs
`tlmbench validate <path>` and then `tlmbench check <recordings> --report junit,html --out reports/`, publishes
junit.xml as test results and keeps report.html as an artifact. The job fails when a check fails (exit code 1) or a
file can't be read (2).
```

### Analyse recordings in Python

```text
I use TelemetryBench's Python package (`pip install tlmbench`, or the wheel from the project's Releases page). Read
https://github.com/rafyarvelo/tlmbench/blob/main/docs/python-api.md. Write a script that opens <recordings>, runs the
check sets in <folder>/.tlmbench/checks, and <what you want: e.g. "plots battery_v against time for every run that
failed, and writes a CSV of each failure's start, end and worst value">.
```

## For contributors

An agent working on TelemetryBench itself reads [`CLAUDE.md`](../../CLAUDE.md) at the repository's root first: how the
code is laid out, the hard requirements, how to run the tests, and the owner's conventions. The rest of this guide is
written for people and agents alike.
