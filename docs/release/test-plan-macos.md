# Release test plan: macOS

One pass per OS, on the release candidate's installers. Each item is a short thing to do and what should happen. After
`Result:` write **P** (pass) or **F** (fail); add a few words only for an F.

This is the macOS copy of `test-plan.md` (written by `tools/testplan.py`, which keeps the results): fill it
in and hand it back.
The agent fixes every F, ranked, and the next release candidate follows.

To go through it one item at a time: `just testplan-runner mac` (or `win`, `linux`) writes a page to open in a
browser. It shows each item with the automated tests that already cover it and what only you can judge
(`test-plan-auto.toml`), and can show just the items that need you. Save results file, then `just testplan-apply mac
FILE` writes them into your copy.

**OS:** macOS Sonoma 14.3.1 (MacBook Air M1) **Version:** 1.0.0-rc.11 **Date:** 2026-12-21 **Screen:** Retina

## 0. Before you start

1. Download from the release candidate's page (Releases, marked Pre-release): the app for this OS and `SHA256SUMS`.
   `docs/install.md` names the file for each OS.
2. Get the test data script, `make.py`, and run it. It needs Python 3.9 or newer (`python3 --version`; macOS has
   it). In Terminal:
   ```
   cd ~ && curl -fsSLO https://raw.githubusercontent.com/rafyarvelo/tlmbench/main/tools/testdata/make.py
   python3 make.py big       # (everything, with the 400 MB file for section 9; without "big", the rest only)
   ```
   If it says `pyarrow isn't installed`, item 2.6 has no Parquet file: run `python3 -m pip install pyarrow` and
   `python3 make.py big` again.
   It writes `tlmbench-testdata` in your home folder: `flights/` (four flight CSVs and a `.tlmbench/` with a check set, a layout,
   widgets and events), `other/` (`bench.bin` with its descriptor, `modes.csv`), `browser/` (`bench.tlm`, Parquet files,
   `flight.mat`), `wide/` (`wide-58M.bin`, 773 channels) and `big/`. Running it again writes the same files. A pass of
   an earlier candidate: run it again, as rc.6 added `browser/flight.mat`.

## 1. Install and first open

**1.1** Check the download: put `SHA256SUMS` in the same folder as the installer, then follow `docs/install.md`,
"Checking a download" (`shasum -a 256 -c SHA256SUMS --ignore-missing` in Terminal). The installer's line says OK. Result:

**1.2** Open the `.dmg`, drag TelemetryBench to Applications, open it. The first open needs one extra step:
Privacy & Security › Open Anyway (macOS 15+), right-click › Open (macOS 14 and earlier), or in Terminal
`xattr -dr com.apple.quarantine /Applications/TelemetryBench.app` (any version). Write which one you used in
the note. After that it opens with no warning. Result: Note (which way): Pass, downloaded via gh CLI wi

**1.7** The start page shows; Help › User manual opens the PDF manual; Help › Online manual opens a browser page.
Result: P rc.11: the PDF manual opens (112 pages); the Online manual wasn't checked this time. (rc.8: Pass, should the PDF cover page have the app icon? Also have the agent do an audit to make sure the manual is up to date with the latest changes and screenshots)

**1.8** About TelemetryBench (the app menu) shows the version, MIT OR Apache-2.0, and
says THIRD_PARTY_LICENSES.md is installed with the app and that Help › Third-party licences opens it. Result: P rc.11 (rc.8: Pass)

**1.9** Help › Install command-line tool…, then in a new terminal `tlmbench --version` prints the version. (If it says
the folder isn't on PATH, use Copy the line, add it as it says, open a new terminal.) Result: Pass

## 2. Opening files

**2.1** Open folder… › `tlmbench-testdata/flights`. The Explorer lists the files; the folder's widgets and layout are
available. (Rules & checks says to open a recording first: its check set shows in 2.2.) Result: Pass

**2.2** Open `flight-1.csv`. The import dialog shows the columns with time detected; open it. Charts appear, and
nothing new is written in `flights/` (look in the folder). Rules & checks lists the folder's "Flight limits"; the
events "Takeoff" and "Hard turn" come from the folder too (`flights/.tlmbench/events/flight-1.toml`, which
`make.py` writes). Result: P rc.11 (rc.8: Pass)

**2.3** Open `flight-2.csv`: the dialog doesn't ask again (same header). Result: Pass

**2.4** Open `other/bench.bin` with Open recording…: it opens through its folder's descriptor (altitude, battery, armed).
Result: Pass

**2.5** Open `other/modes.csv`: `mode` shows its words (IDLE, TAXI, CLIMB…) on the chart axis and in values. Result: Pass

**2.6** Open `browser/bench.tlm` and a Parquet file from `browser/`. Both open. Result: Pass

**2.7** With the app closed, double-click `bench.tlm` in the file manager: the app opens it, in front. Again while it
runs: a tab of its own. Result: P rc.11 (rc.8: Pass)

**2.8** Right-click `flight-1.csv` › Open With: TelemetryBench is offered (and isn't the default). Result: P rc.11 (rc.8: Pass)

**2.9** Drag `flight-gap.csv`, then the `flights` folder, from the file manager onto the window: the file opens; the
folder opens as Open folder… does. Result: P rc.11 (rc.8: Pass)

**2.10** Open the `flights` folder in Explorer. Click the folder's ⋯ › **Refresh**, and straight away double-click
`flight-2.csv`. Do it three times, quickly. Each double-click opens the file (or shows its tab): none is lost. (A UI
test lost one on CI, Nov 25; this checks whether a person can.) Result: Pass

**2.11** Right-click `other/bench.bin` in Explorer › Format descriptor…. Click **+ Add field**: the new field's name is
selected; type `extra` and press Tab. That field is named `extra`, and no other field changed. Result: Pass

## 3. Looking at data

**3.1** On `flight-1.csv`: wheel-zoom, drag to pan, Box zoom, Back, Fit. Each works and the time range updates.
Result: P rc.11 (rc.8: Pass)

**3.2** Point at a chart: values at the pointer. Place cursors A and B, open Measure: Δt, Δy, min, max, mean.
Result: Pass

**3.3** `flight-gap.csv`: the 30 s hole is a gap in the line, not a straight line across. Result: Pass

**3.4** Play: the playhead moves; change the speed; set an A–B loop. Result: Pass

**3.5** Add a Table pane: sort by a column (its ▾ menu); type `> 15` in the filter box under battery_v's header; step
through the matches (▲ ▼ in the row that appears under the table's bar); tick **Apply to charts** at that row's right. The
charts leave out the other rows (hatched along the bottom, a "Filtered · N rows hidden" chip).
Result: Pass

**3.6** Add an XY pane: altitude against speed. Result: Pass

**3.7** Light and dark (Settings): everything readable in both; text crisp. Result: F rc.11: a tank gauge cut off the first digit of its value (33.96), both themes. Fixed for 1.0.0. (rc.8: Pass)

**3.8** Select a pane, then click a channel in the Explorer and point at it: icons appear at the row's end over the
name (add, chart, table; × too if it's plotted). The chart icon opens it in a new pane right below the selected pane;
so does Add pane, and the selection bar's Chart. Point at a category and at the open file: the same icons. (Added Nov
25 for your 3.5 note.) Result: Pass

**3.9** Masks per tab: open `flight-1.csv`, then make a second tab on the same file (**+** at the end of the tab strip ›
Empty layout…, name it, and add a Table pane of battery_v there). In tab 1's table, filter battery_v `> 15` and tick
**Apply to charts**; tab 2's charts stay whole. Filter tab 2 differently: each tab keeps its own. Quit and reopen the
app: each tab's filter is still there. Result: Pass

**3.10** Measure: a channel with small values (derive `battery_v / 1000000`, unit V) and two cursors: Δ, Min, Max,
Mean show numbers (in e-notation if tiny), not 0. Result: Pass

## 4. Panes and layout

**4.1** Drag a channel from the Explorer onto a pane, onto a pane's left and right edges, and between panes. An outline
shows where it lands, and it lands there. Result: P rc.11 (rc.8: Pass)

**4.2** In a pane of two channels, drag one chip to the pane's own left edge, then (another time) its right edge: the
channel moves to a new pane on that side. Hold Option while dropping: it's copied instead.
Result: P rc.11: the move to the left edge; the Option-drag copy wasn't checked. (rc.8: Pass)

**4.3** Make one pane on top, two side by side, one at the bottom. Close the left one of the pair: the right one widens
in its row. ⌘Z: the pair is back side by side. Same with the right one. Result: Pass

**4.4** Drag three channels onto categories in the Explorer one after another, close a pane in between; ⌘Z four times
steps back through each, ⇧⌘Z redoes. Result: Pass

**4.5** Save the layout (Save as…), rename it, ⌘Z (the name comes back), delete it, ⌘Z (it's back). Result: Pass

**4.6** Layouts: right-click a layout › Pin to the top bar; its button opens it; right-click the button › Unpin.
Result: Pass

**4.7** Settings › Quiet interface on: pane headers show only the view menu and ⋯ until you point at them. Should it be
on by default? Write yes or no in the note. Result: Note (yes/no): Pass, no - keep off by default

**4.8** Quit and reopen: the tabs, the layout and the settings are as you left them. Result: F rc.11: after quit and reopen, values showed 3 decimals where they had shown 2. Fixed for 1.0.0 (decimals from the whole file). (rc.8: Pass)

**4.9** Add panes until they don't all fit: a scroll bar shows at the right of the panes without scrolling first; drag
it to scroll. The wheel over a chart still zooms the chart. Result: P rc.11 (rc.8: Pass)

**4.10** Narrow the window until a pane's header shows "+N". Click it: point at a channel in the list and click its ×;
right-click another › Take out of this pane. Each leaves the pane. Result: Pass

**4.11** Right-click a chart's plot: a menu with the time there (Set cursor A here, Marker here, Fit…) and the
pane's items. Right-click a gauge, a table's column header, an event in the Events list: each has its own menu. Nowhere
does the system's menu with Reload show (a text field still offers Cut, Copy, Paste). Result: Pass

**4.12** Hover a pane's header: a grip appears at its left; drag it to move the pane (hold ⌥/Ctrl to copy). Right-click
a layout tab › Pin; its button appears in the top bar. Each chart's y axis shows the unit (Settings › Show units on
axes turns it off). Result: Pass

**4.13** Settings › Cache shows the cache's size and its limit. Under the limit there is nothing to trim, so first open
big files until it shows more than 1 GB (`wide/wide-10G.bin` adds about 550 MB, `big/` more), then set the limit to
1 GB: the size drops to about 1 GB, keeping the newest file's cache (the setting under it). Then close every file and
Clear cache: the size drops to almost nothing (an open file keeps its own). Result: Maybe Fail? After opening wide-10G.bin the cache still showed 551 MB. It looks like it didn't change after opening several files. Note changing the limit did make it say 551 MB of 1.0 GB

## 5. Channels, events, checks

**5.1** Click a chip › Display: change colour, line width, dashed, steps. The chart follows. Result: – rc.11, partly: heavy and steps seen; dashes not judged at full zoom. (rc.8: Pass)

**5.2** Limits: give `battery_v` a warn at 13 and an alarm at 12: dashed lines, yellow and red shading. Result: – rc.11, partly: limits set; the lines were below the autoscaled range, so not seen. (rc.8: Pass)

**5.3** Derive a channel: `speed * 3.6`, unit km/h. It appears and plots. With `flight-2.csv` open in another tab, derive
one more for "Files with this import profile": it appears in `flight-2.csv`'s tab too, without opening it again. Result: Pass

**5.4** Events: add an event by hand; the flight-1 events from the folder (Takeoff, Hard turn) show with a tag saying
they're from the folder, and say why they can't be edited. Result: Pass

**5.5** Open `flight-bad.csv`. Rules & checks › the folder's "Flight limits": the battery check fails (✗), the others
pass. Result: Pass

**5.6** Rules & checks › Run on folder… › Run: the Report tab opens with each file's result; Pass rates and trends,
sort by pass rate, click a point: that file opens. Quit and reopen: the Report tab is back. Result: Pass

**5.7** Edit a check set: + New category… asks for a name in the app's dialog and picks it; Delete set asks first and
No keeps it. Result: Pass

**5.8** Edit "Flight limits": on the battery check (`battery_v > …`), click **Set as limit**. The row says the limit is set;
the battery_v chart shows its alarm line at that number. Result: Pass

**5.9** In the Report tab, Sets ▾: tick a second set. Both show side by side (each set over its groups); Run again;
Results as CSV… has a set column. Untick one: the other shows alone. Result: Most Pass, but Fail because when clicking on a check from a newly added set from the Report tab it correctly opened the file tab and set focus to the "Rules & Checks" sidebar but the selected check was under "Not running on this file" and offered Run here. Why does it need to be run again if the report already ran it?

**5.10** Make a Checks pane (a pane's view menu › Checks) with no channels: its header says "Every check". It keeps its
height and scrolls (drag the grip under it to resize); click a set's or a group's heading: it folds to one line with its
counts, and stays folded after switching tabs and back. Result: Pass, although you have to click on the name and not the "▸". It could benefit from a "Collapse all" and "Expand all" in the right click menu of the checks pane.

**5.11** In Rules & checks, right-click a check › Move to set ▸ › another set: it moves there (and runs there); the
note's Undo puts it back where it was. Result: Pass

**5.12** Explorer: pick three channels (⌘/Ctrl-click), right-click › Move to a category…, name one: all three move,
not only the first. ⌘Z / Ctrl+Z puts them back. Result: Pass

## 6. Two files in one tab

**6.1** Right-click `flight-2.csv` › Add to this tab (with flight-1 open): channels read `name·2`; Alignment offers
Align starts, Same clock, Offset, Cross-correlation… Pick Align starts. Result: Pass, but I had to close the flight-2.csv tab first because "Add to this tab" was disabled until then, is that expected?

**6.2** A Table with a channel from each file: sort and filter by the second file's column. Result: Fail, note that the "flight-1 + flight-2" selected row actions in the file explorer only add channels from flight-1. It should probably add from both files or all files if more than 2. Also the individual file subtrees should have actions to open panes from just their files in a combined tab. The main reason for the fail is that filtering on file 2's channels didn't show a gap on the charts, it only showed in file 1.

**6.3** An XY of file 1's channel against file 2's: a line on the shared timeline. Result: Pass

## 7. Widgets and gauges

**7.1** A Gauges pane: add widgets; ⋯ › Range… asks for "min, max" in the app's dialog and the widget follows.
Result: Pass, but maybe unrelated fail the gauges are now doing a weird inconsistent resize when resizing panes. Are they supposed to resize? I thought they were fixed size with preset options?

**7.2** The folder's code widget asks before it runs (trust); after Run widgets from this folder it draws. Result: Pass

**7.3** Your widgets ▸ › New or edit widgets…: add an SVG and a code widget, rename one, add an input, Duplicate,
Delete, Edit as JSON and back, Save; the preview follows. Result: Pass

**7.4** Settings › Icons: paste an SVG; a preview shows. Result: Pass

**7.5** In `flights`, select every channel of `flight-1.csv` and make one Gauges pane of them (selection bar › Gauges),
as tall as the window. Press Play, then move the pointer over a chart beside it: every widget you can see keeps
moving with the time, none stays behind; stop: they all show the same time. Scroll the pane: the widgets that come
into view show that time too. Result: Pass

## 8. Live

**8.1** In a terminal: `python3 make.py send`. In the app: Connect › TCP, `127.0.0.1:5555`, descriptor
`other/.tlmbench/decoders/bench.toml`, Reconnect on, Connect. The strip says LIVE, charts follow. Result: Pass. But related request, when a source is stopped, should it offer an option to reconnect

**8.2** Scroll back, then press End: it follows live again. Result: Pass

**8.3** Stop the sender (Ctrl+C) and start it again: RECONNECTING, then LIVE; the chart goes on from the new start.
Result: Pass

**8.4** Live tail: `python3 make.py grow live.csv` in a terminal, open `live.csv` as a growing file: it follows. Result: Pass, but had to make a manual fix to grow.py. Got this error in the first try:

python grow.py live.csv
  File "grow.py", line 6
    with open(path, "w", encoding="utf-8", newline="
                                                   ^
SyntaxError: EOL while scanning string literal

**8.5** Add a live check (battery above 12 V): it shows its state as data arrives. Result: Pass, but FAIL because check trees are n

**8.6** While following (8.1), watch the right end of each chart for a minute: the line runs on without breaks, steps,
or doubled stretches. Zoom in with the wheel, then End: it follows again at the new zoom, the line still whole.
Result: Pass

**8.7** Live, recorded raw: run `make.py send`, Connect › TCP `127.0.0.1:5555` with the `bench.toml` descriptor, then
Disconnect after a few seconds. In the recordings folder the session holds `source-1.bin` (the bytes as sent) and
`.tlmbench/decoders/source-1.toml`; Start page › Live recordings reopens it with the same charts. Result: Fail. The recording opened but not with the same charts. Was I supposed to save or something?

## 9. Big file

**9.1** Open `big/big-100M.tlm`: hatching while it builds, then the full chart; zoom in to single samples smoothly.
Result: P rc.11 (rc.8: Pass)

**9.2** The spikes (every 0.25 s) stay visible at every zoom. Result: P rc.11

Items 9.3–9.7 use `wide/wide-58M.bin`: 773 f64 channels behind a 51,803-byte header, read through
`wide/.tlmbench/decoders/wide.toml` (the shape that opened slowly in rc.4).

**9.3** Settings › Files opened for the first time: **Starter charts** (the default). Open folder › `wide/` and open
`wide-58M.bin`: a few charts (at most three panes) draw in under about a second, with "Opening…" on its tab until then.
The window never stops responding. Result: P rc.11: starter charts in under a second. (rc.8: Pass)

**9.4** Settings › Files opened for the first time › **One table**, then open the file in a new tab: one table of every
channel, twice a pane's usual height, in about a second. Scroll it fast down and across with the wheel and by dragging
the scroll bar: the window never freezes. Rows not read yet are blank for a moment, then fill; a slow read says
"Reading the table…" in the status line. Set the setting back to Starter charts. Result: P rc.11: 773 channels, fast scrolling fills at once. (rc.8: scrolling up and down is fairly responsive. Scrolling through columns is kinda slow)

**9.5** With four or five panes open on the wide file, close a pane (its ⋯ › Close, or ✕): it goes at once, not after
seconds. ⌘Z / Ctrl+Z brings it back at once. Result: Pass

**9.6** *(optional, with `make.py wide10g`, needs 11 GB free)* Open `wide/wide-10G.bin`: the first pane draws within a
few seconds, a progress line shows while it reads, and you can zoom and scroll while it does. Reopen it: it draws at
once. Result: Pass, first paint took like 5 seconds, but it did show that it was drawing. Reopen was nearly instant.

**9.7** A build slow enough to watch: quit the app, start it from a terminal with `TLMBENCH_SLOW_BUILD=200` set
(macOS: `TLMBENCH_SLOW_BUILD=200 /Applications/TelemetryBench.app/Contents/MacOS/tlmbench-app`), open a file it hasn't
opened before: the hatching and the progress line show while it builds, then the full chart. Result:

## 10. Sharing and exports

**10.1** Share… on `flight-1.csv`'s tab: it writes only what changed into `flights/.tlmbench/`. Result: Pass

**10.2** Export data: CSV and Parquet of two channels over a span. The files open in another tool. Result: – rc.11, partly: CSV and Parquet written (6,000 rows, 5 channels); not opened in another tool. (rc.8: Pass)

**10.3** Export to HTML (Light, one file): open the `.html` in a browser by double-click: the viewer opens Locked,
Unlock lets you rearrange. Its Events panel lists the events with no + Marker at A, + Range A–B or Rules…. Result: P rc.11: opens Locked in Safari. Findings fixed for 1.0.0: the viewer used built-in limits, not the app's; "coarse" on Values and Stats panes; the gauge clip. (rc.8: Pass)

**10.4** Make Gauges beside a chart, and a chart below both. Save image (PNG): the image looks like the panes on screen,
the layout and every view (the Gauges too), each pane's header included. Then add panes until the stack scrolls, scroll
halfway and save again (PNG, then SVG): the image holds every pane, the ones out of view too, with their traces; the
stack stays where you scrolled it (new in rc.6). Result: P rc.11 (rc.8: Pass)

**10.5** Export `wide/wide-58M.bin` as HTML (Light) and open it beside the app on the same file, both zoomed out on the
same spiky channel: the viewer draws the same min/max band and line as the app. Result: Pass

**10.6** Read-only: `hdiutil create -srcfolder ~/tlmbench-testdata/flights -format UDRO ro.dmg`, open it, Open
folder… on the mounted volume, open a file. The tab menu says the folder is read-only and offers Export file… instead
of Share. Result: P rc.11: read-only tab, Export file, no Share. (rc.8: Pass)

## 11. Windows and the browser

The browser builds have a plan of their own, `test-plan-browser.md` (served locally, HTML exports, and the copy on
GitHub Pages); 11.3 and 11.4 here are its quick check.

**11.1** Drag a tab out of the window: a new window; drag it back onto the first window's tab strip. Result: P rc.11 (rc.8: Pass)

**11.2** Two windows, quit (macOS: ⌘Q; Windows and Linux: File › Exit or Ctrl+Q), reopen: both come back where they
were. Result: P rc.11 (rc.8: Pass)

**11.3** Browser-only: unpack `tlmbench-…-browser-site.zip`, serve it (`python3 -m http.server` in that folder), open
`http://localhost:8000`, open `browser/bench.tlm` and a CSV. They open in the tab. Result:

**11.4** In that browser page add `?renderer=2d` to the address and reload: the same charts, drawn without WebGL.
Result: Pass

**11.5** Two windows: close one, then the last one with its close button (not Quit): the app quits. Start it again:
the last window comes back where it was (one closed by hand is forgotten; Quit keeps every window, 11.2; owner, Dec
14). Result: P rc.11 (rc.8: Fail, only one came back. But I'm probably OK with that behavior since since the "File > Exit" works to close all windows)

## 12. The command line

**12.1** `tlmbench info flights/flight-1.csv` lists the channels. Result: All Pass

**12.2** `tlmbench check flights/ --set "Flight limits"`: exit code 1 (flight-bad fails); the report names it.
Result: All Pass

**12.3** `tlmbench convert flights/flight-1.csv --to parquet --out out/`: writes the file. Result: All Pass

**12.4** `tlmbench info browser/flight.mat`, then `tlmbench convert flights/flight-1.csv --to hdf5 --out out/` and
`tlmbench info out/flight-1.h5`: both list their channels with the time. `tlmbench inspect browser/flight.mat` prints
its arrays with their lengths (`gain` is 1 long) and `"format": "MAT"`. Result: All Pass

## 13. Look and feel, last

**13.1** Walk the app once more in light and dark: start page, Explorer, a few panes, a dialog, Settings, the Report
tab. Anything clipped, blurry, misaligned or off: list it in the note. Result: F rc.11: the tank gauge clip (see 3.7). Fixed for 1.0.0.

**13.2** Turn on Reduce motion (System Settings › Accessibility › Display): zooms and menus don't animate. Result: Pass

**13.3** *(for the manual, on a Mac)* Two screenshots the headless run can't take: the native menu bar with the View menu open
(`docs/manual/15-keyboard-and-mouse.md`, now showing the ⋯ menu), and two real windows side by side with the time view
linked (`docs/manual/13-windows.md`, now two page shots joined). Take them with `just app-shot` or ⇧⌘4 into
`docs/images/manual/shortcuts-menu.png` and `windows-two.png`, same file as the manual's other shots (`flight-1.csv` from
`tools/testdata/make.py`). Result:

**13.4** Open a pane's view menu: the checked row (the pane's current view) is highlighted across the menu's full
width. Result: P rc.11

## 14. New in rc.6: do these first

rc.6 carries the fixes from testing rc.5 on Windows and the features added on Dec 3 and Dec 6. If nothing here or in the
sections above fails badly, its build becomes v1.0.0. Do this section first, then the rest from 1.1. Most items say
how to reach the new thing step by step; anything that doesn't match the words here is worth an F with a note.

**A tab of several files keeps its derived channels** (rc.5's data loss)

**14.1** Open folder › `flights`. Select `flight-1.csv` and `flight-2.csv` (⌘/Ctrl-click), right-click › Open
together. Right-click `altitude` in Explorer › Derive…: expression `altitude * 3.28`, name `alt_ft`, Applies to
**This file only**, **Add and plot**. Derive `kmh` = `speed·2 * 3.6` from `speed·2` the same way. Export to HTML (Light, one file) and close the window (or quit).
Reopen the app: the tab of both files comes back with `alt_ft` and `kmh` plotted. Result: Pass. As an unrelated note it would be helpful to change the name of derived channel when the user has not edited it yet and changes the "Start from" dropdown. Right now the name is always "<name> delta" and that's annoying when not using delta. Pick a better default for the other options

**14.2** Close that tab, open `flight-1.csv` alone: `alt_ft` is there (a "this file" recipe follows the file). Open
Explorer's folder ⋯ › Recipes and profiles…: with `flight-2.csv` in front, `kmh`'s row has **Add to this file**, which
adds the channel to it. Result: Pass

**14.3** Open both together again, Save the layout (Save as…), then Share… (the folder's ⋯ menu): the layout's row
and the two recipes it plots are offered; Share them. Quit, rename `flight-2.csv` to `flight-2-x.csv`, open the app:
a note says "flight-2.csv isn't where it was, so its tab of 2 files didn't open", with **Open flight-1.csv**, which opens
it with `alt_ft`. Quit, rename the file back. Result: Pass. but an interesting difference between "Your Layouts" and "Shared in this folder" is that the folder layouts open the files automatically and the "your layouts" require the user to open files first. It makes sense to me because the main layouts can be applied to any files with the same import profile (right?) but maybe a user might think it's a bug. Should consider if this is OK or needs to be addressed. Also FAIL on an unrelated test where selecting flight-1.csv and flight-2.csv and doing "Open with Layout" only opens the last selected file which feels like a bug when multiple files are selected.

**CSVs, Open together, descriptors**

**14.4** Copy `flights/flight-gap.csv` to `flights/flight-t.csv`, open the copy in a text editor and change the first
line's `time` to `t`; save. Open `flight-t.csv`: the import dialog's Time column has **Also keep it as a channel**,
ticked. Open: `t` is in Explorer as a channel and can be
plotted; untick it (right-click the file › Import settings…) and it goes. Result: Pass, but raises a question... what happens if I have a file with the same header that I want to have a different import profile for? How do I handle that?

**14.5** Right-click `other/bench.bin` › Format descriptor…: the time field's **Also keep it as a channel** is ticked;
the file opens with the time as a channel too. Cancel without saving. Result: Pass

**14.6** Make two more copies as in 14.4 with new headers: `flight-u.csv` (`temp` changed to `temp_c`) and
`flight-v.csv` (`speed` changed to `spd`). Select `flight-1.csv`, `flight-2.csv`, `flight-bad.csv`, `flight-u.csv` and
`flight-v.csv` (⌘/Ctrl-click) › Open together: the import dialog asks about each new header, one at a time, before the
tab opens. The first layout has eight channels at most (a few panes), not a pane for every channel. Result: Pass. but the "Use the settings of a similar file?" option don't show what file or give the user any information to help their decision.

**14.7** In that tab, Explorer shows each file as a row that folds; inside each, its channels are grouped by category
as for one file (Show categories on). Delete the three copies afterwards (`make.py` doesn't). Each category folds on its own; Collapse all and Expand all reach them; the
filter box finds channels inside them. Result: Pass

**Panes**

**14.8** Select six channels in Explorer, right-click › **One pane each, in a row**: two rows of three side by side.
⌘Z / Ctrl+Z, then **One pane each, in a grid**: about √6 across, left to right then down. Undo, then **One pane each,
stacked**: one under another. Each is one undo step. Result: Pass

**14.9** In a row of panes, point at the gap between two: a grip shows; drag it: the widths change (not below about
200 px). Double-click the grip: equal widths again. Close a pane of the row: the others keep their proportions. Quit
and reopen: the widths are kept. Result: Pass

**14.10** Open `wide/wide-58M.bin`, select every channel (click the first, ⇧-click the last), right-click › One pane
each, stacked: a note asks first (over 16 panes). Go on: the panes appear in a few seconds at most, and scrolling the
stack draws panes as they come near; the window never stops responding. Write how long it took in the note. Result:
Note (seconds): Pass... sort of, it took about a second for coarse and maybe 12 seconds in total for the coarse to go away but it's not a valid test because there is a build running on the mac right now. Note this would have been easier if there was "one pane each" options for all channels in the file rows right click menu instead of having to shift click all the channels

**14.11** A Gauges pane and a Values pane each have a height grip under them, like a chart's: drag to resize, and the
height is kept on reopen (rc.5's 7.5 F). Result: Maybe Pass? The panes have a height grip and are resizeable but the actual value / gauges widgets are fixed height, is that expected? Also the "at the pointer" and "at the end of the view" text label in the gauges is redundant with what's shown in the toolbar, I don't think it's necessary.

**14.12** Add panes until the stack scrolls, scroll halfway down, and drag a chip onto a pane that is partly above the
top edge: the drop outline appears over the part you can see, and the drop lands where the outline was (above, beside,
below or into the pane). Result: Pass

**14.13** A Table pane beside a chart: scroll the table; a blue band on the chart marks the rows in view. Point at the
band: a small tag "Pane N · rows" appears and the table's pane is outlined; click the tag: that table is selected and
scrolled into view. With two tables, only one band shows (the selected table's, else the last scrolled). Close the
table, change it to a chart, switch tab: the band goes each time. Result: Pass. An unrelated request to remove the setting of Cursor A when left clicking a table row. It already works with right click and when pressing "a" or "b" on the keyboard, the left click is mostly just inconsistent with other panes and annoying

**Alignment and the folder's settings**

**14.14** Open `flight-1.csv`, right-click `flight-2.csv` › Add to this tab. Select flight-2's row in Explorer: in its
Alignment section pick **Same clock**, then click **Use for new files in this folder** (it then reads **Stop using for
new files**). Add `flight-gap.csv` to the tab: its Alignment says "From your rule for new files in this folder" and uses
Same clock, with no Keep or Undo to answer. Share… offers **Alignment of new files**; Share it: `flights/.tlmbench/
alignment.toml` appears. Then click **Stop using for new files** and delete that file again. Result: Fail. Works for "Add to this tab" but not for "Open Together" or "Compare". Also after sharing the "Share configuration" dialog shows "Apply" and allows the user to keep just clicking it over and over again.

**14.15** Channels shared by the folder. On `flight-1.csv`, battery_v's chip › Display: give it colour 5; Limits: warn
at or below 14. Share… offers **Channel units, limits and looks**; Share it: `flights/.tlmbench/channels.toml` lists
battery_v. Open that file in a text editor and change `warn_low = 14.0` to `warn_low = 15.0`; save. In the app, open
the folder again (Open folder… › `flights`): battery_v's Limits tab shows 15, greyed, with "From the folder's
channels.toml" and **Use mine instead**; the chart's warn line is at 15. Click **Use mine instead**: your 14 applies
and the boxes can be edited; **Use the folder's** goes back to 15. On the Display tab, colour 5 is still yours. Last,
delete `channels.toml` and open the folder again (later items expect no file there). Result: Pass

**14.16** Right-click `other/bench.bin` › Format descriptor…, change a field's unit, **Save** (your copy). In a text editor
change something in `other/.tlmbench/decoders/bench.toml` (e.g. a field's unit) and save. Open the form again: it says
"The folder's bench.toml changed since you saved yours", with **Show the folder's** and **Use the folder's**; Use the
folder's drops your copy and the folder's opens the file. Run `make.py` again afterwards to restore the file. Result: Pass, but an interesting edge case where I opened "~/tlmbench-testdata" and the app found "~/tlmbench-testdata/other/.tlmbench/decoders/bench.toml" and correctly showed the diffs but saving wrote to "./.tlmbench/decoders/bench.toml"

**New formats and the licences**

**14.17** Open `browser/flight.mat`. The import dialog shows first (new in rc.6): "600 samples · 4 arrays · MAT file",
**Time array** `log.time` in seconds, **As recorded 10 Hz**, and `gain` marked "Left out: 1 values, not 600". Choose
**Type › Skip** for `log.altitude`, type `volts` as the Name of `log.battery_v`, and click **Open**: channels `log.time`
and `volts`, timed by `log.time` (60 s). The status line notes "left out: pilot (text), gain (1 values, not 600)".
Open `flight.mat` again from Explorer in a new window or after closing its tab: no dialog, the same channels. Right-click
it in Explorer › **Import settings…**: the dialog again with your choices; set **Time array** to None and
**No time: assume** 100 Hz, Open: the file reopens with 6 s of samples. Result: Fail, doing this on first open works. But modifying the import settings in the right click menu after the first open creates a second "Describe flight.mat" dialog that incorrectly treats the file as a fixed width binary format expecting a toml descriptor.

**14.18** Export data on `flight-1.csv` to **HDF5** and to **MAT**. Open each exported file in the app (Open recording…):
the import dialog shows with the export's time as the **Time array**; click **Open**: the same channels and times as the CSV. (With MATLAB or Python's h5py at hand, the files also load there.) Result: Fail - The export unconditionally changes the time to nanoseconds. Is that required? Also unrelated note that with "~/tlmbench-testdata" open, exporting files to "flights" subdirectory were never caught by the apps file watcher even after multiple refreshes. The only way to get the new parquet file to show up was to open the "flights" folder directly.

**14.19** Help › Third-party licences opens `THIRD_PARTY_LICENSES.md` (in a text viewer or the file manager); it
includes the HDF5 library's licence. Result: P rc.11 (rc.8: Pass)

**Live**

**14.21** Connect with nothing listening: with `make.py send` *not* running, Connect › TCP `127.0.0.1:5555`, descriptor
`bench.toml`, **Reconnect automatically** ticked: the tab opens at once, RECONNECTING. Now start `python3 make.py send`:
within a few seconds it goes LIVE and data draws. Stop the sender. Connect again with Reconnect unticked: within about
3 s the dialog says "nothing is listening at 127.0.0.1:5555" and no tab opens. Result: Pass

**14.22** Retest rc.5's open items on Windows: **2.6** (the Parquet file: run `py -m pip install pyarrow`, then `make.py`
again), **3.9** (masks per tab, with the second tab as written there), **10.4** (Save image). Write the result on each
item there. Result:

## 15. New in rc.8: do these first

rc.8 has the six UI findings from Dec 11, the four v1 additions (Stats pane, stat tiles, check tile, Open each with
layout) and three fixes from the rc.7 pass. Do this section first, then the rest from 1.1. Anything that doesn't match
the words here is worth an F with a note.

**The six UI findings**

**15.1** Make a folder's channels.toml as in 14.15 (Share on `flights`, battery_v with a unit and a warn limit), then open
the folder again and open the channel editor on battery_v. Its Unit and Limits boxes are dimmed, not like boxes you
can type in, and the "Use mine instead" button is not. Click **Use mine instead**: the boxes look normal again. Open
Settings and the import dialog too: no disabled box looks editable. Delete `channels.toml` afterwards. Result: Pass

**15.2** Open `flight-1.csv`; on a pane, ⋯ › **Split right**, so two panes sit side by side. Press Tab until the grip
between them has the focus ring and its accent line (it comes after the left pane's own controls), then ← and →: the two
widths change by a step each press, and the grip's tip says "Drag or use ← → to resize the panes either side". Result: Pass (sort of), it works but the arrow keys left and right still move the charts while resizing panes. The up and down arrows resize the panes and also zoom the charts

**15.3** Open a CSV with no import settings yet (or a file's right-click › Import settings…): with the import dialog
open, press Tab many times (and Shift+Tab): the focus goes round inside the dialog and never to the rail or panes behind
it. Cancel it. Click a channel's chip to open the channel editor and do the same, then Export › Export to HTML…. Result: Pass

**15.4** With the folder's `channels.toml` from 15.1 giving battery_v a unit different from the recorded one, open
the channel editor on battery_v: its title shows the unit in force (the folder's) once, not the recorded unit
twice ("rpm rpm"). Result: Pass

**15.5** Select a pane (its bar shows the accent line), then Save the view as an image…: while it works the button says
**Saving…**. Open the PNG: no accent bar or selection outline on any pane. Result: Pass

**15.6** Select `flight-1.csv` and `flight-2.csv` (⌘/Ctrl-click), right-click › **Open together**. In Explorer, point at
the second file's row under the tab: its name stays readable, the alignment word ("same clock") gives way first with …,
and **Make primary** stays on one line. Narrow the Explorer to check. Result: Pass

**Stats pane**

**15.7** Open `flight-1.csv`. In a pane's view menu choose **Stats**. The pane lists its channels, with Count, Min,
Max, Mean, Std and Missing across, and a footer with the span and its length ("In view · 00:03:20.0"). Switch the toggle between **Whole
file**, **In view** (zoom the chart: the numbers change) and **A–B**: it is greyed until both cursors are placed
(press A and B on the chart), then it shows the numbers between them. Result: Pass

**15.8** In the Stats pane, point at a Min or Max number: a tip says "At <time> · click to put cursor A there". Click it:
cursor A moves there on the charts. Result: Pass

**15.9** Choose **Whole file** and Save the layout, then close the tab and open the layout: the pane and its toggle come back as left.
Export to HTML (Light, one file) and open it in a browser: the Stats pane is there, with the same numbers and the
toggle working. Result: cPass / HTML export: Pass

**Stat tiles**

**15.10** Open a Values pane (or Gauges) on `flight-1.csv`. Point at a tile and click its ⋯ (or right-click the tile;
on a Gauges card, its ⋯): under **Show** pick **Max**. The tile says "Max · in view" and shows that channel's maximum,
with "at <time>" under it; click it: cursor A goes there. Set **Show** to **Mean** and **Over**
to **In view**, then zoom: the number follows the view. **Show** › **Value** goes back to the live value. Result:

**15.11** Make a "summary" layout: a Values pane with tiles for `speed`, `altitude` and `battery_v` showing Min, Max and
Mean (set each tile's ⋯ › Show and Over). Save it as "summary". Open `flight-2.csv` and then the layout "summary": the tiles
show that file's numbers. In an HTML export the tiles show the same. Result: Pass, but when opening the same layout for 2 different files there is no indication which file the tab belongs to in a tooltip or anywhere obvious / HTML export: Pass

**Check tile**

**15.12** Open `flight-bad.csv`. In a Gauges pane, the pane's ⋯ › **Add check tile ▸** and pick "Battery above 12 V" from
"Flight limits". The tile shows the check's name, a verdict (✗ and a danger-coloured border), a key number such as
"min 11.1 · limit 12.0", and the violation count, how long and when the first was. Click it: the view goes to the first violation, as
in the Checks pane. Point at it: its × takes it out. Result: Pass, but the fixed tile size often truncates the check name and there is no tooltip. The Pane also shows the "Empty Pane. Drag a channel here" note when there are check tiles but no actual channels... which feels like a bug.

**15.13** Do the same on `flight-1.csv`: the tile's verdict is ✓ and its border the pass colour. Result: Pass, but same issue where the name is truncated with no tooltip

**15.14** From Rules & checks, drag "Temperature under 50" onto a Gauges pane (`flight-bad.csv`): a check tile is added. Save the layout,
close the tab and open the layout again: the check tiles are back. Result: Pass

**Open each with layout**

**15.15** Save a layout on `flight-1.csv` (a few panes, e.g. battery_v and temp; Save as… "compare"). In Explorer select
`flight-1.csv`, `flight-2.csv` and `flight-bad.csv` (⌘-click or Ctrl-click), then right-click one of the three: the menu
offers **Open**, **Open together** and **Open each with layout ▸**. Choose the last, then **compare** (your layouts are
listed under "Your layouts", the folder's shared ones under "Shared in this folder"; **Back** returns). Three tabs open,
one per file, each named "compare" and laid out the same, each showing its own file's data, and the selection clears.
(Open together would give one tab; this gives three.) A file that already has a "compare" tab is not opened again. Result: Pass, but still need a tooltip or something to differentiate the tabs

**15.16** Select nine or more files (the four flights, `flight-gap.csv` and copies of a file), right-click › **Open each
with layout ▸** › a layout. The app asks **Open 9 tabs?** ("Open each of the 9 files in a tab of its own, laid out with
"compare"?") with **Open** and **Cancel**; Cancel opens none, Open opens one tab per file. Eight files or fewer do not ask. Result: Pass Pass

**Since rc.7**

**15.17** Open `flight-1.csv` and a CSV of your own (or `other/modes.csv`) with a time column. The starter charts hold the data
channels only: no chart of time against time, and `flight-1.csv`'s starter charts are rpm, temp and the rest, not `time`. Result: Pass

**15.18** On `flight-1.csv`, battery_v's pane › Axis and scale…: **Fixed range** from 0.0000146 to 0.0000152. The left
margin widens to fit the long labels on every pane of the tab, so the plots stay lined up, and the labels clear the
selected pane's bar. Set the range back (or Auto): the margin returns to its usual width; open another tab: it has the usual width. Result: Pass, but not sure why changing battery_v's axis has to affect the width for the other panes... seems like a waste

**15.19** A MATLAB v7.3 `.mat` (MATLAB's `save -v7.3`; `make.py`'s `flight.mat` is v5, which rc.7 already read): the
import dialog lists its arrays instead of saying "not an HDF5 or MAT file", and Open gives its channels. Without a v7.3
file, write **–**. Result:

**15.20** In `flights/.tlmbench/channels.toml` (Share it as in 14.15) change a channel's `color` to `red` and save.
Open the folder again: Settings › Shared configuration lists a problem for `channels.toml` (the colour must be #rrggbb
or a slot 1 to 8), and the app keeps working with the channel's own colour. Put a valid colour back, or delete the file. Result: Pass

**From the rc.7 pass (Dec 12–13)**

**15.21** Make the window short (about 450 px tall) and open Share… (Explorer's folder ⋯, or the toolbar's **Export**
menu › **Share with this folder…**, new): the list scrolls and the buttons stay in view. Do the same with Rules and
checks › New, Derive… and Connect. After sharing, **Apply** is greyed. Result: Pass

**15.22** Repeat 14.14 on a pair you have never opened together (copy `flight-gap.csv` to `flight-w.csv`): with your
rule on, **Open together** and **Compare** line the pair up by it ("From your rule for new files in this folder").
Result: Pass

**15.23** Repeat 14.17's **Import settings…** step on `flight.mat` (Time array None, **No time: assume** 100 Hz): the
file reopens with 6 s of samples; no "Describe flight.mat". Result: Pass

**15.24** Repeat 14.18: the HDF5 and MAT exports hold the time in seconds (`time_s`, MAT `time`) with **Times as**
Exact; the import dialog takes it as the Time array. Also watch Explorer with the top folder open: does the new file
show under `flights` within a second or two? Result: Pass

**15.25** Repeat 14.16 from the top folder: after Save on `other/bench.bin`'s descriptor, the folder's Share… doesn't
offer bench (nothing is written to the top folder's `.tlmbench/`); the form's own Share… writes over
`other/.tlmbench/decoders/bench.toml`. Result: Pass.

**15.26** Small ones: a table row's click places no cursor (A or B over the row does); Values and Gauges have no "at the
end of the view" line; a file's right-click › **One pane each ▸**; the import dialog's similar-file offer lists the
columns that differ; with no file open, your layouts say "open a file first" and a shared one opens from the start
page; Settings' cache size follows a file being built. Result: Pass

## 16. Before 1.0.0: do these first

The fixes from the rc.10 pass (Dec 17), on macOS only, on a local release build of `main` rather than a published
candidate (owner, Dec 18: these, then 1.0.0; CI covers Windows and Linux, so write **–** in those copies). The app is
at `target/release/bundle/macos/TelemetryBench.app` in the repository: quit any other copy, then open it. Use the test
data folder (`tlmbench-testdata`). Anything that doesn't match the words here is worth an F with a note.

**16.1** Open `flights/flight-1.csv`. In Explorer's filter, type `flight-1` (the file's name): every channel
shows. Click `altitude`, then Shift-click `temp`: the rows between are picked and the bar says "4 selected". Esc. Now
tick `speed`'s box (it plots), then Shift-click `temp`: the range starts at `speed`. Esc, untick `speed`, clear the
filter. Result:

**16.2** In Rules & checks press **+ Rule**: the editor opens on **Event rules** with a row named "New rule" at
the bottom, its kind **Rule**. Set **Mark when** to `temp > 40`, Save. Event rules lists it as a rule (it marks events,
no pass or fail), and the events show on `flight-bad.csv`'s charts. Result:

**16.3** **New set**, named `Peaks`: add a **Check** `max(temp) < 30`, Save. Open `flights/flight-bad.csv`: the
row fails and its result reads "max … (limit 30) at …" with a time. Click the row: the charts move to that time. It has
no ▲ ▼ (one place). Then click **Battery above 12 V** (Flight limits): the charts move to the battery drop, and ▲ ▼
step through its violations. Result:

**16.4** Edit `Peaks`: **Only files named** `flight-bad*`, Save. Open the `tlmbench-testdata` folder itself in
Explorer, then Rules & checks › **Run on folder…**, with Peaks: `flight-bad.csv` runs; every other file says **not for
this file** at once, without being read (the run takes about as long as one file). Result:

**16.5** With the test data made by `make.py big` (the 400 MB file), in the same Report pick **Flight limits**
and **Run**. While it says "Running N of M…", press **Stop**: the button goes back to **Run again**, the line beside it
says "stopped after N of M files", the files done keep their results and the rest say **not run**. Close the Report tab
and reopen it (Run on folder…): it shows the same stopped report. **Run again** runs every file. Result:

---

**Signed off:** ______ (all items P or –, or the F items accepted for after v1)
