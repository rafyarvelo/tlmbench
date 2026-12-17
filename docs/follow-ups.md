# Follow-ups: design-doc notes owed

Everything this file held up to Nov 24 was folded into the design doc's "Final sync (Nov 24, 2026)" section (in Claude Docs,
exported to `docs/design.md`; the older text is in git history: `git show 86ae974:docs/follow-ups.md`). The same sync moved four
decisions from Proposed to Accepted (the descriptor form, `files` patterns, `[packets]` without a length, the app's Export; the
owner's Nov 7 calls, which had only been made in the repository's copy) and added the `just gate4` result.

New notes go here, with the date, when behaviour differs from the design; they are folded at the next export. This file is
deleted at the release tag (R8).

- **Nov 25, new panes (owner, rc.1 test plan 3.5).** Add pane (under the stack, and its ▾ kinds), ⋯ › New pane and ⌘⇧N
  add an empty pane below the selected pane's row (at the bottom when none is selected), and select it; before, Add
  pane and ⋯ New pane always added at the bottom. ⋯ › All panes has New pane in the desktop app again (the prototype's
  group); the design's Panes bar line ("Pane actions (new, clear channels, remove all) live in the Explorer's Panes
  bar") and the ⋯ menu line ("New pane, Remove every channel or pane and Export are the menu bar's and the top bar's")
  need updating to say where these are now.

- **Nov 25, Explorer row actions (owner, rc.1 test plan 3.5: match the prototype).** The selected channel row (while
  pointed at), the open file's row and, on hover, a category row show the prototype's icons over the row's end: add to
  the selected pane, a new chart, a new table, and for a plotted channel remove from every pane. Every "open in a new
  chart / table" (the selection bar, Explorer ⋯, a table's selected columns, a check's row) now puts the new pane below
  the selected one, not at the end. The prototype's "Clicking a row" setting is not in the app (Select first is how the
  app always works). The design's Explorer text could say so.
- **Nov 26, Install command-line tool (owner, rc.1 test plan 1.9).** When the tool's folder isn't on PATH, the line to
  add is shown in a small dialog that stays until Done, read-only and selected, with Copy (it was a note that went in
  12 s). The design's R4 text could say so.
- **Nov 26, XY wheel zoom (owner, rc.1 test plan 3.6).** The XY pane's wheel zooms as much as the wheel moved, as the
  time charts do (and follows Settings › Zoom speed); it was 25% for every event, far too fast on a trackpad.
- **Nov 26, theme on drawn panes (owner, rc.1 test plan 3.7).** The XY and Spectrum panes repaint when the theme
  changes (it showed only when they were next drawn for another reason). A bug fix; nothing for the design.
- **Nov 26, Loop A–B (owner, rc.1 test plan 3.4).** While looping, a playhead outside A–B goes to A at once (turned on
  while playing past B, it looped only after a pause and play). A bug fix; nothing for the design.
- **Nov 26, readouts over days (owner, on a daily file).** In Automatic, a readout of an absolute time over a view of
  more than a day says the date first (`2026-01-01 00:00:00 → 2027-12-31 00:00:00`): the time of day alone read
  `00:00:00 → 00:00:00` on daily data. The design's time format text could say so.
- **Nov 26, the version (owner).** Settings ends with `TelemetryBench <version>` (the workspace's version, built in),
  in the app, browser-only mode and the viewer's builds: the copy on GitHub Pages didn't say which build it was. The
  design's Settings text could list it.
- **Nov 27, recipes reach open tabs (owner, rc.3 test plan 5.3; for rc.4).** A recipe kept for files with this import
  profile, or for any file with its channels, is to be computed for every open tab it applies to when it's saved (today
  only the tab in front, the others on reopening). Its channel joins their channel lists; their panes stay. The design's
  Derived channels text could say so once it's built.
- **Nov 29, the Checks pane and moving checks (owner's rc.4 notes).** The Checks pane keeps its own height (a grip,
  240 px to start) and scrolls inside; a set's or a group's heading folds it to one line with its counts (2 fail · 1 warn ·
  5 pass), kept with the pane; with no channels its header says "Every check. Drag a channel here to show only the checks
  that read it." In Rules & checks a check's right-click has Move to set ▸ (with Undo); new checks still go to a new set.
  The design's Checks pane and Rules & checks text could say so. Also: a double-click on a plot fits again (it did
  nothing), and browser-only mode's Reset app leaves out import profiles (a tab keeps none).
- **Nov 29, the last ledger rows (owner).** Built as the design says: widgets update in turns (half of those on screen
  per frame) when a frame would take over 4 ms (D-gauge-04); stored output for the CLI's `convert`, `check` and
  `derive`, which the Python bindings match byte for byte (D-test-04); following live, a pane asks only for what changed
  since its newest point and appends it (D-live-09; the core still reduces the whole view, and sends the tail); golden
  images of plot areas (D-test-02); the app's self-test in its real window on each system's webview, run by CI on macOS,
  Windows and Linux (D-test-05). The Windows installers put the command line on PATH (setup.exe: the user's; .msi: the
  system's) and their uninstalls take it off. The design's Testing text could name the self-test and the golden images;
  its install text the PATH.
- **Nov 28, for rc.4 (owner).** The pane stack shows its scrollbar always when the layout is taller than the window.
  A simple check (one channel against a number) gets **Set as limit**, writing that channel's warn or alarm limit (the
  reverse of + From limits). The Report shows several sets' results at once (as `tlmbench check --set a --set b`), not one
  set from a dropdown. The design's Panes, Limits and Report text could say so once they're built.
- **Nov 28, built for rc.4.** The scroll bar: the stack's own, 10 px, drawn while the layout doesn't fit. **Set as
  limit** sits on a simple check's row in the set editor (one channel's every sample against a number, no When): a Fail
  check sets the alarm limit, a Warn check the warn limit, low for `>` and high for `<`; the channel's other limits stay.
  **The Report** has a Sets menu (tick several; at least one stays); the grid heads each set over its groups and a file's
  result is the worst of its sets'; pass rates and the group filter name the set; the CSV gains a `set` column
  (`file,set,group,check,kind,verdict,count,seconds`); one Run opens each file once for every set; results stay kept per
  set. A recipe for **files with this import profile** reaches the open files of that header at once (rc.3 test plan 5.3).
  The design's Derived channels text could say the last.
- **Nov 28, Save the view as an image (owner, rc.3 test plan 10.4).** The image is the panes as laid out on screen, every
  view (charts, tables, values, gauges, XY, Spectrum), each pane's header included; the buttons that show on selection
  or hover are left out, a code widget's frame (which the page can't read) is drawn as a note, and a layout taller than
  the window is pictured as far as the window shows it. SVG keeps charts as vectors. In the browser builds Save… is a
  download. The design's Export text ("writes every pane or the selected one") could say "as laid out".
- **Nov 28, right-click menus (owner).** Every spot in a pane or a list that has actions has a right-click menu: a chart's
  plot (the pointer's time: Set cursor A or B here, Marker here, Clear cursors, Fit, Back; then the pane's menu), a gauge
  (its widget's menu), a table's column header (its ▾ menu), an event (Show on the charts, Edit…, Delete), any other
  view's body (the pane's menu). The desktop window shows no menu of the webview's own outside text fields. The
  design's UI text could say so.
- **Nov 28, smaller rc.4 fixes (owner's rc.3 notes).** A channel folded into a pane header's +N list has a × (on hover)
  and a right-click menu (Display settings…, Take out of this pane). Gauges' Range… writes every range as "min, max". An
  export's viewer has no + Marker at A, + Range A–B or Rules… (they did nothing). Browser-only mode's Export offers only
  the image, and a channel's settings leave out Scale, Offset and missing values (after v1 there). The manual's browser
  chapter is the one list of what the browser builds don't do. A table's ▲ ▼ go on from the last match however long
  after. Bug fixes; nothing for the design beyond the browser list.
- **Nov 26, table sort and filter in the browser builds (D-ui-62).** In browser-only mode and in an HTML export's
  viewer, a table's sort, filter, ▲ ▼ and Apply to charts did nothing: the page's core (`crates/web`) had none of the
  table query commands. It now answers them as the app does, and Apply to charts leaves the rows out of the page's
  charts, statistics, values and XY. A bug fix; nothing for the design.
- **Nov 30, Windows signing through SignPath Foundation (decision 3, as changed Nov 22).** The owner chose two signing
  requests per release, each approved by hand in SignPath: the app and the CLI first, then the installer and the `.msi`
  built around the signed app, so every program a user runs is signed. `docs/code-signing-policy.md` is the policy
  SignPath asks for (roles, privacy statement, what is signed), linked from the README, `docs/install.md` and the Pages
  landing page. `release.yml` changes once SignPath accepts the project. For the design's signing section.
- **Nov 30, browser-only mode and HTML exports without WebAssembly.** A browser with WebAssembly turned off (Chrome's
  V8 optimizer off for the site, Safari's Lockdown Mode) showed a blank page and a ReferenceError; the page now says it
  needs WebAssembly and where Chrome turns it back on. For the browser-only requirements.
- **Nov 30, opening a folder of many files (Windows test plan 2.1).** Explorer said nothing while a big folder was
  listed, and the listing read the folder's descriptors again for every file that isn't CSV, TSV, TXT, .tlm or
  Parquet. A folder's descriptors are now read once for all its files, and a listing that takes over a quarter of a
  second shows "Reading <folder>… N files so far" above the tree until it is done. Browser-only mode lists through the
  browser's folder handles and has no count yet. For Explorer's section of the design.
- **Nov 30, + From limits.** A channel's warn limits make a Warn check, as its alarm limits make a Fail check (owner).
- **Nov 30, Check against limits… (S5.3-12).** The design puts it in "Sets…"; the app has no Sets… menu, so it is in
  the Rules & checks panel's ⋯ (header), and opens a new set named Limits filled as + From limits fills one.
- **Nov 30, wide tables (owner's Windows testing).** A table pane drew and read every column on every zoom: with 128
  channels a zoom took ~300 ms on Windows against ~5 ms without the table. Columns are now virtualised as rows are:
  Sample and Time stay pinned, only the columns in the horizontal view and 600 px either side are drawn (spacers keep
  the scroll width), and only their channels are read from the core. Fit all to contents reads the other columns'
  values for the rows on screen first. Headless: 1,170 cells a zoom became 135. For the design's table section
  (it named TanStack Table; still TanStack, with columns virtualised by the pane, not the library).
- **Nov 30, feedback for slow work (owner).** One rule for the app: a command to the core that takes over half a
  second says what it is doing under the top bar ("Opening flight-1.csv…", "Drawing…", "Sorting and filtering…",
  "Running checks…") with a sweeping bar, until it finishes; a file being opened has a placeholder "Opening <name>…"
  where its tab will be once it takes over 150 ms. Only commands with a label show (native dialogs and live or
  per-frame commands never do); work with its own progress (a recording's build, the table's query, HTML export)
  keeps it. `app/ui/src/busy.svelte.ts`. For the design's UI conventions.
- **Nov 30, a table while a file is read (D-load-04).** The design's loading table says sort and filter wait with
  "Sorting and filtering when X is read…". The app's table reads raw samples, which don't wait for the summary build, so
  sort and filter run at once on a file still building (their own "Sorting and filtering… N%" shows); that message
  never applies. Cells the core hasn't answered yet show …, as the design says. For the design's Loading table.
- **Nov 30, Live recordings on the start page (D-live-05).** The design says the start page lists recorded sessions
  and you delete them; it wasn't built. The start page's right column now has Live recordings (under Live sources):
  each session in the recordings folder (Settings' folder, else the app's Recordings), newest first, with its start
  time, files and size; click opens its sources together; × deletes it after asking, and only a finished session folder
  directly in that folder (one still recording says so and has no ×).
- **Nov 30, how fast a live tab picks up data (D-live-10, D-live-12).** Measured in the release app: the newest sample
  on screen was 115 ms old at the median (target under 50 ms) and the drawn data moved on 15 times a second (the design
  says 30 to 60 Hz). A following live tab now asks the core how far it has recorded about every frame (16 ms; every
  100 ms otherwise), the core reads a growing file every 10 ms (was 50) and a followed view is requested every 16 ms
  (was 33). Now 37 ms at the median and 55 updates a second with 4 channels at 1 MHz, 58 ms and 32 a second with 32
  channels at 125 kHz; the budget is still missed at the 95th percentile (57 and 83 ms). For the design's Performance
  table and Live section: the display rate is "about every frame", not 30 Hz.
- **Dec 1, the table's Time filter (test plans 3.5).** A filter on the Time column compared raw nanoseconds, so "> 60"
  passed every row. It now reads seconds from the file's first sample whatever the time format, as the prototype does
  (hint "e.g. > 60 (s)"); on a file with no time, whose Time column shows sample numbers, it reads sample numbers
  (hint "e.g. > 500 (samples)": after sample 500 of the file). `table_query` and `table_mask` take `unit: "samples"`
  on the time's filter for that. Sorting by Time is unchanged. The CLI's `query rows --filter time=...` follows (it
  took ns) and `--filter row=...` takes the sample index. For the design's Table section (filter row).
- **Dec 1, raw capture of plugin and packet streams (owner, for rc.5).** A live stream decoded by a plugin or a
  custom packet description is recorded raw only: the bytes as received to `source-N.<ext>`, the extension chosen in
  the Connect dialog (default: the plugin's or descriptor's own file pattern), and reopened through that plugin or
  descriptor like any file of that format; no `.tlm` beside it. Fixed-width descriptor streams keep `.tlm`, which is
  their raw records plus a header. Replaces "each packet type is recorded as a source of its own" for these streams.
  For the design's Live section (session format).
  Built Dec 1 for packet descriptions: one `source-N.<ext>` per connection, whatever its packet types (the types keep
  their tab and card each); the Connect dialog's **File extension** shows only for such a descriptor, and `tlmbench
  record --ext` does the same; `tlm` is refused. The session keeps a copy of the descriptor naming the file
  (`.tlmbench/decoders/source-N.toml` in the session folder), so it reopens through it wherever the folder goes. While
  live, a decoder follows the raw file as it is written and frames it by the file reader's rules into each type's
  records in the cache's `live/` (dropped with the tab); a clock that goes back stays in the one part, held, as the
  file reopens (the W4 next part applies to fixed-width sockets only). Pausing lets bytes go only while every type of
  the connection is paused. **Open: plugin streams.** Live has no plugin decoding yet (a decoder plugin reads a whole
  file: `start` reads the length once and `next` ends there), so following a growing file needs either a change to
  the decoder world (the length may grow; after `next` gives none the host calls it again once the file grew) or
  decoding the whole file again on each refresh. Waiting on the owner, with the Connect dialog's way to pick a plugin.
- **Dec 1, decoder plugins on live streams (owner chose option a, for rc.5).** The WIT gains a `growing-decoder` world
  (`decoder` plus `export follows-growth: func() -> bool`): after `next` returns none the host calls it again once the
  file has grown, and `source.len` is the new length. A component built for `decoder` still loads; its stream is decoded
  by opening the whole file again at most once a second, only the rows not yet given going on. Native plugins may
  export `tlm_follows_growth` (ABI stays 1). The decoder template is built for `growing-decoder` (a DEMO record count of
  `0xFFFFFFFF` means still being written); `test-native` follows growth. Live: a serial, UDP or TCP stream a plugin
  decodes is recorded raw to one `source-N.<ext>` (`Session::add_plugin_source`); the extension defaults to the
  plugin's first `*.<ext>` pattern and must be one of its `*.<ext>` patterns when it has any (else it claims files by
  their bytes, and any extension will do), so the file reopens through the plugin with no copy of anything beside it;
  `session.json` names the plugin. The live view's layout is the plugin's schema (a time in ns when timed, then its
  channels), known once the plugin can open what has come (it is retried as bytes arrive, up to 1 MB); time going
  back is held. The Connect dialog's **Decode with** (shown only when a decoder plugin is loaded) picks one instead of
  a descriptor; its preview says "name version (plugin), recorded as received" and has no Preview a frame. Not built:
  `tlmbench record` takes a descriptor only (no `--plugin`). For the design's Plugins and Live sections.
- **Dec 1, recordings are always raw (owner: "Recordings should always be raw, doing any translation is
  confusing").** Every live recording is the bytes as received, `source-N.<ext>`; live capture never writes a `.tlm`.
  A socket or serial port with a fixed-width descriptor: one file per connection (extension from the Connect dialog or
  `record --ext`, default the descriptor's pattern, else `bin`), the descriptor copied to the session's
  `.tlmbench/decoders/source-N.toml` with `header_size` 0 (a stream has no file header). Fixed-width frames on TCP or
  serial are kept whole: a frame a dropped link cuts short is left out and counted as malformed, and pausing or a full
  ring lets whole frames go, so the file stays aligned. UDP datagrams are written back to back as received: a frame
  split across two datagrams is whole in the file (the live view and a reopen read it as one byte stream), but a
  datagram that ends part-way through a frame shifts every frame after it, where the old per-datagram framing dropped
  only the stray bytes. Recommended: senders put whole frames in each datagram; the owner may want a choice. A
  followed file: the bytes as read under its own extension (`source-1.csv`, reopening as the CSV does), a part per
  file at the path (`source-1-2.csv` after a rotation or truncation). A replay: the records as played (`source-1.bin`)
  with their layout's copy. A clock going back never starts a part (replaces W4, Nov 22): a live chart holds at the
  latest time until a reset device's clock passes it. The live view always reads records decoded into the cache's
  `live/`, dropped with the tab. `tlmbench-gen --verify` reads a raw recording through the session's descriptor copy,
  or a raw CSV row by row. For the design's Live section (session format, "Recording", the W4 note).
- **Dec 1, the owner's answers on raw recordings.** (1) UDP: datagrams back to back, exactly as received; the manual
  (chapters 03 and 10) and the descriptor docs (`docs/developers/formats.md`) say a sender should put whole records in
  each datagram. (2) TCP and serial, fixed-width: strictly raw, a record cut short by a dropped link is kept; each
  connection is a file of its own (`source-N-2.<ext>` after a reconnect, with its descriptor copy), so the reader leaves
  that trailing partial out and the next file starts on a record. A pause still lets whole records go. (3) A device's
  clock going back: the recording keeps the times as written; the live view's decoded records start their next part
  there (the W4 clock watch, now on the view only), so following jumps to the device's new time, and the tab says "The
  device's clock went back" once per jump (`Health::clock_resets`). (4) `tlmbench record --plugin <name>` (with
  `--plugins`, `--native-plugin`), the CLI's Decode with. Also: the start page's session size counts its `.tlmbench/`,
  and the app keeps `session.json` up to date as parts come (a reconnect or a rotation). For the design's Live section.
- **Dec 1, a folder picker the browser refuses (Windows test plan, note 6).** In browser-only mode on a managed Edge,
  `showDirectoryPicker` exists but throws NotAllowedError, and Open folder did nothing (every error was taken for a
  cancel). Now a cancel stays a cancel; any other refusal says "This browser doesn't allow opening folders here (a
  browser setting or your organization's policy). Open files instead, or drop them on the page." and for the rest of
  the session the page behaves as in a browser with no picker (the start page's "This browser can't open folders",
  no Open folder…). For the design's Browser-only mode section.
- **Dec 1, a folder in the file manager (Windows test plan, note 1).** Right-click a folder row in Explorer, or the
  folder header's menu: **Show in Finder** (macOS), **Show in File Explorer** (Windows), **Open in file manager**
  (Linux) shows that folder in the system's file manager (the same reveal as Show in Finder after an export; the app
  runs nothing itself). Not in browser-only mode or an HTML export. For the design's Explorer section (folder menu).
- **Dec 1, one pane per channel (Windows test plan, note 2).** With several channels selected in Explorer, the
  selection bar and the right-click menu of a selected channel have **One pane each**: a new chart pane for each
  channel, below the selected pane, in Explorer's order (not the order they were picked); the last is selected, a note
  says "Added N panes, one per channel." with Undo (one ⌘Z step). The right-click menu of several selected channels
  carries the bar's actions (a channel alone keeps its own menu). For the design's Explorer section (selection).
- **Dec 1, a category as a selection (Windows test plan, note 3).** A click on a category row in Explorer now selects it
  as well as folding or opening it (the prototype's `rowSel` of kind group): the selection bar names it ("motor · 2
  channels") and acts on its channels (Add to pane N, Chart, Table, One pane each, Derive… for two, Remove); its
  right-click menu has the same; its hover icons stay. A channel's click selects the channel instead; Esc clears it.
  With "a click acts" (Settings › Mouse) a category's click only folds, as before. For the design's Explorer section.
- **Dec 1, "Click to set limits" on value tiles (Windows test plan, note 4).** A values pane with many channels showed
  the hint on every tile. A tile without limits now shows it only while you point at it in the selected pane (the
  line keeps its room, so tiles don't jump); a tile with limits keeps its text ("alarm ≥ 35"); with Quiet interface
  on, the hint is left out. For the design's Values pane and Quiet interface (D-ui-10) sections.
- **Dec 1, "every pane as" says what it left (Windows test plan, note 7).** Charts / Tables / Both leave values,
  gauges, spectrum, checks and XY panes as they are (expected); when at least one was left, a note says so: "Values
  panes stay as they are." (or "Values and XY panes …"). For the design's top bar (all-panes switch).
- **Dec 1, Clear all channels in a pane's ⋯ menu (Windows test plan, note 8).** After Rename pane…: takes every
  channel out of that pane and keeps the pane; a note "Removed every channel from pane N." with Undo, one ⌘Z step.
  Greyed on an empty pane; the ⋯ menu is off while the layout is locked. For the design's pane menu.
- **Dec 1, a file in the file manager (owner).** A file's right-click menu in Explorer has **Show in Finder** (Show in
  File Explorer on Windows, Open in file manager on Linux) after Open with its default app: it shows the file selected
  in the system's file manager, as for a folder. Not in browser-only mode or an HTML export. For the design's Explorer
  section (file menu).
- **Dec 1, Explorer's selection bar as the prototype's (owner).** The bar for selected channels or a category now has
  the prototype's actions (`selActions`): **Add to pane N** (primary; **New chart** when there is no pane), new chart
  and new table, **Remove** (from pane N only, shown when some of them are in it), **Derive…** (one or two channels of
  one file; not for a category), and × on the caption row to clear. Chart and table are the rows' icons (tips "New
  chart", "New table") so five actions fit one row of the default 300 px sidebar. One pane each, Remove from every
  pane and Derive… across a tab's files stay in the selection's right-click menu. For the design's Explorer section
  (selection).
- **Dec 1, a new set runs on the open file (owner).** A set made with **+ New set** (or Add check…, Check against
  limits…) while a file is open starts with the editor's **This file** ticked, and saving attaches it to that file
  under its saved name (before, + New set left it unattached, so it never ran; Add check… attached it as the editor
  opened, even when cancelled). Untick to save it unattached; with no file open nothing changes. A Checks pane with no
  channels now also lists, under its sets, the sets not running on this file with **Run here**, as the sidebar does.
  For the design's Rules and checks section (where a set runs) and the Checks pane view.
- **Dec 1, units on the y axes (owner).** A chart's axes had no label unless one was set in Axis and scale… (as in the
  prototype; only the legend chips said "m/s · L", "km/h · R"). Each axis now shows its channels' unit (the display
  unit when Display… sets one) in the plot's top corner, where a set label goes; a label set for the axis still wins.
  A channel with no unit leaves its axis unlabelled. For the design's chart section (axes).
- **Dec 1, a visible grip to drag a pane (owner, rc.5).** A pane moved only by dragging its number, which was hard to
  find. A ⋮⋮ grip now shows beside the number while the pointer is on the header (the prototype's live pane grip), and
  a drag from the header's empty part moves the pane too (not from chips, buttons, the name field or menus). A locked
  view has neither. For the design's panes section (moving panes).
- **Dec 1, a layout tab's right-click menu pins it (owner, rc.5; Windows test plan 4.6).** The tab menu of a layout
  (yours or a shared one) now has Pin to the top bar, or Unpin from the top bar when pinned, beside Rename… and Save
  layout, as the Layouts list's right-click menu has. Renaming a layout now carries its pin to the new name (and back on
  Undo). For the design's layouts and top bar sections.
- **Dec 1, units on axes is a setting (owner, rc.5).** Settings › Display › Show units on axes (`axisUnits`, on by
  default) turns off the units the y axes show (see "units on the y axes" above); off, axes show only labels set in Axis
  and scale…, which then doesn't offer the unit as its placeholder. For the design's chart section (axes) and Settings.
- **Dec 1, a category for several channels (owner, rc.4).** Right-clicking one of several picked channels opened a menu
  whose Move to a category… moved only the first. The menu of several channels now offers it (channels of one file;
  greyed with "Pick channels of one file" otherwise); the dialog names how many, and the move is one Undo step (a single
  channel's move is undoable too). For the design's Explorer section (categories).
- **Dec 1, small numbers in Measure (owner, rc.4).** A channel's decimals were learned from its axis range (four digits
  at its largest magnitude, at most 6), so a std dev at the 6th decimal read 0.000. Stats (Min, Max, Mean, RMS, Std
  dev) and the Δ column now keep at least three significant digits beyond those decimals (exponent form below 1e-9);
  cursor A and B values stay in the channel's decimals, as the charts show them. The learned decimals also follow the
  range's span (enough to tell values three digits apart, up to 9), so 1.000004 to 1.000006 no longer reads 1.000. For
  the design's Measure and channel display sections.
- **Dec 1, Windows ships unsigned (owner).** SignPath Foundation declined the project ("not enough recognition"). v1's
  Windows files are unsigned (SmartScreen: More info › Run anyway, again for each version); the code signing policy page
  now says releases aren't publisher-signed and points to `SHA256SUMS` and the build attestations. Reapplying after v1,
  the Microsoft Store and winget are in `docs/post-v1.md`. For the design's release and distribution section.
- **Dec 1, plugins in the Python API (owner, rc.5).** `tlmbench.open()` takes `plugins` (a folder or a list; default
  the app's plugins folder, as the CLI's `--plugins`) and `native_plugins` (file names, as `--native-plugin`): WASM
  decoder, payload and estimator plugins load in the app's sandbox with its limits, from those folders and the
  `plugins/` of each `config` folder named; native ones only when named. The nearest `.tlmbench/`'s plugins, found
  without `config=`, are listed as waiting for an OK and not loaded (the app's trust rule; the CLI never reads them).
  `tlmbench.plugins()` lists what loaded (`tlmbench plugins --json`, which now also carries each decoder's `files`
  patterns), and plugin problems raise `tlmbench.PluginError`. The CLI and Python share
  `tlmbench_plugin::install_for_tools`. The wheel now carries wasmtime. For the design's Python bindings and plugins
  sections.
- **Dec 1, cache limits as settings (owner, rc.5).** Settings › Cache gets **Size limit** (whole GB, at least 1, 20 by
  default; a change trims at once) and **Keep the newest file's cache over the limit** (on by default): a trim never
  removes the entries of the source opened last (all of them: a plugin's decode and its pyramid), even when they alone
  are over the limit, and removes everything older first. Off, a closed entry bigger than the limit goes on the next
  trim, as before. Entries in use are never removed; the 10 GB free-disk minimum stays and isn't a setting. **Clear
  cache** ignores keep-newest: it removes every entry not in use, and its note says how much it cleared and how many open
  files kept theirs ("Cleared 3.2 GB. Kept 1 open file's cache."). The app writes the limits to `limits.json` in the
  cache root and every `Store` reads it when it opens the root, so the CLI and Python trim by the same rules without new
  flags (a missing or bad file means the defaults). Motivated by a 2.5 GB compressed plugin file that decodes to about
  27 GB and was decoded again after each close. For the design's Storage section (it says 20 GB, fixed).
- **Dec 1, wide files open fast (owner, rc.4 on Windows: a 773-channel descriptor file took about 10 s to show a pane,
  and closing a pane froze the window for about 5 s).** The pyramid cache is `pyr/v3/<key>/levels.pyr`: every channel's
  levels in one file, created, flushed and mapped once (v2 had a file per channel, each flushed at the end of a build:
  a 58 MB file of 773 channels took 3.2 s to build where the summaries took 0.3 s, 10 s with the cache on a USB disk).
  The build still reads the records once for every channel. In the UI, a pane header draws at most 48 chips (the rest
  are in "+N") and folds them with a few layouts instead of one per chip; Explorer works out which panes hold each
  channel once per change, not per row, and draws a row's action buttons only on the selected row; the overview draws
  the selected pane's first 8 channels ("Overview of Pane 1 · first 8 of 773 channels"). For the design's Overview strip
  line, which says one channel (the app draws the pane's channels, now up to 8), and the Storage section's layout.
- **Dec 1, a new file opens as one table (owner).** Settings › Files opened for the first time defaults to One table,
  every channel, as the design's primary-file section says (it had drifted to starter charts). That table opens at twice
  a table pane's height (492 px), resizable by its grip and remembered like other heights. Starter charts follow the
  design: a pane for each of the first three groups (Explorer's categories, in the file's order by each group's first
  channel), up to two channels of the unit of the group's first channel. Open together's spread and a live tab's panes
  keep a pane per channel up to four, but take at most eight channels (two to a pane), and a live tab gets those charts
  when the setting is One table (a stream that follows now reads as charts). The design could say so.
- **Dec 1, a wide table scrolls without blocking (owner, rc.4 on Windows: 773 channels, ~9,400 rows; S4.2-17).** Every
  scroll step moved the charts' band of the rows on screen, and each move redrew the charts and the overview; with the
  overview drawing all 773 channels (fixed the same day: it draws a pane's first 8) one scroll step took ~12 s in
  Chromium (WebView2's engine), and with 940,000 rows ~220 ms a frame. Now the band follows once scrolling pauses
  (120 ms), and rows are read in blocks of 64 into a cache: the table draws only what is read, a row not read yet is blank
  at its height (the scrollbar keeps its length), one read runs at a time for where the table is when it starts (visible
  rows first, then 100 either side; a fast scroll skips the rows it passed), a reply for a view that has since changed is
  drawn only until the new view's own reply, and only the drawn columns are read. A read over half a second says
  "Reading the table…" under the top bar. Headless Chromium, 773 channels × 940,000 rows: 10, 60 and 400 rows a frame
  hold 60 fps with no frame over 22 ms (before: 220-245 ms a frame). For the design's table and Loading sections (rows
  not read yet are blank; the band follows when scrolling stops).
- **Dec 2, wide files: first view, build, pane close and the opening layout (owner).** The design's default for files
  opened for the first time changes to light starter charts (owner, Dec 2; it had been set to one table on Dec 1): a pane
  for each of the first three groups, up to two channels of one unit each; channels that share no prefix get a pane each
  for the first three; never more than six channels charted. One table, every channel stays a choice in Settings and
  opens at twice a table's height. The overview draws one channel, as the design says (the pinned one, else the selected
  pane's first). A coarse first view whose pixels are too narrow for summaries to pay comes from the summaries alone,
  never the raw file (a full view of 580 MB of 773 f64 channels read all of it). A build's blocks stay under 256 MB of
  records, and while a file builds a view reads at most 32 MB of its unread part raw: a 10 GB file of 773 channels sat on
  "Drawing" for over six minutes on an 8 GB Mac (the rc.4 code too). Closing a pane no longer re-renders the panes after
  it (they are keyed by themselves), and Explorer draws in full only the channel rows near its view: in the release
  window, closing a table of 193 channels in four such tables went from 2.9 s to 0.16 s. Measured in the release window
  (MacBook Air M1, internal disk): 58 MB, 580 MB and 10 GB first pane 0.2-0.7 s; 10 GB build 15 s (one table) to 38 s
  (starter charts). For the design's primary-file, Overview strip, Loading and Storage sections.
- **Dec 2, masks per tab (owner, Dec 1: "as the design says").** Apply to charts was one mask per file, shared by every
  tab and window showing it. Each tab now holds its own: every view, value, statistic, gauge and XY request names its
  tab, and the core leaves out only that tab's tables' rows. A tab behind another keeps its mask (no flash of every row
  when it comes back); closing the tab or its window drops it. In a tab of several files the mask is the primary's rows
  and leaves out the primary's samples only. The filter and Apply are saved with the tab's layout, as before. The design's
  Filters table already says "This tab's view"; its Tabs line ("Each keeps its own panes, sort and filters") could add
  "and what Apply to charts leaves out".

- **Dec 3: a descriptor's time field may be a float** (owner: f64 seconds is a common format). `source = "field"` now
  takes f32 or f64 as well as an integer, read in its `unit` and rounded to the nanosecond (NaN reads as 0 and holds, like
  time going backwards); a counter stays an integer. The form offers a float field named like a time and picks seconds
  for it. Design line 132 ("time from a rate, an integer field (ns, µs, ms or s)") should read "a field (an integer, or
  f32/f64 rounded to the nanosecond)".

- **Dec 3, Explorer lists a folder from its directory listing alone (owner, Windows: "crazy long to read large folders").**
  `list_folder` took each file's size with `std::fs::metadata`, which on Windows opens the file (Defender looks at every
  open), and read the first 512 bytes of every binary file no descriptor names. It now takes names, kinds and sizes from
  the directory entries (on Windows they come with the listing, as File Explorer's do) and opens no file; descriptors'
  `files` patterns are read once per `decoders/` folder, without validating the rest (a descriptor that doesn't parse
  still names its files, and opening one says what is wrong). A binary file nothing names is listed as `sniff`, and
  Explorer asks `folder_sniff` about the ones in its open folders, 48 a request, in the background (binary: "no
  descriptor"; text: hidden as before). 11,476 files in 343 folders on the Mac: `list_tree` 392 → 189 ms cold, 84 → 50 ms
  warm; file opens during a listing go from about 12,300 to none. Explorer also says how many files the filter, or
  "only open files", hides. For the design's Explorer section.
- **Dec 3, editing a folder's descriptor (owner: an edit "didn't stick").** Save on a descriptor from the folder's
  `.tlmbench/decoders/` wrote a copy to the app cache under its own name, and the folder's, found first, kept opening the
  file and filling the form. Now Save keeps your copy under the folder's file name, and yours wins that name (as the
  design says for shared objects: "yours win a name"); a copy the same as the folder's is not kept. The form says which
  version it shows ("Your copy: it opens these files. The folder's … is unchanged until you Share", with Show the
  folder's / Show yours). Share… writes over the folder's file (in whichever `.tlmbench/` holds it) instead of adding one
  beside it, and your copy, now the same, goes. Closing the form with unsaved edits asks first. The design's
  descriptor-form text could add the precedence and the Share-over rule.
- **Dec 5, derived channels in a tab of several files (owner F, Dec 3: lost on reopening).** A recipe made in a tab of
  several files from one other file's channels only (`"speed·2" * 3.6`) is now that file's own: kept in its names
  (`speed * 3.6`) and attached to its path, so it comes back when the file opens alone or in any tab; a recipe that reads
  several files stays file 1's and is applied whenever the tab's files are all in (a session, Open together, a shared
  view, the slot picker, Add to tab). The session keeps the other files of a layout tab too (Save as… on a tab of
  several files lost them, and the layout then asked for "a file"); a file that's gone is named and the tab opens with
  the rest. Share… of a view carries the recipes its panes plot, and opening one offers to add the ones you lack, each to
  the file it's plotted from. The Recipes list has Add to this file (in a tab of several files: each file that has the
  channels). For the design's derived-channels and shared-objects sections.
- **Dec 5, the time column as a channel (owner, approved Dec 3).** A CSV's time column is also a channel, on by
  default: "Also keep it as a channel" under Time column in the import dialog, kept with the profile (`time_only: true`
  when off). Its numbers are as written (`time_ms` in ms, its unit said); ISO dates read as seconds since 1970. A
  descriptor's time field (field or counter) is a channel too unless `channel = false` in `[time]` (on by default, owner,
  Dec 6; the form has the same switch). Every CSV gains a channel, so caches rebuild (manifest 3). For the design's Import
  profiles and Format descriptors sections.
- **Dec 6, Connect with nothing listening (owner F, Dec 3).** With Reconnect on, a TCP or serial source whose first
  connection fails opens its tab at once, RECONNECTING, with no sample yet, and records when the device comes up (that
  first late connection isn't counted as a reconnect). With it off, the dialog fails within about 3 s saying "nothing
  is listening at host:port" (refused and timed out read the same on every OS). Each try to connect waits up to 1 s, so a
  slow link's handshake fits. For the design's live section.
- **Dec 6, drops on a pane partly scrolled out of view (owner F, Dec 3).** A pane's drop zones (beside, a row above or
  below, merge) are fractions of the part of the pane in view, and the boxes are drawn there: a tall pane scrolled part
  way out showed only its bottom zone, the boxes partly off screen, so drops landed off the box. For the design's pane
  layout section.
- **Dec 6, the folder's descriptor changed since you saved yours (owner, approved Dec 3).** Saving your copy of a
  folder's descriptor keeps a hash of the folder's file beside it (`decoders/<id>.base` in the app cache). When the
  folder's file differs later, the form says "The folder's <id>.toml changed since you saved yours", with Show the
  folder's and Use the folder's (drops your copy). Saving yours again takes the folder's as it is then. For the design's
  Format descriptors and shared-objects ("yours win a name") sections.
- **Dec 6, a shared alignment rule (owner, Dec 3).** `.tlmbench/alignment.toml` names a method (`starts`, `clock`,
  `timesrc`, `xcorr`, `events`, `plugin`) and what it needs (`channel`, `in_target`, `plugin`, `params`). A new pair from
  the folder (no time map of its own) lines up by it at once, applied without Keep/Undo, the Alignment section saying
  "From the folder's rule for new files". "Use for new files in this folder" makes a pair's alignment your rule for the
  folder (kept in settings by folder; Share writes it as `alignment.toml`, Use the folder's takes theirs); yours win over
  the folder's, a pair's own time map over both; a rule that doesn't fit says why and the default applies. Time maps now
  keep `in_target` (the other file's own name for the time channel), which they left out. For the design's alignment
  and shared-objects sections.
- **Dec 6, channels shared through the folder (owner, Dec 3; covers post-v1's "Limits in a shared folder").**
  `.tlmbench/channels.toml` holds an entry per channel name: unit, decimals, value labels, warn/alarm limits, colour,
  width, dash, step. Precedence differs by what a value is: the folder's unit, decimals, labels and limits win over yours
  (they describe the data; two rigs with the same names keep their own folders), unless you choose "Use mine instead"
  for that channel in that folder (kept in settings by folder); your colour and line win over the folder's, its being the
  default. This is the one shared kind where the folder wins over yours, unlike "yours win a name" elsewhere. The channel
  editor says where values come from. Share writes the folder's meaning (or yours where chosen) with your looks; Use
  the folder's drops your looks for its channels. The CLI's `check` and derived channels and Python's `check` and
  `derive` read the labels and limits (`run_checks_with` per file, since one `check` run can span folders). For the
  design's value board, channel display and shared-objects sections.
- **Dec 6, HDF5 and MAT reading (owner, Dec 6: in rc.6, from post-v1).** `.h5`/`.hdf5` and `.mat` (v5, v7 and v7.3)
  open directly, into the columnar cache (`hdf5/`, `mat/`). Numeric arrays of the most common length are the channels
  (ties: the length with a time-named array); a matrix of up to 64 columns gives one per column (`name_1`…; MATLAB's
  column-major layout read as MATLAB shows it); names are paths (`imu/ax`; `data.rpm` for a MATLAB struct's field). The
  time is the first named like a time (the CSV and Parquet rule, unit from the name or a `unit`/`units` attribute,
  seconds by default), an integer one read exactly; it stays a channel too, as a CSV's does. No time: samples numbered
  (rather than asking, as Parquet does). Left out and listed: other lengths, text, cells, complex, sparse, 3-D. The
  browser builds read MAT v5/v7 through the same pure-Rust reader (`crates/decode/src/arrays.rs`); v7.3 and HDF5 need
  the HDF5 C library, so the page says to use the app. For the design's Formats and Ingest sections.
- **Dec 6, an import step for HDF5 and MAT (owner, Dec 6: in rc.6, from post-v1).** The first open of an HDF5 or MAT
  file whose arrays have no saved profile shows the CSV import dialog with arrays for columns: "N samples · N arrays ·
  MAT file", a **Time array** (any array; its length is the length read, arrays of another length marked "Left out: N
  values, not M"), its unit (no date unit), the four rates, and per array a name, unit, category, events and Number or
  Skip (no Text). The profile is the CSV one (`ImportProfile`), keyed by the arrays' names (`header_key`), and joins the
  cache key; Import settings…, Import all, `tlmbench inspect` and `--profile` take these files too. The browser builds
  have no import dialog, so MAT opens there as before. For the design's Ingest (Import step) and Formats sections.
- **Dec 6, Save image is the whole layout (owner, Dec 6; rc.5 Windows 10.4 note).** The image is every pane, those
  scrolled out of view too: the elements are painted past the stack's box, and the charts copied a window at a time
  while the stack scrolls over the layout, then put back. A PNG past 16384 px a side is saved smaller. For the design's
  Export (images) section.
- **Dec 6, licences with every download.** The installers already carried `THIRD_PARTY_LICENSES.md` as a resource (R7);
  Help › Third-party licences now opens it (the browser builds open the repository's copy), About says where it is, and
  the Python wheels and sdist carry the licences and the notices (`license-files`, copies in `python/` kept current by
  `tools/third_party.py`). The HDF5 library's BSD-3-Clause notice must ship with binaries that contain it. For the
  design's Distribution section.

- **Dec 7, Derive's import-profile scope for HDF5 and MAT (owner, after the docs audit).** "Files with this import
  profile" is offered for HDF5 and MAT files too, whose import profiles (since rc.6) are keyed by their array names; the
  recipe goes into the profile as it does for a CSV header. For the design's Derived channels section. Also: the release
  smoke checks the bundled manual on every OS, CI's UI tests run with STRICT_SKIP (the app is built first), and the MAT
  v5/v7 reader has a fuzz target. Browser-only mode's import dialog and a folder's `channels.toml` there are after v1.
- **Dec 7, live layouts' hidden time field (found when CI first ran t_livecsv).** File playback, and a plugin's stream,
  build a layout whose records start with a hidden time field. It was always named `time`, so since rc.6 (a CSV's time
  column is a channel too) replaying a CSV whose time column is `time` failed with "field \"time\" appears twice". The
  field now takes a name no channel has (`time`, else `time_ns`, `time_ns_2`…). In rc.6's build: fixed for v1.0.0.
- **Dec 11-12, behaviour changes for the design doc (v1.0.0, after rc.7).** (1) A folder's colours in `channels.toml`
  and `categories.toml` must be `#rrggbb` or a palette slot 1 to 8; any other text makes the file a problem and it is
  left out (security review: colours go into CSS, and browser-only mode has no CSP). (2) Starter charts leave out the
  file's time column (a channel too since rc.6), unless it is the only channel (owner, rc.7 pass). (3) The charts'
  left gutter widens to the widest value label in the tab, for every pane, and is back to 52 px for the next tab
  (owner, rc.7 pass: 0.0000152 ran through the selected pane's bar). (4) The HDF5/MAT import dialog reads a file's
  first 4 KiB, as opening does (MAT v7.3 was refused). (5) Owner, Dec 12: Quiet interface stays off by default; the
  Stats pane, stat tiles, a check tile and Open each with layout are v1 (`release-plan.md`, "v1 additions, Dec 12").
- **Dec 12, Derive's default name (owner, rc.7 test plan 14.1).** The name follows Start from until the user types one
  (clearing it lets it follow again); Custom expression gives "<channel> derived" ("Derived" with no channel). Before,
  Custom kept the last template's name and a typed name was replaced on every template change.
- **Dec 12, Open each with layout (D-ui-92).** Right-click on several picked files in Explorer › Open each with layout ▸ a layout: one tab per file, each laid out with it (Open together makes one tab); more than 8 files ask "Open N tabs?" first. The design doc can list it beside Open together.
- **Dec 12, the v1 additions as built (owner's Dec 12 list).** A **Stats** pane view (Count, Min, Max, Mean, Std,
  Missing; Whole file, In view by default, A–B; a min or max gives where and a click puts A there; `over` in a layout's
  pane). Stat tiles: a Values tile's ⋯ on hover or right-click, a Gauges card's ⋯, with Show (Value, Min, Max, Mean,
  Std, Count, Missing, At A, At B, A–B change) and Over (Whole file, In view, A–B); `tileStat` by channel name in a layout.
  Check tiles: a Gauges pane's ⋯ › Add check tile ▸ or a check dragged from Rules & checks; `checkTiles` by set and check
  name; an HTML export carries each tile's result as a snapshot taken at export (owner, Dec 12: no checks run in the page).
- **Dec 12, the Dec 11 UI findings as built.** Focus is held in every dialog that has a scrim (now `aria-modal`), by one
  window-level trap; the width grip is a slider (Tab, ← → 10 px a step); the rest as the audit says.
- **Dec 12, rc.7 test notes as built.** A click on a table row no longer places cursor A (Shift: B): A and B over a row,
  or on the focused row, and the row's right-click menu do it (owner, rc.7 14.13; design §Tables "Link to charts" says
  a click places A). Compare follows a pair's time map or the folder's alignment rule before lining runs up at their starts.
  The app's default alignment for a new pair (Same clock or Starts) is no longer kept as the pair's time map, so a
  rule made later applies when the pair opens again; a locked default, and every chosen method, are still kept.
- **Dec 13, a shared view or Open with layout opens in one tab (owner, testing rc.8).** Opening a shared view, or a
  file with Open with layout ▸ (and Open each with layout ▸), when the file has no tab of its own opens the file
  straight into the layout's tab (named after the view from the start, with no panes until the layout
  is in): its own layout no longer draws first, and no tab of the file stays beside the view's. A file already open in
  its own tab keeps it, and the view opens in a tab beside it as before. For the design's Files, workspaces and sharing
  section ("Shared views appear…").
- **Dec 13, One pane each in Explorer's selection bar (owner, testing rc.8).** With two or more channels selected the bar
  has a One pane each icon (after the chart and table icons), whose arrangement is a setting: Settings › Files › One
  pane each, In a grid (default), In a row or Stacked; the icon shows which. The right-click menu still offers all three.
  Remove (from pane N) is an icon now (a pane with a minus), so the bar keeps its one row (owner, Dec 13). Replaces
  "One pane each stays in the right-click menu" (owner, Dec 1). For the design's Explorer section (selection
  bar) and the Settings table.
- **Dec 14, Recent folders on the start page (owner, Dec 13: in v1).** The start page's left column has Recent folders
  between Recent sessions and Recent recordings: the last six folders opened, newest first, each opening the folder in
  Explorer with its saved session (`recentFolders` in settings, beside `recent`). A folder that isn't there (moved,
  deleted, a drive not connected) says Not found and isn't opened; × removes a row (shown on hover, always on a missing
  one). For the design's start page section.
- **Dec 14, keys while the window starts, and arrows on grips (Linux CI; owner, rc.8 15.2).** A shortcut pressed before
  the app has loaded (the shell shows first) is held and runs once it has, instead of being lost. The arrows on a
  focused width or height grip (any slider or separator) only resize there: they no longer also pan, zoom, or go back.
  For the design's Keyboard section, if it lists where the arrows pan.
- **Dec 14, Derive… in the selection bar is ƒ (owner, Dec 14).** The bar's last text button is now the ƒ of Explorer's
  header (the mark derived channels carry), with the tip "Derive: a new channel computed from this one" (or "these
  two"), so every action but Add to pane N is a glyph. The right-click menu still says Derive…. For the design's
  Explorer section (selection bar).
- **Dec 14, browser-only mode: the import dialog and a folder's channels.toml (owner, Dec 14: in v1).** A CSV or MAT
  file opened in browser-only mode asks how to read it the first time its columns are seen, as in the app; the choices
  are kept in the browser's storage by the header (the app keeps them in its cache), Import settings… changes them,
  Settings › Import profiles lists and forgets them, and Reset app forgets them. HDF5 and MAT v7.3 still need the app.
  A folder's `channels.toml` was already used there (the manual said not). For the design's browser-only section.
- **Dec 14, browser-only mode: derived channels and scale, offset and missing values (owner, Dec 14: in v1).** The
  page's core computes recipes with the expression crate and applies a channel's adjustments over the file in memory,
  as the app does (`crates/web/src/derive.rs`): Derive…, Recipes and profiles…, the channel settings' scale, offset and
  missing values, Explorer's ⌀ count and Measure's missing time all work in a tab. Recipes are kept in the browser's
  storage (the app keeps them in its cache); nothing derived is kept, so a recipe is computed again when its file
  opens. One difference: a descriptor's own scale is applied when the page reads the file, so for such a channel the
  values Treat as missing, the range and the condition compare are the scaled ones (the app compares the stored
  integers). A folder's shared recipes are still after v1. For the design's browser-only section.
- **Dec 14, night: the owner's rc.8 macOS comments (owner's answers, all as recommended).** For the design's sections
  named: Several files: Apply to charts in a tab of several files leaves out every file's samples in the time of the
  rows it hides (it was the primary's only); Add to this tab works for a file open in a tab of its own (that tab stays);
  the tab's own row in Explorer acts on every file's channels, a file's row under it on that file's. Tabs: a layout's
  tab reads "layout · file", its tooltip the path, never retired. Rules and checks: a Report cell of a set the file
  doesn't run makes it run there (as Run here, with Undo); a Checks pane's right-click has Collapse all and Expand all.
  Widgets: a gauge's size is its Size setting; the pane's width only changes how many fit a row. Live: a live tab's
  panes are its recording's layout, so the recording reopens with them. Windows: closing the last window with its
  close button keeps only that window for the next start; Quit keeps them all (11.5 stays as built). The User
  Manual's cover has the app's icon.
- **Dec 15: reopening with a file gone.** For the design's Sessions section: when a folder's session reopens and a file
  of a tab of several is gone, the note naming it stays for its usual 12 s after the app has opened (it was cleared with
  restoring's own messages), and that file isn't tried again for its own tab, a layout on it or the tab in front.
- **Dec 15: a layout's tab and Every pane as ▸ (owner).** For the design's Tabs section: a layout's tab leads with the
  layout's name; the file's name after it is smaller, regular and cut first. For the Panes section: the top bar's ⋯ has
  Every pane as ▸ with Chart and values, Values, Gauges, Stats, Spectrum and Checks (not XY, which needs a pair): every
  pane with channels takes it, whatever it showed. Charts, Tables and Both still leave Values, XY and the other views
  as they are in a mixed stack, but when every pane with channels shows one of them (as Every pane as… leaves it) they
  all change, so there is a way back.
- **Dec 16: the owner's 1.0.0 findings (owner's answers Dec 16).** For the design's Rules and checks section: a rule
  can be **First only** (`first_only = true`): it marks just the first stretch where its condition holds, after grace;
  a check ignores it. A set can name the files it is for (**Only files named**, `files = ["flight-*.csv"]`: `*` and
  `?`, case ignored; a pattern with a `/` matches the end of the path; globs, not regular expressions): a file it isn't
  for doesn't run it anywhere (panel, folder run, Report, `tlmbench check`, `--watch`, live, exports), and isn't
  counted; the panel lists it as For other files, without Run here. A folder run (and `tlmbench check`) leaves a set
  marked Run on every file with these channels out of a file where none of its rows can run, as the panel did; the
  Report grid says "not for this file" and pass rates count the files each set ran on. For the expression language:
  `time(x)` (each sample's time where x has a value, in every format), `present(x)`, and the dropout functions
  `longest_gap(x)`, `gaps(x, seconds)`, `pct_present(x)` (written as `max(gap(x))`, `sum(gap(x) > s)`,
  `pct(present(x))`; a check's row names them). `gap(x)` is the seconds since x's value before; inside a When, a
  hole between its stretches isn't a gap and `present(x)` is missing outside it, so only dropouts inside the When
  count. For Tables: a filter takes `changed` (the value differs from the row before
  in the file; `not changed` the repeats), Save as rule writes `delta(x) != 0`. For Export: Export to HTML's Folder has
  its own Size limit (MB), 250 to start, remembered, as `--budget`. For Sharing: the `.tlmbench/` reference describes
  `views/*.tlmview.json`, generated from the app's types so it can't drift. `first_time(cond)` and `last_time(cond)` (owner, Dec 16, in
  1.0.0): one number, when cond first and last held, in seconds from the recording's first sample; a gap if never.
