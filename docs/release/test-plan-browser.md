# Release test plan: the browser

The browser builds of TelemetryBench, tested by hand: browser-only mode (the app in a tab, the core in WebAssembly), the
HTML export viewer, and the copy on GitHub Pages. The main plan (`test-plan.md`) is for the installed app; its 10.3,
11.3 and 11.4 are the only browser items there, and this plan replaces them in depth.

After `Result:` write **P** (pass) or **F** (fail); add a few words only for an F. Skip an item that doesn't apply by
writing **–**.

What the browser builds leave out on purpose is listed in the manual, `docs/manual/18-browser-only.md`, "What the browser
builds don't do" (the one list): a control left out there is expected to be missing, not an F.

**Browsers:** (which, and their versions)
**Release:** (e.g. 1.0.0)

## 0. Before you start

- The test data: `python3 tools/testdata/make.py` (from the release's source, or the repo) writes `tlmbench-testdata/`.
  Part A uses `flights/`, `other/` and `browser/` from it. A CSV of daily values (dates in the time column, a year or
  more) is useful for A2.6; any one will do, e.g. a price history.
- Browsers: one Chromium browser (Chrome or Edge: the only ones with the folder picker), Safari, Firefox, and a phone
  (Safari on iOS or Chrome on Android).
- Part A serves the release's `tlmbench-<version>-browser-site.zip` from this machine:
  unzip it into a folder, then `python3 -m http.server 8000` in that folder and open `http://localhost:8000`.

## A. Local: the browser-only site served from this machine

### A1. Opening files

**A1.1** The start page shows **Open recording…**; in Chromium also **Open folder…**; in Safari and Firefox it says once
that this browser can't open folders. No Live in the rail; Layouts, Rules & checks and Events are there. Result:

**A1.2** Open recording… › `flights/flight-1.csv`: the import dialog asks how to read it, as in the app;
rename a column there and press Open. Charts appear with that name, the tab is named after the file, and no pane stays at
"Reading 0%". Open another file with the same columns: it opens without asking. Result:

**A1.3** Drop `browser/bench.tlm` on the page: it opens in a tab of its own. Result:

**A1.4** Open a Parquet file from `browser/`: it opens (the Parquet reader loads the first time). Result:

**A1.5** Reload the page: the files that were open come back, without the import dialog. Result:

**A1.6** Settings › Clear cache, reload: the files have to be chosen again. Settings ends with this release's version.
Result:

**A1.7** Open recording… › `browser/flight.mat` (a MATLAB v7 file): channels `log.time`, `log.altitude`
and `log.battery_v`, timed by `log.time` (60 s), as in the app; the status line notes "left out: pilot (text), gain…".
Result:

**A1.8** Open an HDF5 or MAT v7.3 file (the main plan's 14.18 writes both from the app): the page says
they open in the app and it reads MAT v5 and v7 files; nothing else happens. Result:

### A2. Looking at data

**A2.1** Chart: pan, zoom (wheel, trackpad, + −), Fit; cursors A and B with their readouts. Result:

**A2.2** Table (a pane's view menu › Table): rows page smoothly; click a column to sort, again to reverse; a filter
(`> 13` on `battery_v`) leaves only those rows, and ▲ ▼ step through the matches. Result:

**A2.3** Gauges: each channel's widget shows its value at the end of the view, and follows when the view moves. Result:

**A2.4** XY: a pane with two channels (e.g. altitude and speed) as XY draws the points; box zoom, double-click to fit. Result:

**A2.5** Spectrum: names each channel's peak. Result:

**A2.6** The time range at the top on the daily CSV: dates and times (`2023-01-03 00:00:00 → …`), not
`00:00:00 → 00:00:00`. Result:

**A2.7** Light and dark (Settings): readable in both; the charts, gauges and XY follow at once. Result:

**A2.8** Add `?renderer=2d` to the address and reload: the same charts, drawn without WebGL. Result:

**A2.9** Derived channels: pick `battery_v`, click **ƒ** in the selection bar, type `battery_v * 1000`
(a mistake such as `battery_v *` is named under the field), name it `mV`, choose **Any file that has these channels**,
**Add and plot**: a ƒ `mV` channel is added and drawn, 1000 times the volts. Open another file with `battery_v`: it has
`mV` too. Explorer's **⋯** › **Recipes and profiles…** lists it; **Export…** shows its text. Result:

**A2.10** Scale and missing values: right-click a channel › **Display…**, set **Scale** `2`: the trace doubles, and
`mV` follows. Set **Valid to** below the channel's top: those samples become gaps, Explorer's row shows ⌀ and the count,
and Measure says how much is missing between the cursors. **Missing when** `nope > 1` is named as a mistake; clear the
fields and the channel is as it was. Result:

**A2.11** A table's **Summary**, whole file: the numbers match the app's. Result:

### A3. Folders (Chromium only)

**A3.1** Open folder… › `tlmbench-testdata/flights`: Explorer lists the files read-only; the folder's widgets and event
categories are used. Result:

**A3.2** Reload: the folder is remembered, and the browser asks for permission again. Result:

**A3.3** Open folder… › `other/`, open `bench.bin`: it opens through the folder's descriptor (shown as shared in the
descriptor form). Result:

**A3.4** Nothing was written in the folder (look in it, and in its `.tlmbench/`). Result:

**A3.5** With `flights` open: Rules & checks lists the folder's set; open `flight-bad.csv`: the battery check fails, as in the app. **Run on folder…** gives the
Report; reload: it is still there. Result:

**A3.6** Layouts lists the folder's view beside yours; open it. **Save as…** keeps your own; **Export file…** downloads it; drop that file on a page with
no folder open: it opens. Result:

**A3.7** Select `flight-1.csv` and `flight-2.csv` › **Open together**: Align starts, Cross-correlation on `altitude`; reload: they are lined up as left. Result:

**A3.8** Events: the folder's Takeoff and Hard turn show as **Shared**; add a marker, reload: it is there; **Export your events** downloads a `.toml`. Result:

### A4. Plugins

**A4.1** Settings › Plugins › Add plugin…, choose a `.wasm` decoder plugin: it's listed, and a file it names opens through
it. Remove takes it away. Result:

**A4.2** A folder that shares plugins: they wait for your OK; once trusted, a file they name opens. A native plugin is
listed as needing the app. Result:

### A5. Other browsers

**A5.1** Safari: A1.2–A1.5 and A2.1–A2.5. Result:

**A5.2** Firefox: the same. Result:

## B. HTML exports (the viewer)

Made in the installed app: Export to HTML of a file with a chart, a table, gauges and an XY pane (Light, one file; then
Full, a folder).

**B1** Open the one-file `.html` by double-click (from disk): it opens Locked, the panes as they were exported. Result:

**B2** Pan and zoom after Unlock; cursors work while Locked. Result:

**B3** Table: sort and filter work, Locked or not. Result:

**B4** Gauges and XY show their values and points. Result:

**B5** The Full export's folder, served (`python3 -m http.server` in it) and opened in Safari and Firefox too. Result:

## C. GitHub Pages (the published copy)

The Pages copy is deployed by hand from `main` after a release or a candidate (the workflow can't deploy from a tag): it
shows the last one deployed (the end of Settings says which version it is: `TelemetryBench 1.0.0-…`).

**C1** The README's links open: User Manual, Try it in your browser, A sample export. Result:

**C2** Try it in your browser: the start page loads over HTTPS, with no errors in the browser's console; Settings ends
with the version you expect. Result:

**C3** Open a CSV from this machine and from the phone's files: it opens and draws. Result:

**C4** On the phone, upright and sideways: the bars fit, menus open, panes scroll, a chart pans and pinch-zooms.
Result:

**C5** A2.2–A2.6 on the phone. Result:

**C6** The sample export: opens Locked, its charts, table and gauges draw. Result:

**C7** The manual: chapters and pictures load; its links to the app and the sample work. Result:
