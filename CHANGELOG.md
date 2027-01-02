# Changelog

All notable changes, by release. Versions follow [Semantic Versioning](https://semver.org/).

## Unreleased

### Added
- **Spectrogram.** A pane view that shows how the frequencies of a channel change over time, on the charts' own time axis, with
  their zoom, cursors and event markers. The line under it names the strongest frequency and when it is; the window, the colours'
  range and the frequencies shown are in the pane's settings and kept with the layout. On derived channels, every file of a tab, live
  recordings, HTML exports and browser-only mode. 1.1.0 shows a pane with one as a chart, in layouts and in its own settings.
- **Notes on events.** An event you add can have a longer comment, with line breaks. An icon on its row opens it, the chart's
  tooltip shows its start, and the panel's filter searches it. Notes are shared, exported and read by Python
  (`add_event(..., note="…")`). 1.1.0 reads files with notes, but leaves the notes out of an events file it writes.

### Changed
- `tlmbench export html` and Python's `show` keep the raw samples of channels in a Spectrum pane in a Light export, as the app
  does: without them the pane was empty.

### Fixed
- A Spectrum pane showed false peaks, and its axis ended too low, in a recording with a gap: it read samples at the recording's
  mean rate. It now goes by the samples in view. Samples that share one time, a change of rate and a channel logged less
  often than the others no longer give false peaks either.

## 1.1.0

### Added
- **Companion files.** A plugin can read a file that goes with the recording, such as a message definition: a descriptor
  names it (`companion = "telemetry.def"`, or a pattern) or the plugin asks for it. It is found beside the recording,
  beside the descriptor, in the folder's `.tlmbench/decoders/`, or chosen in Settings › Plugins. When it changes, the
  recording is decoded again at the next open; nothing is written beside the data. In the app, the command line, Python,
  live streams and browser-only mode. Plugins made for 1.0 work as they are.
- **Settings for plugins.** A plugin can ask for fields of its own (text, a number, a switch, a list) and files a person
  chooses, shown under it in Settings › Plugins. `tlmbench plugins --check` lists what a plugin asks for.
- **Sharing a plugin's settings.** **Share with this folder…** under a plugin, or Share…, writes its settings to the folder's
  `.tlmbench/plugin-settings/`, so everyone reads the folder's recordings the same way. The folder's values win until you
  choose **Use mine instead**. A chosen file, or a setting its plugin calls personal, is never shared.

### Tables
- **A summary under a table**: Min, Max, Mean and Std of each column over the rows in view, the whole file, or the rows a
  filter keeps, with Median, p95 and p99 when you tick them. **Summary** in the table's bar turns it on; it is kept with the layout.
- **Check this…** on a number of the summary fills in a check with a limit just past it.

### Analysis
- `median(x)`, `p95(x)`, `p99(x)` and any other percentile (`p5(x)`, `p99.9(x)`) are one number over the whole file, for
  checks and derived channels. **Changed:** `median(x)` without a window was a moving median over 20 samples; write
  `median(x, 20)` for that. Check results kept by 1.0.1 are worked out again, as are its derived channels that use it.
- A report of check results, as a PDF to print and sign or as one HTML file: the result, a row per file, every check with
  what it expects, and a chart of each failing one with its limit, its violations marked and a close-up of the worst.
  **Save report…** in the Report tab and in the Rules & checks panel's ⋯ menu; `tlmbench check --pdf report.pdf` and
  `--html report.html`, with `--paper` and `--charts`. `--report html` now writes this report too, charts included
  (`--charts none` leaves them out).

### Several files
- **File stats**: one table with a row for each file of a folder, of the files open in tabs, or of the ones you select,
  and the Min, Max, Mean, Std, Count and Missing of the channels you pick across. Numbers far from the other files' are
  marked, a heading sorts, a file's name opens it and a Min or Max opens it there; **Save as CSV…**. In the + menu, the
  folder's menu and the right-click menus in Explorer. `tlmbench stats` makes the same table as CSV or JSON.

### Browser-only mode
- Rules and checks run in a browser tab, with the verdicts the app and `tlmbench check` give: the Rules & checks panel, the
  set editor and its preview, **Mark when…** and **Add check…**, marks on charts and tables, the Checks view and check
  tiles. A big file is checked while the page keeps drawing. Sets are kept in the browser and go in and out as `.toml` files.
- A folder's recipes and check sets are used in a tab, and **Run on folder…** gives its Report: pass rates, trends and the
  results as CSV. A set's last report is there after a reload.
- Saved layouts in a tab: **Layouts** in the rail, **Save as…**, the **+** menu and **Open with layout ▸**, kept in the browser.
  A folder's shared views open with their files, and **Export file…** downloads a layout.
- Several files in one tab: **Open together**, **Compare**, **Add to this tab**, a packet file's types, and every alignment
  method, alignment plugins included. How a pair was left is kept in the browser, or the page says
  that it has no room; a folder's shared alignments are used.
- Events in a tab: the **Events** panel, markers and ranges kept in the browser, a folder's shared events, events a marked
  column makes, and **Event matching** to line files up.
- **Export your events** in a tab downloads them as the file a folder's `.tlmbench/events/` holds, and **Open file…** in Layouts
  (or a drop on the page) opens a layout somebody sent.
- A layout read from a file or a folder keeps only what a layout can hold, in the app too: a damaged or hostile one is left
  out or refused with the reason, and a wide one opens whole.
- A file keeps its events, alignments and stored columns when only the other choices of its import profile change (its checks,
  recipes, layout or prefix), and the profile's layout, panes and channel prefix are used in a tab.
- Settings a browser has no room to keep are said once, where they were lost without a word.

### Python
- `rec.show()` opens a recording's charts in the browser from a script, or under the cell in a notebook. The page
  is served to your own computer only; for a notebook on another computer (Colab, JupyterHub...) the output holds it.
- `export_html` writes one HTML file with `single_file=True`, cuts the time with `start` and `until`, and carries
  your events, the shared ones and the folder's widgets, as the command line does.

### Safer
- HDF5 files (and MATLAB v7.3 `.mat`) are read in a process of their own, by the app and the command line: a damaged file
  that crashes the HDF5 library, or never lets it finish, fails to open with a message, and the app carries on. On Linux
  and macOS that process has no network, can neither start a program nor have the system open one, and writes only its own
  cache entry. On Linux it reads only the file's folder; on
  macOS nothing else in people's folders or on other disks.
  On Linux it can't signal another program either.
- An HDF5 file whose values are in other files (a virtual dataset) reads them from its own folder and below it. A file
  that is elsewhere or missing is named in an error; one that is missing read as zeros before. So is a numbered part that
  is there and can't be opened. A link to such a file is listed with why.
- HDF5's own filter plugins (native libraries in a system folder, for compressions such as Blosc) are no longer loaded
  because a file names one; the message says which array is compressed that way.
- Browser access: the page has the same limits as the app's window (scripts only from the app, connections only to this
  computer), so nothing in a file or a shared folder could run in it.

### Licences
- The notices (`THIRD_PARTY_LICENSES.md`) and the bill of materials list everything a download holds: the C libraries built
  in, the parts of the system webview's loader on Windows, the system libraries inside the AppImage, and a licence text for
  every package. The container image, the browser site and HTML exports point to them too.
- The AppImage no longer carries a TIFF reader and its JBIG library, which the app never used.

### Changed
- The colours the app gives channels are kept with a file's panes and with a saved or shared layout, so they are the same
  after a restart. Layouts from 1.0.1 open as before.
- With Reconnect off, Connect says at once when nothing is listening at a TCP address, while it keeps trying for about
  3 seconds.
- On a window under 1,300 px wide the top bar leaves out how much time is visible, so tab names have more room.
- A tab's name is cut only when no room is left beside the tabs. It was cut at a fixed width with free room beside it.

### Fixed
- On a full disk: exporting to HDF5 or MAT says that it didn't fit instead of closing the app; saving over a layout, a
  configuration file, an export or a report keeps the one that was there; renaming a recipe or a set of checks doesn't
  lose it; and a recording whose cache didn't fit leaves nothing of it behind.
- `tlmbench` ends with a message, not a crash report, when what it prints can't be written (`tlmbench info file | head`).
- Escape while naming a new category closes that question, not the rules and checks editor with it. A new set ticked for
  the layout in front runs with it under the name it is saved with.
- From the keyboard, Enter and Space on a button inside an Explorer row (Make primary, Only this, a group's actions) press
  that button; the row took them. On a gauge that shows a statistic they place cursor A, as a click does.
- A live source that couldn't start leaves no empty recording in the way of the next connection.
- A Report tab comes back at the next launch with its results when the folder, or the check sets it shares, is read after
  the session's files, however long the folder takes. It could be left out, or come back empty.
- A slow folder that answers after another was opened no longer takes its place: the other folder's tabs were then saved as
  the slow one's, and its own were lost.
- A folder opened while the last session's files are still opening shows its own tabs. It got the last session's instead, and
  lost its own. A file the app was asked to open at launch still opens.
- A folder's shared configuration that is read after another folder was opened no longer stays in place of the other's.
- Layout tabs come back at the next launch as they were: a layout open on two files on both, in their order, with no extra
  tab for a file that only a layout showed.
- A channel derived from several files comes back with its tab when the folder's own recipes are read after it.
- Checking a recording with no samples (a CSV with only its header) no longer crashes: its checks say that there is
  nothing to check.
- A check or rule with a grace now works on slow recordings, and on channels with a value in few rows. With fewer than
  four values a second each bad value was a violation of its own, so a check whose grace was longer than the time between
  values always passed, and a rule marked nothing. Bad values that follow one another are now one violation at any rate.
  Some checks that passed on such files will fail; without a grace they show fewer, longer violations. Results kept from
  before are worked out again. This goes by the values around each violation, so it holds for a recording that slows
  down or speeds up. Recordings with five or more values a second all the way keep their results.
- A check or rule with a grace no longer fails on a single bad value because the recording has a long gap somewhere. The
  gap was counted into the usual time between samples, so with an hour missing one bad value in a file of 100 samples a
  second could last 0.3 seconds. Some checks that failed on such files will pass, and the lengths they show are shorter.
  Results kept from before are worked out again. Recordings without long gaps keep their results.
- A check's **When** no longer reaches past the samples beside it where a recording changes its rate. It reached half
  the average time between samples, which in the fast part is many samples, so values outside **When** were checked too,
  and the preview, a file and live data could give different answers. Recordings with a steady rate keep their results.
- A binary file that a plugin claims but can't open now says why; the form for describing a binary file opened instead.
- A file's alignment **Lock**, ticked or taken off, is kept at once with the session. It was kept only when the view, a cursor or
  the alignment changed after it, so quitting right after could bring the file back unlocked.
- Browser-only mode: a file in a folder that changed since the last visit showed its earlier values after a reload.
- After a plugin's new version, or a change to its `params` in a descriptor, Stats and the zoomed-out view of a file
  that the plugin decodes could still show the earlier decode's values.
- A tab of several live sources no longer freezes the app when you try a check in the editor or export it to HTML.
- Share: a widget you shared no longer reads as changed right after.
- Browser access: a plugin built again shows in the page by itself, and Explorer counts the files it finds in a large
  folder, as in the app.
- Browser access: turned off and on again, a page was told of every change twice.
- Connect, File playback and Tail a file: **First values** showed the recording's last values.
- Light theme: the green of a check that passed was too pale to read, in the Report tab, Rules & checks and a Checks pane.
- A pane's view menu: the rows with two lines of text touched each other.
- Explorer: **Only this** on a selected file ran past the panel's edge beside a badge.
- Python: a date given as text (`rec.read(start="2026-12-24T10:00:00.251Z")`) could be read up to 200 nanoseconds off, so a span
  could leave out the sample it named. It is read as the command line reads it now, to the nanosecond.
- On Windows, a native plugin without its `tlm_describe` function is refused with that said, not only "GetProcAddress
  failed".
- An HDF5 file with a group that links back to itself, or to a group it is in, opens: it crashed the app.
- An HDF5 file that says it holds more values than memory can is an error, not a crash.
- An HDF5 array kept as plain bytes in another file (external storage) is an error when that file is cut short; the end
  read as zeros.
- When a file that an HDF5 recording takes values from changes, the recording is read again; the old values stayed until
  the cache was cleared. Each HDF5 and MATLAB v7.3 file is decoded once more after the update, since the cache of 1.0.1
  may hold zeros for a file it couldn't read.
- An HDF5 file whose groups link to each other in more ways than can be followed is refused; it never finished opening.
- An array reached through a link to a group in another HDF5 file shows its own values. It was left out, or showed the
  values of an array with the same name in the file itself.
- Gauges: a layout that names a widget that isn't here (another folder's, or a deleted one) shows the channel's automatic
  widget. The card was empty.
- Gauges: the ends of a tank, a bar and your own widgets have no zeros after the last decimal. A range of 60 to 80 on a
  channel of three decimals read 60.000 to 80.000.
- Rules & checks: a set for every file with its channels, none of whose checks can run on the file, is listed as Not for
  this file, as in the Report. It read "can't run".
- On a Report tab, the Rules & checks panel no longer says to open a recording.
- A file with no time has its sample numbers at whole, round steps along the time axis, each once. An array of one sample
  read -0, and long ones 21,600 and 43,200. Zero on a value axis is never -0.
- A chart under a Spectrum pane is drawn where it is after the peaks' line arrives. Its labels could be left over its title.
- A long recording name stays on one line on the start page.
- A tab's name that is cut short shows whole in its tooltip every time.
- The Cursors panel, Values tiles and Stats show the same decimals for a channel. What was read before the whole file's
  range was known kept other ones.
- A table marks the sample nearest a cursor, the one the Cursors panel reads. It marked the one before it.
- With Reconnect on and nothing listening at a TCP address, the live tab opens at once. It took about 3 seconds.
- A layout's tab keeps the layout's name when a file is added to it or closed. It took the files' names.
- Alignment: with Event matching, Event name lists the events both files have. It listed their channels.
- Share: import profiles of files that start with the same columns are told apart, and one with a name goes by it. Two with
  exactly the same columns show their files' names.
- Times over 292 years apart (a damaged file): resampling on import or export, a rate worked out from the times, and the
  spectrum. The difference didn't fit in 64 bits, so the row count was wrong.
- Two windows that sorted or filtered tables at the same time could show each other's rows.
- A table kept its old values after a channel's scale, offset, missing values or formula changed, a derived channel was
  removed or a file was moved in time, until the view moved. Its filter and Apply to charts are worked out again too.
  So did a Gauges pane's trend lines and automatic ranges, and an XY or Spectrum pane after a file was moved in time; and
  a scaled channel kept the decimals of its first values.
- With several files in a tab, a scale, offset or missing value set on the second file's channel does something: the editor
  showed it and the values stayed. It goes by the channel's own name, so it applies to every file with the channel, as limits do.
- Checks and rules run again when a channel's scale, offset or missing values change, or a recipe they use. In a tab of one
  file they kept the old result, a Pass that no longer held included, until the tab was left and opened again.
- A check that names a recipe is run again when a recipe inside that one changes. It kept its old result, a Pass that no
  longer held included, in the app, `tlmbench check` and reports, also after a restart. A derived channel whose recipe
  reads a label or a limit through another recipe follows a change to it too. Results kept from before are worked out
  again.
- Rows that Apply to charts had left out were missing from the charts again when the table was closed and the file's last
  derived channel then removed.
- **Share on a Windows network drive** said "This folder looks read-only" when it wasn't: many servers mark their folders
  read-only, which Windows ignores. It asks for the folder's permissions now.
- A tab put together in the moment before its files' summaries were finished said that they were, and wasn't told when they
  were, so its exact statistics could stay away.
- **Derive… from a channel such as "Phase A"**: the ready-made expressions put the name in twice, inside itself, when it
  had a lone A, B or X in it, so they had to be typed.

### For developers
- `just fuzz decode hdf5` fuzzes the HDF5 path, with the C library built for it.
- The Python wheels carry the viewer (about 3 MB more): `just viewer` before building them.

## 1.0.1

The first release: the whole design in [`docs/design.md`](https://github.com/rafyarvelo/tlmbench/blob/main/docs/design.md). What follows is what it can do, by area;
[`docs/developers/features.md`](https://github.com/rafyarvelo/tlmbench/blob/main/docs/developers/features.md)
lists every requirement with the test that shows it.

### Opening data
- CSV and TSV (delimiter, units and time column detected; an import dialog remembered for files with the same header;
  text columns of up to 256 values as labelled channels), Parquet, HDF5 and MATLAB `.mat` (v5, v7 and v7.3), the
  self-describing `.tlm` format, fixed-width binary records and packet files (sync word, length, checksum, zstd, LZ4 or gzip payloads) described by a TOML descriptor or
  made with its form, and decoder plugins.
- Each file is read once, at disk speed, into a cache outside the data folder: a read-only folder or network share
  works as well as a local disk, and nothing is written beside the data.
- Files open from the system: `.tlm` by default, CSV, TSV, Parquet, HDF5 and MAT offered under Open With; a drop on
  the window.

### Reading data
- Pan and zoom over billions of samples, every pixel column drawn from its exact minimum and maximum (no spike hidden
  at any zoom); a coarse first frame that the exact one replaces; gaps shown as gaps.
- Panes in rows and columns (split, duplicate, drag, close with Undo); an overview strip; Box zoom, Pan, Cursors, Back,
  Fit and End; values at the pointer; cursors A and B with Measure; Play with speed and an A–B loop.
- Tables with sort, filter and Apply to charts; XY panes; Spectrum and Stats panes; Gauges with built-in
  widgets and your own (SVG or code).
- ⌘Z and ⇧⌘Z (Ctrl+Z, Ctrl+Shift+Z) for every layout change; a native menu bar; every setting kept.

### Analysis
- Derived channels from expressions and recipes; channel display, limits with shading, missing values, value labels.
- Events: added by hand, read from the file, or raised by rules and checks; categories and filters.
- Rules and checks with reports, on one file, every file of a tab, a folder (Run on folder…) or live data; the Report
  tab with pass rates and trends; `tlmbench check` in CI with exit codes.

### Several files
- Recordings on one timeline in one tab, each in a numbered slot, lined up by Align starts, Same clock, an offset, sync
  points, event matching, cross-correlation, a time channel or an alignment plugin. Tables and XY across files.

### Live
- Serial, TCP, UDP, a growing CSV or `.tlm`, or a recording replayed: triggers, live checks, several sources in one
  tab, Reconnect, recording to a folder you choose.

### Sharing and exporting
- A folder's `.tlmbench/` holds layouts, check sets, recipes, events, widgets, icons and decoders as small files ready
  for git; Share… writes only what changed; a read-only folder offers Export instead.
- Data export to CSV, Parquet, Arrow, HDF5 and MAT; images; HTML exports (a folder or one file, Full or Light) that open
  from any static host or file share with the app's own viewer.

### Windows and the browser
- Several windows on one core; drag a tab out; link the time view across windows; browser access to the running app.
- Browser-only mode: the same UI with the core in WebAssembly, opening CSV, Parquet, MAT (v5 and v7), `.tlm`, descriptor and packet
  files and WASM decoder plugins in a tab, with nothing leaving the machine.

### Plugins
- WASM decoders, payload decoders and alignment estimators in a sandbox (no files, network, environment or clock; a
  time and memory limit per call), from `cargo generate` templates; native decoders that stay off until turned on.

### Command line and Python
- `tlmbench`: info, query (view, stats), record, check, convert, export html, and more, over the same core and cache.
- `pip install tlmbench`: open, read into NumPy or Arrow, view, stats, check and export from Python.

### Install
- macOS (universal `.dmg`), Windows (installer, `.msi`, portable zip), Linux (`.deb`, AppImage), the CLI on its own for
  five platforms and as a container image, Python wheels, the browser-only site; `SHA256SUMS` and build-provenance
  attestations for every file. See [`docs/install.md`](https://github.com/rafyarvelo/tlmbench/blob/main/docs/install.md).

### Before you install
- Installers are not signed by a paid certificate: on macOS, the first open needs System Settings › Privacy & Security
  › Open Anyway (macOS 15 and later) or right-click › Open (macOS 14 and earlier); on Windows, SmartScreen asks once.
  [Installing](https://github.com/rafyarvelo/tlmbench/blob/main/docs/install.md) has the steps.
- Tested by hand on macOS (Apple silicon) and Windows. On Linux the automated tests and the install checks pass; no
  one has run the release test by hand there.

### Since 1.0.0

1.0.0 was published on PyPI only.

- A tab comes back with the panes it had when one of them plots a derived channel or another file's channel. It came back
  with starter charts, and the next change to a pane replaced the layout it had kept.
- The bar above a table wraps in a narrow pane. With two files and both cursors, its text could fill the pane and hide the
  rows.
- Python: `convert` makes the output folder if it's missing.
- Security: the HDF5 library is updated to 0.15.5. With the one before, opening a damaged or malicious HDF5 or MAT v7.3 file
  could corrupt memory and run code ([RUSTSEC-2026-0719](https://rustsec.org/advisories/RUSTSEC-2026-0719)); 1.0.0 has it.

## 1.0.0

Published on PyPI and as a container image, not as a GitHub release: everything listed under 1.0.1 but its fixes.

### Since 1.0.0-rc.11

#### Changed

- No limits are guessed from a channel's name any more. The starting limits for common channels (battery and cell
  voltage, ESC temperature, current, rpm, GPS, roll and pitch) painted good data red: a 4-cell `battery_v` read as an
  empty 6-cell pack. A channel has the limits you or its folder give it.
- Share starts every row only you have at **Leave**: nothing is shared until you pick it (it started them at Share).
- In Rules & checks a click on the selected row goes to its first violation again (it deselected the row); a row with
  one violation has no ▲ ▼. A double-click on a file's row in the Report's grid opens it.
- While Play runs, gauges, tiles and readouts follow the playhead even with the pointer resting on a chart.

#### Fixed

- The check editor kept every key typed in an expression. With no file open, a row turned into Lists as soon as its
  text was complete and lost the rest: `max(signal) < 10` was saved as `max(signal) < 1`. Lists also shows a row's
  channel when no open file has it, instead of a blank list.
- Stats and Measure over the view follow the view during playback; they waited for it to stop moving.
- A duration rounds before it carries: Stats read "00:04:60.0" for 4 min 59.97 s.
- Search settings looks through every section, so "cache" finds the Cache section; it said no setting matched, and a
  search left the sections it didn't look through on screen.
- When a connection fails, the Connect dialog shows why just above its buttons. The message was at the end of the form,
  below the visible part in a short window, so Connect seemed to do nothing.
- A damaged file whose times jump by more than about 292 years and then go backwards could have its rows placed out of
  order. They now stay in file order.
- An HTML export now draws as the app did: it carries each exported channel's limits, name, colour, line, unit and
  decimals, and its value labels. The viewer showed none of yours, and its own decimals.
- A channel's values show the same decimals each time its file opens. They came from whichever view drew it first, so a
  reading could show 59.99 one day and 59.990 the next; now they come from the whole file's range.
- The tank gauge cut off the first digit of a value such as 33.96. Its number is now at the right of the tile.
- Values and Stats panes no longer show "coarse": a coarse view of a chart that the pane once was stayed with it.

## 1.0.0-rc.11

**New**

- The Report's folder run has Stop: no more files start, and the report keeps the files done so far.
- A failed summary check (one number) goes to where its number comes from when you click it: a `max` or `min`'s
  sample, the longest gap, the moment of `first_time` or `last_time`. Its result says when. `tlmbench check`'s JSON
  has it as `at`.

**Fixed**

- Explorer: a Shift-click on channels picked nothing under a filter that matched the file's name (which shows every
  channel); a range is now the rows shown. It also starts from the channel whose box you ticked last, and with nothing
  to start from it selects that channel. Ctrl+A picks the rows shown.
- Rules & checks' + Rule opens Event rules with a new rule ready to fill in. It opened an empty set (a second Event
  rules), and the row added there was a check.
- A folder run (and `tlmbench check`) no longer opens files none of its sets is for: they are listed as not for this
  file without being read.
- A recording over about 4 KB a row (2,000 channels, or a CSV of 600 columns) with more than one build block failed to
  build its summaries, as "the cache entry is damaged", every time, so its charts never drew. The release test's
  `wide-10G.bin` has that shape.
- A logger that restarts no longer piles every boot after the first up at one instant. Where the time goes back (an
  uptime back at 0, a clock at 2000 until GPS sets it), the rows from there follow the ones before, one usual interval
  later, keeping their spacing, until the file's own time passes them again. Still flagged, never reordered. CSV,
  Parquet, HDF5 and MAT caches and packet indexes are built again once.
- Rows left out for a time that is missing or doesn't parse, damaged packets and packets of a type the descriptor
  doesn't name now say so in the file's notes; they were counted but never shown.
- One cell that isn't a number (such as `#VALUE!`) in a CSV's first 10,000 rows no longer turns a column of numbers into
  text (and, with many different values, leaves it out): 99% must parse, the rest read as missing, and a note names the
  first.
- `tlmbench cache build` builds every packet type of a file, or the one `--type` names; it refused the file.
- Packet files build their summaries 13 to 32 times faster (50M zstd records: 49 s to 3 s): the gap scan decoded a packet for each record's time, and
  each packet made a new Zstandard context.

**For developers**

- A guide to writing decoders, one worked example per tier (`docs/developers/decoder-plugins.md`, `examples/decoders/`), checked in CI.
- `tlmbench-gen --stress` writes files that push the readers (many rows, 2,000 channels, no time, restarts, mixed and damaged packets): `just gen-stress`, then `just stress-read` times the CLI over them.
- The release test plan has a guided runner (`just testplan-runner mac`) and a list of which items automated tests already cover (`docs/release/test-plan-auto.toml`).

**Under the hood**

- The WebAssembly runtime for plugins is wasmtime 50.0.5, for three security advisories published Dec 17
  (RUSTSEC-2026-0691, -0692 and -0693 in 50.0.4).

## 1.0.0-rc.10

**New**

- The top bar's ⋯ has Every pane as ▸: Chart and values, Values, Gauges, Stats, Spectrum or Checks for every pane
  with channels. Charts, Tables and Both bring back panes that all show one of those views.
- A rule can be First only: it marks just the first stretch where its condition holds (`first_only = true` in the
  set's file; `tlmbench check` and live checks follow it).
- A check set can name the files it is for: Only files named in the editor, `files = ["flight-*.csv"]` in its file.
  A folder of mixed recordings no longer fills the Report grid and `tlmbench check` with "Can't run": a set runs
  only on its files, and one that runs on every file with its channels leaves out the files where none of its checks
  can run. The grid says not for this file, `tlmbench check` lists those sets under each file, and pass rates count
  the files each set ran on.
- A table's filter takes `changed`: only the rows where the value differs from the row before, so a slow channel's
  held repeats are left out (also `tlmbench query rows --filter`; Save as rule writes `delta(x) != 0`).
- `first_time(cond)` and `last_time(cond)`: when a condition first and last held, in seconds from the start (with
  `present(x)`, a channel's own ends), for checks such as `first_time(armed) < 30`.
- Dropout checks in every file format: `longest_gap(x)`, `gaps(x, seconds)` and `pct_present(x)`, with `time(x)`,
  `gap(x)` and `present(x)` for your own (expressions could read time only from a CSV column named `time`). In a check
  with a When they look only inside it.
- Export to HTML's Folder has a Size limit (MB) of its own, 250 to start and remembered, as the command line's
  `--budget`.
- The `.tlmbench/` reference describes layouts (`views/*.tlmview.json`), generated from the app's own types, and
  Working with an agent has a prompt that writes one.

**Changed**

- A layout's tab leads with the layout's name: the file's name after it is smaller and gives up its room first.
- A check that compares one number (`mean(x) < 10`) reads the recording once, not twice, and a failing check finds
  its worst value in the same pass: on a 10 GB file, three rows take 6 s where they took 12.
- A wide table scrolls more smoothly in the Mac app: with 773 channels, scrolling 60 rows a frame misses about 1% of
  frames (was 7%), each row laid out on its own.

## 1.0.0-rc.9

**New**

- Explorer's selection bar has a One pane each icon for two or more channels: a chart each, in a grid, in a row or
  stacked, as Settings › Files › One pane each picks (in a grid to start with). Remove is an icon there now, so the
  bar keeps one row, and Derive… is the ƒ of Explorer's header.
- The start page lists recent folders, each opening in Explorer with its session; one that is gone says so and can
  be removed.
- Browser-only mode has the import dialog: a CSV or MAT file asks how to read it the first time its columns are seen,
  and the choices are kept in the browser by its header (Import settings… changes them, Settings › Import profiles
  lists them). A folder's `channels.toml` was already used there; the manual now says so.
- Browser-only mode makes derived channels and a channel's scale, offset and missing values, as the app does: Derive…,
  the recipe library (kept in the browser; Recipes and profiles… lists, exports and imports it) and the channel
  settings' Scale, Offset, Treat as missing, Valid from, Valid to and Missing when.
- A layout's tab names its file after the layout ("compare · flight-2.csv"), and its tooltip (the file's path) no
  longer retires.
- A Checks pane's right-click has Collapse all and Expand all.
- Explorer: in a tab of several files the tab's own row acts on every file's channels; a file's row under it, on
  that file's.
- The User Manual's cover has the app's icon.
- A reference page lists every key of every `.tlmbench/` file (check sets, recipes, `channels.toml`, categories,
  alignment, import profiles, descriptors, widgets, events, time maps) with its type and default, generated from the
  source. The developers guide has a page for working with a coding agent, with prompts to copy for checks, channel
  settings, recipes, import profiles, descriptors, plugins, CI and Python.

**Fixed**

- Reopening a folder whose tab of several files has lost a file: the note naming it ("gps.tlm isn't where it was…")
  disappeared at once, cleared after the session was restored, or was replaced by a plainer one; it now stays, and the
  app doesn't try the missing file again for its other tabs.
- Gate 3's sender keeps its schedule on the system clock when it writes a start stamp, so a long run no longer reads
  the gap between the raw and system clocks as display latency.
- In a tab of several files, Apply to charts by any file's column left the other files' charts whole: every file
  now leaves out its samples in the time of the rows it hides (the app and HTML exports).
- A Report cell of a set that didn't run on its file opened it with the set under "Not running on this file": the
  set now runs there, so Rules & checks shows the Report's result (a note's Undo takes it back).
- Start page › Live recordings reopened a recording with starter charts: it opens with the charts its live tab had.
- Gauges grew and shrank with their pane: each keeps its Size setting, and the pane's width changes how many fit in a
  row.
- A click on a set's or group's ▸ in a Checks pane (and in Rules & checks) missed: a full-width heading shrank when
  pressed and moved it from under the pointer.
- Add to this tab was greyed for a file open in a tab of its own.
- A check tile's name cut short had no tooltip, and a Gauges pane of check tiles only said "Empty pane".
- Play pressed again after Stop at paused on an event could pause on that event again.
- The charts' band of a table's rows could go to a table whose rows came in late instead of the table scrolled last.
- The checks badge on a tab that wasn't in front opened Rules & checks on the file in front: it now brings its own
  tab to the front first (and Explorer's badge opens its file).
- A shared or saved layout kept its panes' widths but not their heights: a chart's, or a Values, Stats, Checks, Gauges
  or XY pane's height dragged to fit now comes with it.
- A shortcut pressed while the window was starting (⌘O before the app had loaded) did nothing: it now runs once the
  app is in.
- ← → on a focused width grip, and ↑ ↓ on a height grip, also panned or zoomed the charts: they only resize now.
- A check result read back from the cache could differ in its last digit from the one computed (the time a When
  held, 12497.300000000001 s read back as 12497.3 s): numbers now read back exactly.
- A check whose When turned on and off very often (every few samples, over millions of samples) took minutes, and a
  live check of it slowed as the file grew: both now take time in proportion to the file.

**Changed**

- A shared view, or Open with layout ▸, on a file that has no tab of its own opens in one tab, the layout's: the file
  no longer opens in a tab of its own first and draws its own layout while the layout loads.
- `tlmbench check` (and Run checks in the app) runs a set's rows together and reads a file's blocks ahead in
  parallel, decodes each block once for all the channels it reads, and takes the rows through the file together a
  stretch at a time: three rows over a 10 GB file that isn't in memory take 7 s, were 192 s; same results.
- A live tab draws a sample about 21 ms after it arrives (42 ms at the 95th percentile, with the screen's refresh), was
  37 to 58 ms (61 at the 95th).
- A Gauges pane brings its cards up to a new reading in less time (60 cards on screen: 2.6 ms a frame, was 3.4 ms):
  a card's value no longer looks its channel up among all the channels.
- `tlmbench convert --resample` picks its samples in parallel stretches: all 20 channels of a 10 GB file in 12 to 15 s,
  was 27 s; same output.

## 1.0.0-rc.8

**New**

- A Stats pane view: Count, Min, Max, Mean, Std and Missing for each of a pane's channels, exact, over the whole file,
  the view or A–B; a min or max says where and a click puts cursor A there; in HTML exports.
- A Values tile or a Gauges card can show one statistic instead of the value (Min, Max, Mean, Std, Count, Missing over
  the whole file, the view or A–B; the value at A or B; the A–B change), kept with the layout.
- Check tiles in a Gauges pane: one check's verdict, key number and violations; a click goes to the first violation; an
  HTML export shows each as it was when exported.
- Open each with layout: right-click several selected files in Explorer › Open each with layout ▸ a layout opens one tab per
  file, each laid out with it (more than 8 files ask first).
- A file's right-click in Explorer has One pane each ▸ (stacked, in a row, in a grid) for all its channels.
- The Export menu has Share with this folder… too.

**Changed**

- Starter charts leave out the time column (a channel too since rc.6), which charted time against time.
- A value axis with long labels (0.0000152, -10.000) widens the left margin for every pane, so the labels no longer
  run past the pane's edge and through the selected pane's bar.
- Derive's name follows Start from until you type one: Custom expression names it "<channel> derived" (it kept the
  last template's name, often "<channel> delta"), and a name you typed stays when the template changes.
- Disabled fields look disabled everywhere; the width grip between panes takes Tab and ← →; focus stays inside an open
  dialog; the channel editor's title gives the unit in force; Save image leaves the selection out and says Saving…; a
  second file's row in Explorer keeps its name readable; with reduced motion the table still marks the column it went to.
- The import dialog speaks of arrays for HDF5 and MAT files (not columns and a header), says "1 value", dims every field
  of a left-out array, and Derive's import-profile option names the arrays.
- A click on a table row places no cursor (no other pane does it); A and B over a row, or on the row with focus, and
  the row's right-click menu still do.
- Values and Gauges panes leave out the line saying where they read (the toolbar says it).
- The import dialog's offer of a similar file's settings names the profile and the columns only one of them has.
- With no file open, your layouts say "open a file first"; a layout shared in the folder opens from the start page.
- HDF5 and MAT exports write times from the start as seconds (`time_s` in HDF5, `time` in MAT) when Times as is Exact,
  as MATLAB and h5py users read them; dates stay int64 nanoseconds.
- Settings' cache size follows what the cache gains while Settings shows.
- A folder's colours in `channels.toml` and `categories.toml` must be `#rrggbb` or a palette slot 1 to 8; a file with any
  other colour is reported as a problem and left out (security review).

**Fixed**

- A MATLAB v7.3 `.mat` file (and an HDF5 file with a user block) opens again: the import dialog looked for its HDF5
  signature too early in the file and said it was "not an HDF5 or MAT file" (since rc.6).
- A window that opened while another changed a setting could miss the change and then undo it: a window now follows
  the others before it starts, and saves only the settings it changed.
- `tlmbench info` on an HDF5 or MAT file gives each left-out array its own reason once ("gain (1 value, not 600)",
  "pilot (text)"); it added "(text)" after the whole list and said "1 values".

- Share, Rules and checks, Derive and Connect scroll between their header and buttons in a short window: Share's
  list didn't scroll at all, so its buttons could be out of reach.
- Compare and Open together follow the folder's alignment rule: Compare lined every pair up at their starts, and a
  pair opened together before the rule kept its old default (the app's default is no longer kept as a time map).
- An HDF5 or MAT file reopened with other import settings uses them: it kept the old settings' timeline, failed, and
  offered "Describe flight.mat" as if it were an unknown binary file. A CSV, Parquet, HDF5 or MAT file that fails to
  open now says why.
- Share… no longer offers your copy of a subfolder's descriptor to a folder above it (it wrote a second copy beside
  nothing it decodes); share it from the folder that holds it, or from the descriptor form.
- A disabled text button looks disabled in every dialog (Share's Apply looked clickable after sharing).

**Under the hood**

- Dependencies updated for security advisories, among them the WebAssembly runtime for plugins (wasmtime 50.0.4).
- The licence notices and the software bill of materials list the IBM Plex fonts (SIL OFL 1.1) and the Svelte
  runtime bundled into the interface, and every build carries the fonts' licence next to them.
- CI checks every link in the documentation.

## 1.0.0-rc.7

- File playback of a CSV whose time column is named `time` connects again (rc.6 said the field appears twice).
- A MAT file with impossible dimensions is refused with a message instead of stopping the reader (found by fuzzing).
- Derive…'s **Files with this import profile** is offered for HDF5 and MAT files too, as for a CSV.
- The import profiles' notes name HDF5 and MAT arrays as well as CSV headers.
- The manual, the install guide and the developers guide were checked against the app, section by section, and
  corrected where they had fallen behind (HDF5 and MAT throughout, menus, shortcuts, the browser builds' limits).
- The release's install tests also check that each installer carries the manual.

## 1.0.0-rc.6

- A CSV's time column is also a channel, on by default ("Also keep it as a channel" in the import dialog), so a GPS
  time can be used for Time channel alignment, a check or an expression; ISO dates read as seconds since 1970. A
  descriptor's time field is one too, unless the descriptor says `channel = false`. Caches rebuild once.
- HDF5 and MATLAB files open: `.h5`/`.hdf5`, and `.mat` from v5 to v7.3. The numeric arrays of the most common length
  become channels (a matrix gives one per column), a time-named one is the time, units come from a `unit` attribute.
  The browser builds read MAT v5 and v7. The app, the command line and Python alike.
- The first time an HDF5 or MAT file opens, the import dialog asks as it does for a CSV: which array is the time (and its
  unit) or what rate to assume, and each array's name, unit and whether to read it. The choices are saved for files
  with the same arrays; Import settings… changes them.
- Save the view as an image saves the whole layout, the panes scrolled out of view too.
- A folder can share what its channels mean and how they look: `.tlmbench/channels.toml` gives units, decimals, value
  labels, warn and alarm limits, colours and line styles by channel name. The folder's limits, labels, units and
  decimals win while it is open (Use mine instead in the channel editor); your colours and lines win over its. The
  command line's `check` and Python read its labels and limits.
- A folder can share how new pairs of its files line up: `.tlmbench/alignment.toml` (Use for new files in this folder
  in the Alignment section).
- The descriptor form says when the folder's copy of a descriptor changed after you saved yours, with Use the folder's.
- Connect with nothing listening: with Reconnect on, the tab opens at once and waits; with it off, the dialog says
  "nothing is listening" within about 3 s.
- Dropping a pane on a pane partly scrolled out of view lands where the box shows.
- Help › Third-party licences opens the notices installed with the app; the Python wheels carry the licences too.
- A tab of several files with derived channels comes back whole: a recipe made from one file's channels is that file's
  own (it applies when the file opens alone too), a tab saved as a layout keeps its files, and Share… carries the
  recipes a view plots. The Recipes list has Add to this file.
- Open together asks about CSVs it hasn't seen before, and its first layout is a starter's (eight channels at most).
- Gauges and Values panes resize with a height grip.
- One pane each: stacked, in a row (side by side, four at most a row) or in a grid; over 16 panes a note asks first.
  A grip between two panes of a row shares the row's width (double-click: equal widths).
- Tables: the band on the charts that marks a table's rows is one table's (the selected one), moves with its table, and
  pointing at it says whose rows it is; a click selects that table.
- Gauges, Values panes and tables show small numbers with at least three significant digits.
- Windows and Linux: File › Exit (Ctrl+Q) quits with every window kept for the next run.
- An HTML export's viewer offers no Close.
- `THIRD_PARTY_LICENSES.md` includes the HDF5 library's licence (built in for MAT and HDF5 export).

## 1.0.0-rc.5

The fifth release candidate and the v1.0.0 candidate: wide files open fast, live data is recorded raw, decoder plugins
work on live streams and in Python, and fixes from testing rc.4 on Windows. A pre-release; the Python package is not
published to PyPI. Windows builds are not publisher-signed ([how to check a download](docs/code-signing-policy.md)).

- Wide files: a file of 773 channels shows its first pane in under a second, at 58 MB and at 10 GB; closing a pane
  takes about 0.2 s, where rc.4 froze the window for seconds. The cache keeps a file's summaries in one file, a first
  view comes from them alone, and a 10 GB file no longer stalls while it is read.
- A new file opens with a few starter charts (at most three panes); Settings › Files can open it as one table instead,
  at twice a table's height.
- Tables: scrolling never waits; rows not read yet are blank, and a slow read says "Reading the table…".
- Masks belong to a tab: two tabs on one file can leave out different samples at once.
- Live: every recording is raw, the bytes as received, with a copy of its descriptor. Serial, UDP and TCP streams can
  be decoded by a decoder plugin, and plugins can follow a file still being written. `tlmbench record --plugin`.
- Python: `tlmbench.open()` takes `plugins=` and `native_plugins=`, and reads the same plugins folder as the CLI.
- Cache: a size limit and "Keep the newest file's cache over the limit" in Settings, shared with the CLI and Python.
- Explorer: Move to a category… for several channels moves them all; Show in Finder on files and folders; a click on
  a category selects its channels; One pane each for several channels.
- Panes: a grip to drag a pane; Clear all channels in the pane menu. Layout tabs: Pin to the top bar.
- Charts: each y axis shows its channels' unit (Settings › Show units on axes). Measure shows small numbers.
- Fixes from the Windows test plan: the table's Time filter, folder events, the descriptor form's record size, the
  checks pane, a menu over a chart scrolling instead of zooming, and feedback for any command over half a second.
- The manual opens with [How it fits together](docs/manual/00-how-it-fits-together.md), with diagrams.

## 1.0.0-rc.4

The fourth release candidate: fixes from testing rc.3 on macOS, the owner's decisions of Nov 28 and 29, and the last
parts of the design that were missing. A pre-release; the Python package is not published to PyPI.

- The stack of panes has a scroll bar you can see and drag.
- Checks: a check's editor has Set as limit, which writes its threshold as the channel's limit.
- The Report runs several check sets at once (the Sets menu): each set's groups side by side, a file's result the worst
  of its sets', the CSV with a `set` column. A wide grid scrolls sideways with the file names and the header in place.
- Recipes kept for files with an import profile reach every open tab of that profile when saved.
- Right-click menus wherever there are actions: a chart's plot (cursors at the pointer, a marker, Fit, Back, then the
  pane's menu), a gauge, a table's column header, an event, a channel folded into a pane's +N list; the window shows
  no Reload menu of its own.
- Save the view as an image draws the panes as laid out, every kind of view included.
- Gauges: when a frame of widgets would take over 4 ms, the widgets on screen update in turns (half each frame).
- Live: while following, only the newest buckets are sent and appended to what each pane holds.
- The Checks pane keeps its own height and scrolls; a set or a group folds to one line with its counts, and with no
  channels it says "Every check". In Rules & checks a check's right-click moves it to another set, with Undo.
- Windows: the installers put the command line on PATH (setup.exe for you, the .msi for every user) and the uninstalls
  take it off.
- Fixes: a tab of several files kept saying "Reading 0%"; a menu click and its shortcut together ran a command twice;
  a table's ▲ ▼ restarted from the top after a while; Gauges' Range… showed ranges two ways; an HTML export's viewer
  offered marker and rule buttons that did nothing; browser-only mode offered exports and channel settings it can't do
  (the manual's browser chapter lists what the browser builds leave out); a double-click on a plot fits again; files in
  browser-only mode stayed at "Reading 0%", and its Reset app… failed; the descriptor form's + Add field could rename
  another field; a relative time before the start read "+-5 s" in the command line's output.
- Tests: golden output for the command line and Python, golden images of the charts, and the app's self-test in its
  real window on macOS, Windows and Linux in CI.
- [System requirements](docs/install.md#system-requirements), and a software bill of materials
  (`TelemetryBench-<version>-sbom.cdx.json`) with each release.

## 1.0.0-rc.3

The third release candidate: fixes to the browser builds (browser-only mode and HTML exports), found on a phone. A
pre-release; the Python package is not published to PyPI.

- Browser-only mode: Gauges, XY and Spectrum panes work (Gauges stayed at "reading…", XY drew empty axes, Spectrum
  asked to zoom out).
- Browser-only mode and HTML exports: tables sort and filter, ▲ ▼ step through the matches, and Apply to charts hides
  what a filter leaves out, also while Locked (they did nothing).
- Readouts: over a view of more than a day, a time says its date (a daily file read `00:00:00 → 00:00:00`).
- Settings ends with the version (`TelemetryBench 1.0.0-rc.3`), so a page on a static host says which build it is.

## 1.0.0-rc.2

The second release candidate: fixes from testing rc.1 on macOS, and from the test coverage work. A pre-release; the
Python package is not published to PyPI.

- Panes: Add pane and New pane (back in ⋯ › All panes) add below the selected pane, and so does every "new chart" or
  "new table" (the selection bar, the Explorer, a table's columns, a check's row).
- Explorer: the selected channel row, the open file's row and a category row show add, new chart and new table (and
  remove, for a plotted channel) when pointed at, over the end of the row so a long name keeps its width.
- Layouts: Delete layout in a tab's ▾ menu works (it did nothing).
- XY: the wheel and trackpad zoom as much as they move (it was far too fast on a trackpad); XY and Spectrum panes
  repaint at once when the theme changes.
- Play: Loop A–B turned on while playing outside A–B goes there at once (it needed a pause).
- Help › Install command-line tool…: the line to add to PATH is shown in a dialog with Copy, until closed.
- Derived channels: a recipe with a channel of another file in the tab is computed on its own file's samples (one at a
  higher rate failed it, and one starting later shifted it).
- CSV: a time column a saved import profile picks without a unit takes its header's unit (a `stamp [ms]` column was
  read in seconds).

## 1.0.0-rc.1

The first release candidate of 1.0.0, for testing: everything listed under 1.0.0 above. It is a pre-release; the
Python package is not published to PyPI.

- Installers are not signed by a paid certificate: on macOS, the first open needs System Settings › Privacy & Security
  › Open Anyway (macOS 15 and later) or right-click › Open (macOS 14 and earlier); on Windows, SmartScreen asks once.
  [Installing](https://github.com/rafyarvelo/tlmbench/blob/main/docs/install.md) has the steps.
- Tested on macOS (Apple silicon). On Windows and Linux the automated tests and the install checks pass; checks in
  a real window are still to do.
