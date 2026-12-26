# TelemetryBench

**Open a 10 GB recording and see all of it in under a tenth of a second, with every spike still on screen.**

TelemetryBench (tlmbench) is a desktop workbench for engineers who plot, inspect and check telemetry from rigs,
vehicles and test benches. Pan and zoom over billions of samples at 60 fps, read exact values at any instant, and
run the same views, rules and checks from a command line in CI. It never writes next to your data: everything it
learns about a file lives in its own cache, so a read-only network share works as well as a local disk.

**[User Manual](https://rafyarvelo.github.io/tlmbench/manual/)** · [How it fits together](docs/manual/00-how-it-fits-together.md) · [Try it in your browser](https://rafyarvelo.github.io/tlmbench/app/) · [A sample export](https://rafyarvelo.github.io/tlmbench/sample/) · [Install](docs/install.md) · [System requirements](docs/install.md#system-requirements) · [Developers guide](docs/developers/README.md) · [Code signing policy](docs/code-signing-policy.md)

![TelemetryBench with the Explorer open, three panes of a recording and the overview strip below](docs/images/app.png)

| Cursors and Measure | Light theme | The ⋯ menu |
| --- | --- | --- |
| ![Cursors A and B on three panes, with Measure open on the right](docs/images/app-cursors.png) | ![The same view in the light theme](docs/images/app-light.png) | ![The ⋯ menu: View, All panes and Window groups](docs/images/app-more-menu.png) |

| Two files in one tab | Connect a live source |
| --- | --- |
| ![Two recordings on one timeline: slots 1 and 2 in Explorer, channels read as file · channel, and file 2's Alignment section with a cross-correlation result](docs/images/app-slots.png) | ![The Connect dialog on file playback: name, recording, speed, a preview of the channels, the record switch](docs/images/app-connect.png) |

| A live tab |
| --- |
| ![A live tab following a replayed recording, with the Sources panel's card and the trigger button](docs/images/app-live.png) |

| An HTML export, from a static server | Export to HTML… |
| --- | --- |
| ![An HTML export of a failing flight: the layout's panes, the violations shaded, a table, and the Locked pill with the export's file and date](docs/images/app-viewer.png) | ![The Export to HTML dialog: save as a folder or one file, Full or Light, with the size against the budget](docs/images/app-export-html.png) |

| In a browser tab, no install |
| --- |
| ![Browser-only mode: a CSV chosen in the page, read in the tab, four panes](docs/images/app-browser.png) |

## How it fits together

![One core reads every kind of data once into a cache; the app, the command line, Python and a browser tab all ask it, and each can write data files, HTML exports, images or shared settings](docs/images/manual/overview/fits-together.svg)

One Rust core reads each file once into a cache and answers every question about it, the same way in the desktop app,
the command line, Python and a browser tab. [How it fits together](docs/manual/00-how-it-fits-together.md), the
manual's first chapter, shows how formats get in (as they are, through a descriptor, or a plugin), how data gets out,
how live streams are recorded raw, and short recipes for common jobs.

## Install

Download the app for your system from the [Releases page](https://github.com/rafyarvelo/tlmbench/releases): a `.dmg` for
macOS (Apple silicon and Intel), an installer, `.msi` or portable zip for Windows, a `.deb` or AppImage for Linux. The
command line comes with the app (Help › Install command-line tool…) and on its own for each OS; Python is
`pip install tlmbench`. v1 isn't notarised by Apple or signed for Windows yet, so the first open needs one extra click:
[`docs/install.md`](docs/install.md) says where, for each OS, and how to check a download (see the
[Code signing policy](docs/code-signing-policy.md)).

**[System requirements](docs/install.md#system-requirements)** · **[What it's built from](docs/install.md#what-its-built-from)**:
every third-party package with its licence ([`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md)) and as a CycloneDX
software bill of materials ([`sbom.cdx.json`](sbom.cdx.json)).

## Why it's fast, and why you can trust what it draws

- **A min/max pyramid per channel.** A recording is read once, at disk speed, into summaries of 256, 1,024,
  4,096… samples (11% on top of the raw data), cached outside the data folder. Any view, from the whole file down to
  single samples, then reads a few thousand summaries instead of millions of samples.
- **Pixel-exact, not approximate.** Each pixel column is drawn from its first, last, minimum and maximum samples
  (M4). Answers from the pyramid are point-for-point identical to reducing every raw sample, and property tests check
  that against brute force. No spike is hidden at any zoom.
- **Coarse first, exact a moment later.** On a cold file the first frame comes from whole summaries alone, labelled
  "coarse". It still shows every extreme, and the exact view replaces it a moment later.
- **Gaps are honest.** Time jumps longer than a channel's gap factor × its median interval break the line, and
  missing samples are gaps, never interpolated.
- **One core everywhere.** The Rust core behind the app also powers the `tlmbench` CLI, the Python package, the
  HTML export's viewer (compiled to WASM) and browser-only mode, so the numbers in a CI report are the numbers on
  screen.

## Measured (MacBook Air M1, 8 GB)

| | |
| --- | --- |
| Reopen a 10 GB, 20-channel recording, cache cold in memory | whole view drawn in **94 ms**, exact in 0.42 s |
| Pan and zoom over 20 traces of 125M samples each | 60 fps, 0 of 1,800 frames missed |
| First-ever open of that file | axes and progress in 82 ms, summaries built in 6.2 s (1.6 GB/s) |
| Whole-file view of 100M samples, warm | 0.31 ms in the core (21 ms without the pyramid) |
| CSV ingest | 2.4 GB in 3 s (about 800 MB/s), reopened in 0.01 s |
| Live: 4M samples/s over TCP (4 × 1 MHz, 32 × 125 kHz), 60 s each | every record recorded, none dropped |
| A live tab following that stream (10 s window) | 1 of 3,530 frames missed in each; from sample to screen in 41 ms (p95) |

These are the project's own gates, run on the 1.0.0 build (Dec 21, 2026; the 100M-sample view and CSV rows
were measured in November): `just gate`, `just gate2` and `just gate3 core` / `just gate3 app` reproduce them. An HTML export of a 2 h, 20-channel flight is 120.8 MB
and draws its first chart in 0.4 s from a local static host (`just gate5`).

## What it does

- **The app** (Tauri, Svelte, WebGL2): an icon rail, the Explorer (a folder's recordings, folder → file → channel), a tab per
  open file, a stack of panes in rows and columns (split, duplicate, close with Undo, drag), an overview strip, Box zoom,
  Pan and Cursors with Back and Fit, values at the pointer, cursors A and B with Measure (Δt, Δy, exact min, max, mean and
  standard deviation), Play (a playhead, speed, an A–B loop), a native menu bar, ⌘Z undo, and settings that are all kept.
- **Formats:** CSV (delimiter, units and time column detected), Parquet, HDF5, MATLAB `.mat` (v5, v7, v7.3), fixed-width binary records and packet files
  (sync word, length, checksum, zstd, LZ4 or gzip payloads) described by a TOML descriptor (with a form for a file nothing
  reads yet), the self-describing `.tlm` reference format, and decoder plugins. Each is read once into the app's cache.
- **Analysis:** tables with sort, filter and a summary of each column (median and percentiles too), XY plots, Gauges and widgets of your own, derived channels (expressions and
  recipes), channel display, limits and value labels, events, and rules and checks with reports (also `tlmbench check`
  in CI), as a PDF to print and sign or one HTML page.
- **Many files at once:** checks run on a whole folder with pass rates and trends, and File stats puts every file's
  numbers in one table (also `tlmbench stats`).
- **Several files:** recordings on one timeline in one tab, each in a numbered slot (`accel_x·2`, shown as `gps · lat`),
  lined up by Align starts, Same clock, an offset, sync points, event matching, cross-correlation, a time channel or an
  alignment plugin. Nothing is rewritten: a time map is applied when a view is asked for.
- **Live:** a serial port, TCP, UDP, a growing CSV or `.tlm`, or a recording replayed as if it were arriving now. Triggers
  on any channel or expression, rules and checks on the live file, several sources in one tab, recording to a folder you
  choose (never beside the data), always raw: the bytes as received.
- **Windows:** several windows on one core; drag a tab out to its own window; link the time view across windows. Browser
  access serves the same UI to browser tabs on this computer.
- **Sharing:** a folder's `.tlmbench/` holds layouts, check sets, recipes, import profiles, events, widgets, decoders, channel
  settings (`channels.toml`) and how new pairs line up (`alignment.toml`) as small files ready for git; Share… writes
  only what changed, and a read-only folder offers Export… instead.
- **Plugins:** WASM components in a sandbox (no network or clock, no files but the ones the app lends; a time and memory limit per call), or native
  libraries that stay off until you turn them on. `plugins/template-decoder`, `plugins/template-estimator` and
  `plugins/template-payload` are crates to start from.
- **Export to HTML:** a folder (any size, from any static host) or one HTML file (opens from anywhere), with raw samples
  when they fit and exact summaries when they don't. The viewer is the app's own UI over the core compiled to WASM; it opens
  Locked, and Unlock lets a reader rearrange it without changing the export.
- **In a browser, no install:** `app/browser/dist` is the same UI with the core in WASM. Open CSV, Parquet, MAT (v5/v7)
  or `.tlm` files in the tab, or a whole folder with its check sets; rules, checks and their report run in the page, nothing
  leaves the machine, and the files come back after a reload.
- **The CLI and Python** over the same core and cache:

  ```
  tlmbench info flight.tlm                         # channels, units, time base, gaps
  tlmbench query view flight.tlm -c volts --width 1500 --from 250 --until 460
  tlmbench query stats flight.tlm -c amps          # exact stats over a span
  tlmbench record tcp://10.0.0.2:9000 --descriptor frames.toml   # record a live source
  tlmbench check runs/ --set "Flight acceptance"   # exit 0 all pass, 1 a check failed, 2 couldn't run, 3 configuration
  tlmbench check runs/ --set "Flight acceptance" --pdf report.pdf   # the report to print and sign
  tlmbench stats runs/ -c "motor_*"                # a row per file: min, max, mean...
  tlmbench convert flight.tlm --to parquet --out out/ -c "motor_*,battery_v"   # also csv, arrow, hdf5, mat
  tlmbench export html flight.tlm --layout "Flight review" --checks "Flight acceptance" --out site/
  ```

  ```python
  import tlmbench
  rec = tlmbench.open("flight.tlm")
  rec.read(["volts"])        # NumPy; rec.to_arrow(), rec.view(), rec.stats(), rec.check(), rec.export_html()
  rec.show(["volts"])        # the charts, in the browser or under a notebook's cell
  ```

  The app never runs Python; scripts run outside it.
- **Read-only by design,** tested in CI against a read-only mount: nothing is written beside the data. When WebGL2 isn't
  there, the traces draw with Canvas 2D.

## Repository

```
app/            the desktop app: Tauri shell (src-tauri), the Svelte + WebGL2 UI (ui), the HTML export's viewer
                (viewer) and browser-only mode (browser)
crates/core     time base, M4, the pyramid (build, exact queries, stats), gap index, wire format
crates/decode   CSV, Parquet, HDF5 and MAT column caches, format descriptors, packets, the .tlm reference format (fuzzed)
crates/store    the cache: pyramid files, resumable builds, eviction, views; derived channels, checks, events,
                widgets, several files and alignment, shared configuration, live files and triggers
crates/expr     expressions: parser, evaluator, recipes, filters, the FFT
crates/live     live sources (serial, TCP, UDP, tail, file playback), the ring buffer and session recording
crates/plugin   WASM (wasmtime, WIT) and native plugins
crates/export   data export writers and the HTML export
crates/web      the core compiled to WASM for the viewer and browser-only mode (web-parquet: its Parquet reader)
cli/            the tlmbench command line
python/         the tlmbench Python package (pyo3, maturin)
plugins/        plugin templates and test plugins
tools/          gen (synthetic recordings), testdata (the owner's test files), manual (the manual's builds), icons,
                winid (screenshots), and the release, reference and web-copy scripts
prototype/      the UI prototype and its Playwright suite
docs/           design, user manual, developers guide and its requirements appendix, release test plan (docs/README.md lists them)
examples/       shared configuration in the formats the app writes (.tlmbench/)
ci/             CI image, pinned versions, setup, gates, read-only and requirements checks
```

## Building from source

Development is native on the Mac; Linux and Windows build in CI. Full setup is in
[the developers guide](docs/developers/README.md).

```
brew bundle && ci/setup.sh     # pinned toolchains; then open a new shell
just lint test                 # rustfmt, clippy, unit and property tests
just gen --samples 20M --channels 6 --format tlm   # a synthetic recording in ~/tlmbench-data
just app-dev ~/tlmbench-data/synth-20000000-6ch.tlm
just proto-test                # the prototype's browser tests
node app/ui/tests/shots.js     # the screenshots in this README (after npm run build in app/ui)
```

Shared configuration (check sets, recipes, layouts) lives in a folder's `.tlmbench/`, one small file per object and
ready for git: see [`examples/README.md`](examples/README.md).

## Reporting a problem, contributing

Bugs and ideas: [GitHub issues](https://github.com/rafyarvelo/tlmbench/issues). Security problems go privately: see
[SECURITY.md](SECURITY.md). How to build, test and send a change: [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

The code is licensed under the [MIT License](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), at your choice;
the manual and screenshots under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
