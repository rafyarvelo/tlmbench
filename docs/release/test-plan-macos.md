# Release test plan: macOS

One pass per OS, on the release candidate's installers. Each item is a short thing to do and what should happen. After
`Result:` write **P** (pass) or **F** (fail); add a few words only for an F.

This is the macOS copy of `test-plan.md` (written by `tools/testplan.py`, which keeps the results): fill it
in and hand it back.
The agent fixes every F, ranked, and the next release candidate follows.

**OS:** macOS 14.3.1 **Version:** 1.0.0-rc.1 (and the local build before it) **Date:** Nov 24–25, 2026 **Screen:** (Retina / normal / both)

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
   widgets and events), `other/` (`bench.bin` with its descriptor, `modes.csv`), `browser/` (`bench.tlm`, Parquet files)
   and `big/`. Running it again writes the same files.

## 1. Install and first open

**1.1** Check the download: put `SHA256SUMS` in the same folder as the installer, then follow `docs/install.md`,
"Checking a download" (`shasum -a 256 -c SHA256SUMS --ignore-missing` in Terminal). The installer's line says OK. Result: Pass

**1.2** Open the `.dmg`, drag TelemetryBench to Applications, open it. The first open needs one extra step:
Privacy & Security › Open Anyway (macOS 15+), right-click › Open (macOS 14 and earlier), or in Terminal
`xattr -dr com.apple.quarantine /Applications/TelemetryBench.app` (any version). Write which one you used in
the note. After that it opens with no warning. Result: Note (which way): Pass, using the terminal command "xattr -dr com.apple.quarantine /Applications/TelemetryBench.app"

**1.7** The start page shows; Help › User manual opens the PDF manual; Help › Online manual opens a browser page.
Result: Pass

**1.8** About TelemetryBench (the app menu) shows the version, MIT OR Apache-2.0, and
mentions THIRD_PARTY_LICENSES.md. Result: Pass

**1.9** Help › Install command-line tool…, then in a new terminal `tlmbench --version` prints the version. (If it says
the folder isn't on PATH, use Copy the line, add it as it says, open a new terminal.) Result: Pass, but the dialog went away before I could copy the line. It should be a modal dialog with an easier line to copy, preferably a "copy to clipboard" option

## 2. Opening files

**2.1** Open folder… › `tlmbench-testdata/flights`. The Explorer lists the files; the folder's widgets and layout are
available. (Rules & checks says to open a recording first: its check set shows in 2.2.) Result: Pass (I think?). Widgets are good, Layouts shows "Altitude and Battery" under "Shared in this folder". "Rules & Checks" is empty, not sure if that is expected.

**2.2** Open `flight-1.csv`. The import dialog shows the columns with time detected; open it. Charts appear, and
nothing new is written in `flights/` (look in the folder). Rules & checks lists the folder's "Flight limits"; the
events "Takeoff" and "Hard turn" come from the folder too (`flights/.tlmbench/events/flight-1.toml`, which
`make.py` writes). Result: Pass. Where did the "Takeoff" and "Hard Turn" events come from?

**2.3** Open `flight-2.csv`: the dialog doesn't ask again (same header). Result: Pass

**2.4** Open `other/bench.bin` with Open recording…: it opens through its folder's descriptor (altitude, battery, armed).
Result: Pass

**2.5** Open `other/modes.csv`: `mode` shows its words (IDLE, TAXI, CLIMB…) on the chart axis and in values. Result: Pass

**2.6** Open `browser/bench.tlm` and a Parquet file from `browser/`. Both open. Result: Pass

**2.7** With the app closed, double-click `bench.tlm` in the file manager: the app opens it, in front. Again while it
runs: a tab of its own. Result: Pass

**2.8** Right-click `flight-1.csv` › Open With: TelemetryBench is offered (and isn't the default). Result: Pass

**2.9** Drag `flight-gap.csv`, then the `flights` folder, from the file manager onto the window: the file opens; the
folder opens as Open folder… does. Result: Pass

**2.10** Open the `flights` folder in Explorer. Click the folder's ⋯ › **Refresh**, and straight away double-click
`flight-2.csv`. Do it three times, quickly. Each double-click opens the file (or shows its tab): none is lost. (A UI
test lost one on CI, Nov 25; this checks whether a person can.) Result: Pass, works nominally

**2.11** Right-click `other/bench.bin` in Explorer › Format descriptor…. Click **+ Add field**: the new field's name is
selected; type `extra` and press Tab. That field is named `extra`, and no other field changed. Result:

## 3. Looking at data

**3.1** On `flight-1.csv`: wheel-zoom, drag to pan, Box zoom, Back, Fit. Each works and the time range updates.
Result: Pass

**3.2** Point at a chart: values at the pointer. Place cursors A and B, open Measure: Δt, Δy, min, max, mean.
Result: Pass

**3.3** `flight-gap.csv`: the 30 s hole is a gap in the line, not a straight line across. Result: Pass

**3.4** Play: the playhead moves; change the speed; set an A–B loop. Result: Pass, but "Loop A-B" only works after a pause

**3.5** Add a Table pane: sort by a column (its ▾ menu); type `> 15` in the filter box under battery_v's header; step
through the matches (▲ ▼ in the row that appears under the table's bar); tick **Apply to charts** at that row's right. The
charts leave out the other rows (hatched along the bottom, a "Filtered · N rows hidden" chip).
Result: Pass
Note: Should adding a pane always be at the bottom of the layout? Just wondering if it may be a better default setting to add below the selected pane, or even above the select pane. Just seems hard to create a layout with the current setup. The App is missing the "New Pane" toolbar button that the prototype has under "All Panes" which makes a difference.  It looks like the prototype already has this behavior and it has buttons that pop up on hover in the explorer to add below the current pane. THIS NEEDS TO BE ADDRESSED.

**3.6** Add an XY pane: altitude against speed. Result: Pass, but zoom is WAY to sensitive on my trackpad

**3.7** Light and dark (Settings): everything readable in both; text crisp. Result: Pass, Both readable but there is a noticeable delay where the XY Pane doesn't switch colors right away

**3.8** Select a pane, then click a channel in the Explorer and point at it: icons appear at the row's end over the
name (add, chart, table; × too if it's plotted). The chart icon opens it in a new pane right below the selected pane;
so does Add pane, and the selection bar's Chart. Point at a category and at the open file: the same icons. (Added Nov
25 for your 3.5 note.) Result:

## 4. Panes and layout

**4.1** Drag a channel from the Explorer onto a pane, onto a pane's left and right edges, and between panes. An outline
shows where it lands, and it lands there. Result: Pass

**4.2** In a pane of two channels, drag one chip to the pane's own left edge, then (another time) its right edge: the
channel moves to a new pane on that side. Hold Option while dropping: it's copied instead.
Result: Pass

**4.3** Make one pane on top, two side by side, one at the bottom. Close the left one of the pair: the right one widens
in its row. ⌘Z: the pair is back side by side. Same with the right one. Result: Pass

**4.4** Drag three channels onto categories in the Explorer one after another, close a pane in between; ⌘Z four times
steps back through each, ⇧⌘Z redoes. Result: Pass

**4.5** Save the layout (Save as…), rename it, ⌘Z (the name comes back), delete it, ⌘Z (it's back). Result: FAIL, clicking "Delete Layout" under rename from the chevron menu does nothing. Deleting and undoing from the layouts menu works

**4.6** Layouts: right-click a layout › Pin to the top bar; its button opens it; right-click the button › Unpin.
Result: Pass

**4.7** Settings › Quiet interface on: pane headers show only the view menu and ⋯ until you point at them. Should it be
on by default? Write yes or no in the note. Result: Note (yes/no): Pass, off by default

**4.8** Quit and reopen: the tabs, the layout and the settings are as you left them. Result: Pass

**4.9** Add panes until they don't all fit: a scroll bar shows at the right of the panes without scrolling first; drag
it to scroll. The wheel over a chart still zooms the chart. Result:

**4.10** Narrow the window until a pane's header shows "+N". Click it: point at a channel in the list and click its ×;
right-click another › Take out of this pane. Each leaves the pane. Result:

**4.11** Right-click a chart's plot: a menu with the time there (Set cursor A here, Marker here, Fit…) and the
pane's items. Right-click a gauge, a table's column header, an event in the Events list: each has its own menu. Nowhere
does the system's menu with Reload show (a text field still offers Cut, Copy, Paste). Result:

## 5. Channels, events, checks

**5.1** Click a chip › Display: change colour, line width, dashed, steps. The chart follows. Result: Pass

**5.2** Limits: give `battery_v` a warn at 13 and an alarm at 12: dashed lines, yellow and red shading. Result: Pass. As a question, Does this automatically apply by channel name to all files or only files with the same header names?

**5.3** Derive a channel: `speed * 3.6`, unit km/h. It appears and plots. With `flight-2.csv` open in another tab, derive
one more for "Files with this import profile": it appears in `flight-2.csv`'s tab too, without opening it again. Result: Pass. Note - When applying to files with the same import profile, it worked but only after closing and re-opening open tabs. Do you think it's "safe" to also apply to open tabs with the same import profile (or channels with the same name if that option is selected)?

**5.4** Events: add an event by hand; the flight-1 events from the folder (Takeoff, Hard turn) show with a tag saying
they're from the folder, and say why they can't be edited. Result: Pass

**5.5** Open `flight-bad.csv`. Rules & checks › the folder's "Flight limits": the battery check fails (✗), the others
pass. Result: Pass

**5.6** Rules & checks › Run on folder… › Run: the Report tab opens with each file's result; Pass rates and trends,
sort by pass rate, click a point: that file opens. Quit and reopen: the Report tab is back. Result: Pass

**5.7** Edit a check set: + New category… asks for a name in the app's dialog and picks it; Delete set asks first and
No keeps it. Result: Pass

**5.8** Edit "Flight limits": on the battery check (`battery_v > …`), click **Set as limit**. The row says the limit is set;
the battery_v chart shows its alarm line at that number. Result:

**5.9** In the Report tab, Sets ▾: tick a second set. Both show side by side (each set over its groups); Run again;
Results as CSV… has a set column. Untick one: the other shows alone. Result:

**5.10** Make a Checks pane (a pane's view menu › Checks) with no channels: its header says "Every check". It keeps its
height and scrolls (drag the grip under it to resize); click a set's or a group's heading: it folds to one line with its
counts, and stays folded after switching tabs and back. Result:

**5.11** In Rules & checks, right-click a check › Move to set ▸ › another set: it moves there (and runs there); the
note's Undo puts it back where it was. Result:

## 6. Two files in one tab

**6.1** Right-click `flight-2.csv` › Add to this tab (with flight-1 open): channels read `name·2`; Alignment offers
Align starts, Same clock, Offset, Cross-correlation… Pick Align starts. Result: Pass, but it seemed to default to Align starts on it's own? (OK if that's true, just curious)

**6.2** A Table with a channel from each file: sort and filter by the second file's column. Result: Pass, but FAIL on an unrelated bug that showed "Reading 0%" always on the first pane. An unrelated note is that when channels are in the "+N" section of a pane header they are not trial to close because it has no "x" in the additional channels dialog and there is no context menu option to remove the channel with a right-click.

**6.3** An XY of file 1's channel against file 2's: a line on the shared timeline. Result: Pass. 

## 7. Widgets and gauges

**7.1** A Gauges pane: add widgets; ⋯ › Range… asks for "min, max" in the app's dialog and the widget follows.
Result: Pass. Maybe a little confusing that the input uses a comma separator (",") but the automatic range shows a "-" separator 

**7.2** The folder's code widget asks before it runs (trust); after Run widgets from this folder it draws. Result: Pass for asking, but FAIL on the code widget itself with the error: Widget error: Unexpected keyword 'export'

**7.3** Your widgets ▸ › New or edit widgets…: add an SVG and a code widget, rename one, add an input, Duplicate,
Delete, Edit as JSON and back, Save; the preview follows. Result: Pass, but a weird render issue on the preview of the widget as it spills off the dialog

**7.4** Settings › Icons: paste an SVG; a preview shows. Result: Pass

**7.5** In `flights`, select every channel of `flight-1.csv` and make one Gauges pane of them (selection bar › Gauges),
as tall as the window. Press Play, then move the pointer over a chart beside it: every widget you can see keeps
moving with the time, none stays behind; stop: they all show the same time. Scroll the pane: the widgets that come
into view show that time too. Result:

## 8. Live

**8.1** In a terminal: `python3 make.py send`. In the app: Connect › TCP, `127.0.0.1:5555`, descriptor
`other/.tlmbench/decoders/bench.toml`, Reconnect on, Connect. The strip says LIVE, charts follow. Result: Pass

**8.2** Scroll back, then press End: it follows live again. Result: Pass

**8.3** Stop the sender (Ctrl+C) and start it again: RECONNECTING, then LIVE; the chart goes on from the new start.
Result: Pass

**8.4** Live tail: `python3 make.py grow live.csv` in a terminal, open `live.csv` as a growing file: it follows. Result: Pass

**8.5** Add a live check (battery above 12 V): it shows its state as data arrives. Result: Pass

**8.6** While following (8.1), watch the right end of each chart for a minute: the line runs on without breaks, steps,
or doubled stretches. Zoom in with the wheel, then End: it follows again at the new zoom, the line still whole.
Result:

## 9. Big file

**9.1** Open `big/big-100M.tlm`: hatching while it builds, then the full chart; zoom in to single samples smoothly.
Result: Pass

**9.2** The spikes (every 0.25 s) stay visible at every zoom. Result: Pass

## 10. Sharing and exports

**10.1** Share… on `flight-1.csv`'s tab: it writes only what changed into `flights/.tlmbench/`. Result: Pass

**10.2** Export data: CSV and Parquet of two channels over a span. The files open in another tool. Result: Pass (only tested CSV and parquet)

**10.3** Export to HTML (Light, one file): open the `.html` in a browser by double-click: the viewer opens Locked,
Unlock lets you rearrange. Its Events panel lists the events with no + Marker at A, + Range A–B or Rules…. Result: Pass, but FAIL when opening the exported single HTML, the event buttons "+ Marker at A", and "+ Range A-B" are visible and clickable but don't do anything.

**10.4** Make Gauges beside a chart, and a chart below both. Save image (PNG): the image looks like the panes on screen,
the layout and every view (the Gauges too), each pane's header included. Result: Fail, it skipped gauges and ignore the layout. It should look like the app

**10.5** Read-only: `hdiutil create -srcfolder ~/tlmbench-testdata/flights -format UDRO ro.dmg`, open it, Open
folder… on the mounted volume, open a file. The tab menu says the folder is read-only and offers Export file… instead
of Share. Result:

## 11. Windows and the browser

The browser builds have a plan of their own, `test-plan-browser.md` (served locally, HTML exports, and the copy on
GitHub Pages); 11.3 and 11.4 here are its quick check.

**11.1** Drag a tab out of the window: a new window; drag it back onto the first window's tab strip. Result: Pass

**11.2** Two windows, quit, reopen: both come back where they were. Result: Pass

**11.3** Browser-only: unpack `tlmbench-…-browser-site.zip`, serve it (`python3 -m http.server` in that folder), open
`http://localhost:8000`, open `browser/bench.tlm` and a CSV. They open in the tab. Result: Pass, but the "Drop here for a new pane" is always visible and does not match the desktop app. This seems to only happen after dragging a channel from a table.

**11.4** In that browser page add `?renderer=2d` to the address and reload: the same charts, drawn without WebGL.
Result: Pass

## 12. The command line

**12.1** `tlmbench info flights/flight-1.csv` lists the channels. Result:

**12.2** `tlmbench check flights/ --set "Flight limits"`: exit code 1 (flight-bad fails); the report names it.
Result:

**12.3** `tlmbench convert flights/flight-1.csv --to parquet --out out/`: writes the file. Result:

## 13. Look and feel, last

**13.1** Walk the app once more in light and dark: start page, Explorer, a few panes, a dialog, Settings, the Report
tab. Anything clipped, blurry, misaligned or off: list it in the note. Result: Note:

**13.2** *(optional)* Turn on Reduce motion (System Settings › Accessibility › Display › Reduce motion; macOS 12 and older: System Preferences › Accessibility › Display): zooms and menus don't animate. The app follows the system's setting; it has no switch of its own. Result: Fail? I couldn't find the setting but I don't think it's actually needed in the app

**13.3** *(for the manual, on a Mac)* Two screenshots the headless run can't take: the native menu bar with the View menu open
(`docs/manual/15-keyboard-and-mouse.md`, now showing the ⋯ menu), and two real windows side by side with the time view
linked (`docs/manual/13-windows.md`, now two page shots joined). Take them with `just app-shot` or ⇧⌘4 into
`docs/images/manual/shortcuts-menu.png` and `windows-two.png`, same file as the manual's other shots (`flight-1.csv` from
`tools/testdata/make.py`). Result: Failed with these errors:

  running: cd "/Users/rafy/workspace/tlmbench/target/release/build/hdf5-metno-src-7bf69f601089deba/out/build" && CMAKE_PREFIX_PATH="/Users/rafy/Qt5.9.1/5.9.1/clang_64/lib/cmake:" LC_ALL="C" "cmake" "/Users/rafy/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/hdf5-metno-src-0.10.4/ext/hdf5" "-B" "/Users/rafy/workspace/tlmbench/target/release/build/hdf5-metno-src-7bf69f601089deba/out/build" "-DCMAKE_OSX_ARCHITECTURES=arm64" "-DCMAKE_INSTALL_LIBDIR=lib" "-DHDF5_NO_PACKAGES=ON" "-DBUILD_SHARED_LIBS=OFF" "-DBUILD_TESTING=OFF" "-DHDF5_BUILD_TOOLS=OFF" "-DHDF5_BUILD_EXAMPLES=OFF" "-DHDF5_BUILD_JAVA=OFF" "-DHDF5_BUILD_FORTRAN=OFF" "-DHDF5_BUILD_CPP_LIB=OFF" "-DHDF5_BUILD_UTILS=OFF" "-DHDF5_ENABLE_PARALLEL=OFF" "-DHDF5_ENABLE_NONSTANDARD_FEATURES=OFF" "-DHDF5_ENABLE_DEPRECATED_SYMBOLS=OFF" "-DHDF5_ENABLE_THREADSAFE=OFF" "-DHDF5_ALLOW_UNSUPPORTED=OFF" "-DHDF5_BUILD_HL_LIB=OFF" "-DHDF5_ENABLE_NONSTANDARD_FEATURE_FLOAT16=OFF" "-DHDF5_ENABLE_SZIP_SUPPORT=OFF" "-DHDF5_ENABLE_ZLIB_SUPPORT=ON" "-DH5_ZLIB_HEADER=/Users/rafy/workspace/tlmbench/target/release/build/libz-sys-5b1f34f80e287e09/out/include/zlib.h" "-DZLIB_STATIC_LIBRARY=z" "-DTEST_LFS_WORKS_RUN=OFF" "-DH5_PRINTF_LL_TEST_RUN=OFF" "-DH5_PRINTF_LL_TEST_RUN__TRYRUN_OUTPUT=OFF" "-DH5_LDOUBLE_TO_LONG_SPECIAL_RUN=OFF" "-DH5_LDOUBLE_TO_LONG_SPECIAL_RUN__TRYRUN_OUTPUT=OFF" "-DH5_LONG_TO_LDOUBLE_SPECIAL_RUN=OFF" "-DH5_LONG_TO_LDOUBLE_SPECIAL_RUN__TRYRUN_OUTPUT=OFF" "-DH5_LDOUBLE_TO_LLONG_ACCURATE_RUN=OFF" "-DH5_LDOUBLE_TO_LLONG_ACCURATE_RUN__TRYRUN_OUTPUT=OFF" "-DH5_LLONG_TO_LDOUBLE_CORRECT_RUN=OFF" "-DH5_LLONG_TO_LDOUBLE_CORRECT_RUN__TRYRUN_OUTPUT=OFF" "-DH5_DISABLE_SOME_LDOUBLE_CONV_RUN=OFF" "-DH5_DISABLE_SOME_LDOUBLE_CONV_RUN__TRYRUN_OUTPUT=OFF" "-DH5_NO_ALIGNMENT_RESTRICTIONS_RUN=OFF" "-DH5_NO_ALIGNMENT_RESTRICTIONS_RUN__TRYRUN_OUTPUT=OFF" "-DCMAKE_INSTALL_PREFIX=/Users/rafy/workspace/tlmbench/target/release/build/hdf5-metno-src-7bf69f601089deba/out" "-DCMAKE_C_FLAGS= -ffunction-sections -fdata-sections -fPIC --target=arm64-apple-macosx -mmacosx-version-min=10.13 -w" "-DCMAKE_C_COMPILER=/usr/bin/clang" "-DCMAKE_CXX_FLAGS= -ffunction-sections -fdata-sections -fPIC --target=arm64-apple-macosx -mmacosx-version-min=10.13 -w" "-DCMAKE_CXX_COMPILER=/usr/bin/clang++" "-DCMAKE_ASM_FLAGS= -ffunction-sections -fdata-sections -fPIC --target=arm64-apple-macosx -mmacosx-version-min=10.13 -w" "-DCMAKE_ASM_COMPILER=/usr/bin/clang" "-DCMAKE_BUILD_TYPE=Release"
  You have changed variables that require your cache to be deleted.
  Configure will be re-run and you may have to reset some variables.
  The following variables have changed:
  CMAKE_C_COMPILER= /usr/bin/clang
  CMAKE_C_COMPILER= /usr/bin/clang
  CMAKE_C_COMPILER= /usr/bin/clang
  CMAKE_C_COMPILER= /usr/bin/clang

  CMake Error at hl/CMakeLists.txt:21 (add_subdirectory):
    add_subdirectory given source "tools" which is not an existing directory.


  CMake Error at hl/CMakeLists.txt:26 (add_subdirectory):
    add_subdirectory given source "test" which is not an existing directory.



  thread 'main' (38587070) panicked at /Users/rafy/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/cmake-0.1.58/src/lib.rs:1132:5:

  command did not execute successfully, got: exit status: 1

  build script failed, must exit now
  note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
warning: build failed, waiting for other jobs to finish...
       Error failed to build app: failed to build app
<unknown>:0: error: no such file or directory: 'tools/winid/winid.swift'
error: recipe `app-shot` failed with exit code 1

## 14. New in rc.5: do these first

rc.5 is the v1.0.0 candidate: if nothing here or in the sections above fails badly, its build becomes v1.0.0. A pass
that stopped partway (Windows stopped at 6.3) goes on from there after this section. Items 14.1–14.4 are the rc.4
show-stoppers. They use `wide/wide-58M.bin`: 773 f64 channels behind a 51,803-byte header, read through
`wide/.tlmbench/decoders/wide.toml`. `make.py` writes it; `make.py wide10g` also writes `wide/wide-10G.bin` (needs
11 GB free).

**14.1** Settings › Files opened for the first time: set it to **Starter charts** (rc.5's default; a profile from rc.4
may still say One table). Close the app, open it, then Open folder › `wide/` and open `wide-58M.bin`: a few charts
(at most three panes) draw in under about a second, with "Opening…" on its tab until then. The window never stops
responding. Result:

**14.2** Settings › Files opened for the first time › **One table**, then Reset to its first layout (or open the file
in a new tab): one table of every channel, twice a pane's usual height, in about a second. Result:

**14.3** In that table, scroll fast down and across with the wheel and by dragging the scroll bar: the window never
freezes. Rows not read yet are blank for a moment, then fill; a slow read says "Reading the table…" in the status
line. Result:

**14.4** With four or five panes open on the wide file, close a pane (its ⋯ › Close, or ✕): it goes at once, not after
seconds. ⌘Z / Ctrl+Z brings it back at once. Result:

**14.5** *(optional, with `make.py wide10g`)* Open `wide/wide-10G.bin`: the first pane draws within a few seconds, a
progress line shows while it reads, and you can zoom and scroll while it does. Reopen it: it draws at once. Result:

**14.6** Masks per tab: open `flight-1.csv` in two tabs. In tab 1's table, filter battery_v `> 15` and tick **Apply to
charts**; tab 2's charts stay whole. Filter tab 2 differently: each tab keeps its own. Close and reopen the app: each
tab's filter is still there. Result:

**14.7** Explorer: pick three channels (⌘/Ctrl-click), right-click › Move to a category…, name one: all three move,
not only the first. ⌘Z / Ctrl+Z puts them back. Result:

**14.8** Measure: a channel with small values (derive `battery_v / 1000000`, unit V) and two cursors: Δ, Min, Max,
Mean show numbers (in e-notation if tiny), not 0. Result:

**14.9** Hover a pane's header: a grip appears at its left; drag it to move the pane (hold ⌥/Ctrl to copy). Right-click
a layout tab › Pin; its button appears in the top bar. Each chart's y axis shows the unit (Settings › Show units on
axes turns it off). Result:

**14.10** Settings › Cache: set the size limit to 1 GB; the cache trims to it, keeping the newest file's cache (the
setting under it). Clear cache empties it. Result:

**14.11** Live, recorded raw: run `make.py send`, Connect › TCP `127.0.0.1:5555` with the `bench.toml` descriptor, then
Disconnect after a few seconds. In the recordings folder the session holds `source-1.bin` (the bytes as sent) and
`.tlmbench/decoders/source-1.toml`; Start page › Live recordings reopens it with the same charts. Result:

**14.12** Retest the earlier failures: **3.5** (the Time column's filter), **5.3** (a derived channel on the same pane
as its source fits the axis), **5.4** (the folder's events show), **10.4** (Save image), and **4.5** (layout undo):
write the result on each item there. Result:

---

**Signed off:** ______ (all items P or –, or the F items accepted for after v1)
