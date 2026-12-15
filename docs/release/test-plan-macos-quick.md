# rc.8 on macOS: what's left, the short way

The 70 items of `test-plan-macos.md` that have no result yet, in sessions that share their setup, one line each. Write
**P**, **F** (a few words) or **–** after each; the agent copies them into `test-plan-macos.md` by number. Where a line
is too short, the full item in `test-plan-macos.md` (same number) is the reference.

Test files are ready in `~/tlmbench-testdata` (made Dec 14): `many/` (nine copies of flight-1), `flights/flight-w.csv`
(a copy of flight-gap), `extras/channels.toml`, `ro.dmg` (read-only image of `flights`) and, once `check-cli.sh` has
run, `other/flight-1.mat` (MAT v7.3).

## Setup (5 min)

1. Quit TelemetryBench. Install the local build over rc.8:
   `ditto ~/workspace/tlmbench/target/release/bundle/macos/TelemetryBench.app /Applications/TelemetryBench.app`
   (built from `main` today, so it has everything since rc.8; no quarantine step for a local build).
2. Open it, Help › **Install command-line tool…**, then in a new terminal: `bash ~/tlmbench-testdata/check-cli.sh`.
   It runs 12.1 to 12.4 and prints P or F for each: copy those four lines below.

- 1.1 Checksum of a download: – (a local build has no download)
- 12.1 / 12.2 / 12.3 / 12.4 (from `check-cli.sh`):

## A. First look (Open folder… › `flights`)

- 1.7 Start page shows; Help › User manual opens the PDF; Help › Online manual opens a browser page:
- 2.2 Open `flight-1.csv`: charts appear; nothing new in `flights/`; Rules & checks lists "Flight limits"; events Takeoff and Hard turn show:
- 2.6 Open `browser/bench.tlm` and `browser/codecs-zstd.parquet`: both open:
- 3.7 Settings › light, then dark: everything readable, text crisp:
- 13.2 System Settings › Accessibility › Display › Reduce motion on: zooms and menus don't animate (turn it off after):

## B. Checks (still in `flights`)

- 5.4 Events: add one by hand; Takeoff and Hard turn carry a "from the folder" tag and say why they can't be edited:
- 5.5 Open `flight-bad.csv`, Rules & checks › Flight limits: the battery check ✗, the others ✓:
- 5.8 Edit Flight limits › battery check › **Set as limit**: the row says so; battery_v's chart shows the alarm line:
- 5.7 In the editor: + New category… asks for a name and picks it; Delete set asks, **No** keeps it:
- 5.11 Right-click a check › Move to set ▸ another set: it moves; the note's Undo puts it back:
- 5.10 A pane's view menu › Checks (no channels): header "Every check"; drag its grip to resize; click a set heading: it folds, and stays folded after switching tabs:
- 15.12 Gauges pane on `flight-bad.csv` › pane ⋯ › Add check tile ▸ "Battery above 12 V": ✗, danger border, "min … · limit 12.0", count, first time; click → view goes to the violation; hover × removes it:
- 15.13 Same tile on `flight-1.csv`: ✓, pass border:
- 15.14 Drag "Temperature under 50" from Rules & checks onto a Gauges pane: a tile is added; Save layout, close tab, open layout: tiles are back:
- 5.6 Rules & checks › Run on folder… › Run: Report tab with each file; sort by pass rate; click a point → that file opens; quit and reopen: Report tab is back:
- 5.9 Report › Sets ▾: tick a second set: both side by side; Run again; Results as CSV… has a set column; untick one:
- 5.12 Explorer: ⌘-click three channels › right-click › Move to a category… › name one: all three move; ⌘Z puts them back:

## C. Derived channels and two files

- 5.3 Derive `speed * 3.6`, unit km/h: it plots. With `flight-2.csv` open in another tab, derive one more with "Files with this import profile": it shows in flight-2's tab too:
- 6.1 On flight-1, right-click `flight-2.csv` › Add to this tab: channels read `name·2`; Alignment offers Align starts, Same clock, Offset, Cross-correlation…; pick Align starts:
- 6.2 A Table with a channel from each file: sort and filter by file 2's column:
- 6.3 An XY of file 1's channel against file 2's: a line:
- 15.6 Select flight-1 and flight-2 › right-click › Open together; hover file 2's row: name readable, "same clock" shortens first, Make primary on one line (narrow Explorer too):
- 15.22 Open `flight-1.csv`, Add `flight-2.csv`, its Alignment › Same clock › **Use for new files in this folder**. Then Open together (and Compare) `flight-1.csv` with `flight-w.csv`: lined up "From your rule for new files in this folder". Click Stop using for new files after:

## D. Stats, tiles and layouts (`flight-1.csv`)

- 15.17 The starter charts hold data channels only (no chart of `time`); also on `other/modes.csv`:
- 15.7 A pane's view menu › Stats: Count, Min, Max, Mean, Std, Missing; footer with span; toggle Whole file / In view (zoom: numbers change) / A–B (greyed until A and B are placed):
- 15.8 Hover a Min or Max: tip "At <time> · click to put cursor A there"; click: A moves there:
- 15.10 Values pane: a tile's ⋯ › Show › Max: "Max · in view", the max, "at <time>"; click → cursor A there. Show Mean, Over In view, zoom: follows. Show › Value: back to live:
- 15.11 Values pane with speed, altitude, battery_v tiles showing Min, Max, Mean; Save as "summary"; open `flight-2.csv`, then layout "summary": its numbers. (HTML export check is in H):
- 15.9 Stats on Whole file; Save the layout; close the tab; open the layout: same pane and toggle. (HTML export check is in H):
- 15.18 battery_v's pane › Axis and scale… › Fixed range 0.0000146 to 0.0000152: left margin widens on every pane, labels clear the bar; set Auto: margin back; another tab: usual width:
- 15.5 Select a pane, Save the view as an image…: button says Saving…; the PNG has no accent bar or outline:
- 15.21 Make the window about 450 px tall: Share…, Rules and checks › New, Derive… and Connect each scroll with buttons in view; after sharing, Apply is greyed:
- 15.15 Save a layout "compare" on flight-1 (two or three panes). Select flight-1, flight-2, flight-bad › right-click › Open each with layout ▸ › compare: three tabs, each "compare", own data, selection cleared; doing it again opens no duplicates:
- 15.16 Open folder `many/`, select all nine › Open each with layout ▸ compare: asks "Open 9 tabs?"; Cancel opens none; Open opens nine. Eight or fewer don't ask:

## E. Widgets (`flights`)

- 7.1 A Gauges pane, add widgets; ⋯ › Range… asks "min, max" in the app's dialog; the widget follows:
- 7.2 The folder's code widget asks before it runs; after "Run widgets from this folder" it draws:
- 7.3 Your widgets ▸ New or edit widgets…: add an SVG and a code widget, rename, add an input, Duplicate, Delete, Edit as JSON and back, Save; preview follows:
- 7.4 Settings › Icons: paste an SVG: a preview shows:
- 7.5 Select every channel of flight-1 › selection bar › Gauges, pane as tall as the window; Play, move the pointer over a chart: all widgets keep up; Stop: same time; scroll: new ones show that time:

## F. The folder's own settings

- 15.1 `cp ~/tlmbench-testdata/extras/channels.toml ~/tlmbench-testdata/flights/.tlmbench/`, Open folder… flights again, battery_v's channel editor: Unit and Limits boxes dimmed (not editable-looking), **Use mine instead** isn't; click it: boxes normal. Settings and the import dialog: no disabled box looks editable:
- 15.4 Same file: the editor's title shows "volts" once (not the recorded unit twice):
- 15.3 With the import dialog open (right-click a CSV › Import settings…), Tab and Shift+Tab: focus stays inside. Same in the channel editor and Export › Export to HTML…:
- 15.20 In `flights/.tlmbench/channels.toml` change `color = 3` to `color = "red"`, save, Open folder… flights again: Settings › Shared configuration lists a problem for channels.toml; the app keeps working. Then `rm ~/tlmbench-testdata/flights/.tlmbench/channels.toml`:
- 10.1 Share… on flight-1's tab: writes only what changed into `flights/.tlmbench/`:
- 15.25 Right-click `other/bench.bin` › Format descriptor…, change a unit, Save. Open folder… on `tlmbench-testdata` (the top): its Share… doesn't offer bench; the form's own Share… writes `other/.tlmbench/decoders/bench.toml`. Run `python3 ~/make.py` after to restore it:
- 10.5 (read-only) Double-click `~/tlmbench-testdata/ro.dmg`, Open folder… on the mounted volume, open a file: the tab menu says read-only and offers Export file… instead of Share:

## G. MATLAB and HDF5

- 15.19 Open `other/flight-1.mat` (MAT v7.3, written by the CLI): the import dialog lists its arrays; Open gives the channels:
- 15.23 Right-click `browser/flight.mat` › Import settings… › Time array None, No time: assume 100 Hz, Open: 6 s of samples; no "Describe flight.mat":
- 15.24 Export data on flight-1 to HDF5 and to MAT (Times as Exact): open each: the dialog takes `time_s` / `time` as the Time array. With the top folder open in Explorer, the new file shows within a second or two:

## H. Exports

- 10.2 Export data: CSV and Parquet of two channels over a span; they open in another tool (Numbers for the CSV is fine):
- 10.3 Export to HTML (Light, one file), double-click the `.html`: opens Locked, Unlock rearranges; Events panel has no + Marker / + Range / Rules…:
- (15.9 and 15.11, export part) in that HTML: the Stats pane and the summary tiles show the same numbers, the Stats toggle works: note it on 15.9 / 15.11 above
- 10.4 Gauges beside a chart, a chart below: Save image (PNG) looks like the screen; add panes until the stack scrolls, scroll halfway, save PNG then SVG: every pane is in the image; the stack stays where it was:
- 10.5 Export `wide/wide-58M.bin` as HTML (Light), open it beside the app, both zoomed out on the same spiky channel: same min/max band:

## I. Big files

- 9.1 Open `big/big-100M.tlm`: hatching while it builds, then the full chart; zoom to single samples smoothly:
- 9.3 Settings › Files opened for the first time › Starter charts. Open `wide/wide-58M.bin`: up to three panes in about a second, "Opening…" on the tab until then; never stops responding:
- 9.4 Setting › One table, open the file in a new tab: one table of every channel in about a second; scroll fast down and across (wheel and scroll bar): no freeze; blank rows fill in. Set back to Starter charts:
- 9.5 Four or five panes on the wide file: close one: it goes at once; ⌘Z brings it back at once:
- 9.7 Quit, then in Terminal `TLMBENCH_SLOW_BUILD=200 /Applications/TelemetryBench.app/Contents/MacOS/tlmbench-app`, open a file it hasn't opened (e.g. `many/run-5.csv` after Settings › Clear cache): hatching and progress while it builds:

## J. Live

- 8.6 Terminal: `cd ~ && python3 make.py send`. Connect › TCP `127.0.0.1:5555`, descriptor `other/.tlmbench/decoders/bench.toml`, Connect. Watch the right end for a minute: no breaks, steps or doubled stretches; wheel-zoom, then End: follows again:
- 8.7 Disconnect: the recordings folder's session has `source-1.bin` and `.tlmbench/decoders/source-1.toml`; Start page › Live recordings reopens it with the same charts:

## K. Windows and the browser

- 11.1 Drag a tab out: a new window; drag it back onto the first window's tabs:
- 11.2 Two windows, ⌘Q, reopen: both come back where they were:
- 11.5 Two windows: close one, then the last with its close button: the app quits; start again: both come back:
- 11.3 Terminal: `cd ~/workspace/tlmbench/app/browser/dist && python3 -m http.server 8000`, open `http://localhost:8000`, open `browser/bench.tlm` and a CSV (and, new, ƒ Derive one channel):
- 11.4 Add `?renderer=2d` to the address and reload: the same charts:

## L. Small ones and the manual

- 15.26 A table row's click places no cursor; Values/Gauges have no "at the end of the view" line; a file's right-click › One pane each ▸; the import dialog's similar-file offer lists the columns that differ; with no file open, your layouts say "open a file first" and a shared one opens from the start page; Settings' cache size follows a build:
- 13.3 (optional, for the manual) screenshots of the native View menu and of two linked windows into `docs/images/manual/shortcuts-menu.png` and `windows-two.png`; or – and the agent leaves the current ones:
