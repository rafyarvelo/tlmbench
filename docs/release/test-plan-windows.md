# Release test plan: Windows

WRITING THIS HERE SO I DONT FORGET:
 1 - Add a feature in the explorer to right click a folder and open in the system file exporer (e.g. Finder, Windows Explorer, etc)
 2 - Add a feature in the explorer with multiple channels selected to add all in individual panes (can be right click or whatever makes sense)
 3 - When channels have a category, selecting them needs to have quick buttons to add them all in a pane, table, or chart like the prototype. Should also have the same individual pane feature I suggested in #2 above for categories as well.
 4 - For Values panes, "Click to set limits" should may only appear on hover within a selected pane because it adds a lot of clutter for many values. Showing "alarm < ..." or equivalent is fine once a limit is set. Quiet interface may consider hiding that too.
 5 - Update browser load on main whenever it makes sense, it's it's currently broken for webassembly builds
 6 - Open Folder doesn't work on Microsoft edge
 7 - Clicking show every pane as a chart doesn't change Value panes, which I think is expected but maybe it needs a toast message or other popup to tell the user?
 8 - The "..." menu from a pane should have the option to clear all channels from the pane
 9 - Filter doesn't work on the Time column of a table on windows or Macos, works for the prototype though. Filter works normally on other columns in the app.
10 - Is it feasible to provide some way to drag an entire pane around instead of one channel at a time? that would be very helpful

One pass per OS, on the release candidate's installers. Each item is a short thing to do and what should happen. After
`Result:` write **P** (pass) or **F** (fail); add a few words only for an F.

This is the Windows copy of `test-plan.md` (written by `tools/testplan.py`, which keeps the results): fill it
in and hand it back.
The agent fixes every F, ranked, and the next release candidate follows.

**OS:** ______ **Version:** ______ **Date:** ______ **Screen:** (HiDPI / normal / both)

## 0. Before you start

1. Download from the release candidate's page (Releases, marked Pre-release): the app for this OS and `SHA256SUMS`.
   `docs/install.md` names the file for each OS.
2. Get the test data script, `make.py`, and run it. It needs Python 3.9 or newer (install it from python.org; `py
   --version` checks it). In PowerShell:
   ```
   cd ~; curl.exe -fsSLO https://raw.githubusercontent.com/rafyarvelo/tlmbench/main/tools/testdata/make.py
   py make.py big            # (everything, with the 400 MB file for section 9; without "big", the rest only)
   ```
   If it says `pyarrow isn't installed`, item 2.6 has no Parquet file: run `py -m pip install pyarrow` and
   `py make.py big` again.
   It writes `tlmbench-testdata` in your home folder: `flights/` (four flight CSVs and a `.tlmbench/` with a check set, a layout,
   widgets and events), `other/` (`bench.bin` with its descriptor, `modes.csv`), `browser/` (`bench.tlm`, Parquet files)
   and `big/`. Running it again writes the same files.

## 1. Install and first open

**1.1** Check the download: put `SHA256SUMS` in the same folder as the installer, then follow `docs/install.md`,
"Checking a download" (its PowerShell lines). It prints `True`. Result:

**1.3** Run the `-setup.exe`. SmartScreen may warn: More info › Run anyway. It installs and starts from the Start
menu. Result: Pass

**1.4** Unpack the `-portable.zip` and run `TelemetryBench.exe`: it starts. Result: Pass

**1.7** The start page shows; Help › User manual opens the PDF manual; Help › Online manual opens a browser page.
Result: Pass

**1.8** About TelemetryBench (end of Help) shows the version, MIT OR Apache-2.0, and
mentions THIRD_PARTY_LICENSES.md. Result: Pass

**1.9** Help › Install command-line tool…, then in a new terminal `tlmbench --version` prints the version. (If it says
the folder isn't on PATH, use Copy the line, add it as it says, open a new terminal.) Result: Pass

**1.10** Right after 1.3, open a new PowerShell: `tlmbench --version` prints the version, with no Help › Install
command-line tool… (the installer put it on PATH). Result: Pass

## 2. Opening files

**2.1** Open folder… › `tlmbench-testdata/flights`. The Explorer lists the files; the folder's widgets and layout are
available. (Rules & checks says to open a recording first: its check set shows in 2.2.) Result: Pass, but opening a folder with many files is WAY TOO SLOW and has little to know UI feedback to let the user know what is happening.

**2.2** Open `flight-1.csv`. The import dialog shows the columns with time detected; open it. Charts appear, and
nothing new is written in `flights/` (look in the folder). Rules & checks lists the folder's "Flight limits"; the
events "Takeoff" and "Hard turn" come from the folder too (`flights/.tlmbench/events/flight-1.toml`, which
`make.py` writes). Result: FAIL - There is a noticeable ~5 second delay on a test CSV before the tab becomes visible. The Overview pane doesn't correctly show a preview of the selected pane for a CSV file with over 5000 channels, and drawing charts on zoom is EXTREMELY slow. Disregarded (owner, Nov 30: an invalid test on a bad PC; the progress feedback asked for in 2.1 still stands).

**2.3** Open `flight-2.csv`: the dialog doesn't ask again (same header). Result: Pass

**2.4** Open `other/bench.bin` with Open recording…: it opens through its folder's descriptor (altitude, battery, armed).
Result: Pass

**2.5** Open `other/modes.csv`: `mode` shows its words (IDLE, TAXI, CLIMB…) on the chart axis and in values. Result: Pass

**2.6** Open `browser/bench.tlm` and a Parquet file from `browser/`. Both open. Result: Pass for .tlm, unable to test parquet

**2.7** With the app closed, double-click `bench.tlm` in the file manager: the app opens it, in front. Again while it
runs: a tab of its own. Result:

**2.8** Right-click `flight-1.csv` › Open With: TelemetryBench is offered (and isn't the default). Result:

**2.9** Drag `flight-gap.csv`, then the `flights` folder, from the file manager onto the window: the file opens; the
folder opens as Open folder… does. Result: Pass

**2.10** Open the `flights` folder in Explorer. Click the folder's ⋯ › **Refresh**, and straight away double-click
`flight-2.csv`. Do it three times, quickly. Each double-click opens the file (or shows its tab): none is lost. (A UI
test lost one on CI, Nov 25; this checks whether a person can.) Result: Pass

**2.11** Right-click `other/bench.bin` in Explorer › Format descriptor…. Click **+ Add field**: the new field's name is
selected; type `extra` and press Tab. That field is named `extra`, and no other field changed. Result: Pass, but unrelated FAIL because the preview shows garbage data after adding a field and removing it. Note the Record Size seemed to update correctly, but the preview was definitely garbage

## 3. Looking at data

**3.1** On `flight-1.csv`: wheel-zoom, drag to pan, Box zoom, Back, Fit. Each works and the time range updates.
Result: Pass

**3.2** Point at a chart: values at the pointer. Place cursors A and B, open Measure: Δt, Δy, min, max, mean.
Result: Pass

**3.3** `flight-gap.csv`: the 30 s hole is a gap in the line, not a straight line across. Result: Pass

**3.4** Play: the playhead moves; change the speed; set an A–B loop. Result: Pass

**3.5** Add a Table pane: sort by a column (its ▾ menu); type `> 15` in the filter box under battery_v's header; step
through the matches (▲ ▼ in the row that appears under the table's bar); tick **Apply to charts** at that row's right. The
charts leave out the other rows (hatched along the bottom, a "Filtered · N rows hidden" chip).
Result: Fail - Filter does not work for Time column. Other columns work

**3.6** Add an XY pane: altitude against speed. Result: Pass

**3.7** Light and dark (Settings): everything readable in both; text crisp. Result: Pass

**3.8** Select a pane, then click a channel in the Explorer and point at it: icons appear at the row's end over the
name (add, chart, table; × too if it's plotted). The chart icon opens it in a new pane right below the selected pane;
so does Add pane, and the selection bar's Chart. Point at a category and at the open file: the same icons. (Added Nov
25 for your 3.5 note.) Result: Pass

## 4. Panes and layout

**4.1** Drag a channel from the Explorer onto a pane, onto a pane's left and right edges, and between panes. An outline
shows where it lands, and it lands there. Result: Pass

**4.2** In a pane of two channels, drag one chip to the pane's own left edge, then (another time) its right edge: the
channel moves to a new pane on that side. Hold Ctrl while dropping: it's copied instead.
Result: Pass

**4.3** Make one pane on top, two side by side, one at the bottom. Close the left one of the pair: the right one widens
in its row. Ctrl+Z: the pair is back side by side. Same with the right one. Result: Pass

**4.4** Drag three channels onto categories in the Explorer one after another, close a pane in between; Ctrl+Z four times
steps back through each, Ctrl+Shift+Z redoes. Result: Pass

**4.5** Save the layout (Save as…), rename it, Ctrl+Z (the name comes back), delete it, Ctrl+Z (it's back). Result: Pass

**4.6** Layouts: right-click a layout › Pin to the top bar; its button opens it; right-click the button › Unpin.
Result: Pass, but the right-click option should also show up when right clicking a tab that is a layout

**4.7** Settings › Quiet interface on: pane headers show only the view menu and ⋯ until you point at them. Should it be
on by default? Write yes or no in the note. Result: Note (yes/no): Pass - no don't make it the default

**4.8** Quit and reopen: the tabs, the layout and the settings are as you left them. Result: Pass

**4.9** Add panes until they don't all fit: a scroll bar shows at the right of the panes without scrolling first; drag
it to scroll. The wheel over a chart still zooms the chart. Result: Pass

**4.10** Narrow the window until a pane's header shows "+N". Click it: point at a channel in the list and click its ×;
right-click another › Take out of this pane. Each leaves the pane. Result: Pass

**4.11** Right-click a chart's plot: a menu with the time there (Set cursor A here, Marker here, Fit…) and the
pane's items. Right-click a gauge, a table's column header, an event in the Events list: each has its own menu. Nowhere
does the system's menu with Reload show (a text field still offers Cut, Copy, Paste). Result: Pass

## 5. Channels, events, checks

**5.1** Click a chip › Display: change colour, line width, dashed, steps. The chart follows. Result: Pass

**5.2** Limits: give `battery_v` a warn at 13 and an alarm at 12: dashed lines, yellow and red shading. Result: Pass

**5.3** Derive a channel: `speed * 3.6`, unit km/h. It appears and plots. With `flight-2.csv` open in another tab, derive
one more for "Files with this import profile": it appears in `flight-2.csv`'s tab too, without opening it again. Result: FAIL on a weird bug where putting speed_kmh (the derived channel) on the same pane as speed would not auto fit the axes correctly. Individually the derived channels seemed to work fine

**5.4** Events: add an event by hand; the flight-1 events from the folder (Takeoff, Hard turn) show with a tag saying
they're from the folder, and say why they can't be edited. Result: Fail, takeoff and ahrd turn not in events, maybe a make.py issue?

**5.5** Open `flight-bad.csv`. Rules & checks › the folder's "Flight limits": the battery check fails (✗), the others
pass. Result: Pass

**5.6** Rules & checks › Run on folder… › Run: the Report tab opens with each file's result; Pass rates and trends,
sort by pass rate, click a point: that file opens. Quit and reopen: the Report tab is back. Result: Pass

**5.7** Edit a check set: + New category… asks for a name in the app's dialog and picks it; Delete set asks first and
No keeps it. Result: Pass

**5.8** Edit "Flight limits": on the battery check (`battery_v > …`), click **Set as limit**. The row says the limit is set;
the battery_v chart shows its alarm line at that number. Result: Pass

**5.9** In the Report tab, Sets ▾: tick a second set. Both show side by side (each set over its groups); Run again;
Results as CSV… has a set column. Untick one: the other shows alone. Result:

**5.10** Make a Checks pane (a pane's view menu › Checks) with no channels: its header says "Every check". It keeps its
height and scrolls (drag the grip under it to resize); click a set's or a group's heading: it folds to one line with its
counts, and stays folded after switching tabs and back. Result: Pass, but FAIL because adding a new check never shows up on the pane and the tree is not collapsible

**5.11** In Rules & checks, right-click a check › Move to set ▸ › another set: it moves there (and runs there); the
note's Undo puts it back where it was. Result: Pass

## 6. Two files in one tab

**6.1** Right-click `flight-2.csv` › Add to this tab (with flight-1 open): channels read `name·2`; Alignment offers
Align starts, Same clock, Offset, Cross-correlation… Pick Align starts. Result: Pass, but a weird mismatch where the right click workes for flight-2 on it's own, but the flight-2 nested under "flight-1 + flight-2" is a left-click. It's probably fine, just wondering if it's intentional

**6.2** A Table with a channel from each file: sort and filter by the second file's column. Result: Pass

**6.3** An XY of file 1's channel against file 2's: a line on the shared timeline. Result: Pass

## 7. Widgets and gauges

**7.1** A Gauges pane: add widgets; ⋯ › Range… asks for "min, max" in the app's dialog and the widget follows.
Result: Pass

**7.2** The folder's code widget asks before it runs (trust); after Run widgets from this folder it draws. Result:

**7.3** Your widgets ▸ › New or edit widgets…: add an SVG and a code widget, rename one, add an input, Duplicate,
Delete, Edit as JSON and back, Save; the preview follows. Result:

**7.4** Settings › Icons: paste an SVG; a preview shows. Result:

**7.5** In `flights`, select every channel of `flight-1.csv` and make one Gauges pane of them (selection bar › Gauges),
as tall as the window. Press Play, then move the pointer over a chart beside it: every widget you can see keeps
moving with the time, none stays behind; stop: they all show the same time. Scroll the pane: the widgets that come
into view show that time too. Result:

## 8. Live

**8.1** In a terminal: `python3 make.py send`. In the app: Connect › TCP, `127.0.0.1:5555`, descriptor
`other/.tlmbench/decoders/bench.toml`, Reconnect on, Connect. The strip says LIVE, charts follow. Result:

**8.2** Scroll back, then press End: it follows live again. Result:

**8.3** Stop the sender (Ctrl+C) and start it again: RECONNECTING, then LIVE; the chart goes on from the new start.
Result:

**8.4** Live tail: `python3 make.py grow live.csv` in a terminal, open `live.csv` as a growing file: it follows. Result:

**8.5** Add a live check (battery above 12 V): it shows its state as data arrives. Result:

**8.6** While following (8.1), watch the right end of each chart for a minute: the line runs on without breaks, steps,
or doubled stretches. Zoom in with the wheel, then End: it follows again at the new zoom, the line still whole.
Result:

## 9. Big file

**9.1** Open `big/big-100M.tlm`: hatching while it builds, then the full chart; zoom in to single samples smoothly.
Result:

**9.2** The spikes (every 0.25 s) stay visible at every zoom. Result:

## 10. Sharing and exports

**10.1** Share… on `flight-1.csv`'s tab: it writes only what changed into `flights/.tlmbench/`. Result:

**10.2** Export data: CSV and Parquet of two channels over a span. The files open in another tool. Result:

**10.3** Export to HTML (Light, one file): open the `.html` in a browser by double-click: the viewer opens Locked,
Unlock lets you rearrange. Its Events panel lists the events with no + Marker at A, + Range A–B or Rules…. Result:

**10.4** Make Gauges beside a chart, and a chart below both. Save image (PNG): the image looks like the panes on screen,
the layout and every view (the Gauges too), each pane's header included. Result:

**10.6** Read-only: make a copy of `flights` read-only (Properties › Read-only on the folder and its
files), Open folder… on it and open a file. The tab menu says the folder is read-only and
offers Export file… instead of Share. Result:

## 11. Windows and the browser

The browser builds have a plan of their own, `test-plan-browser.md` (served locally, HTML exports, and the copy on
GitHub Pages); 11.3 and 11.4 here are its quick check.

**11.1** Drag a tab out of the window: a new window; drag it back onto the first window's tab strip. Result:

**11.2** Two windows, quit, reopen: both come back where they were. Result:

**11.3** Browser-only: unpack `tlmbench-…-browser-site.zip`, serve it (`python3 -m http.server` in that folder), open
`http://localhost:8000`, open `browser/bench.tlm` and a CSV. They open in the tab. Result:

**11.4** In that browser page add `?renderer=2d` to the address and reload: the same charts, drawn without WebGL.
Result:

## 12. The command line

**12.1** `tlmbench info flights/flight-1.csv` lists the channels. Result:

**12.2** `tlmbench check flights/ --set "Flight limits"`: exit code 1 (flight-bad fails); the report names it.
Result:

**12.3** `tlmbench convert flights/flight-1.csv --to parquet --out out/`: writes the file. Result:

## 13. Look and feel, last

**13.1** Walk the app once more in light and dark: start page, Explorer, a few panes, a dialog, Settings, the Report
tab. Anything clipped, blurry, misaligned or off: list it in the note. Result: Note:

**13.2** Turn off animations (Settings › Accessibility › Visual effects › Animation effects off): zooms and menus don't animate. Result:

**13.4** Last: uninstall (Settings › Apps › TelemetryBench). A new PowerShell says `tlmbench` isn't recognised. Result:

---

**Signed off:** ______ (all items P or –, or the F items accepted for after v1)
