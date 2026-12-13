# UI audits

One dated section per audit (`docs/release/release-plan.md`, "UI audits with the apple-design skill"). Findings are
ranked; each names the screenshot it comes from. The prototype and CLAUDE.md's UI conventions win over the skill: where
they conflict, or a finding would change the design, it goes to the owner with a recommendation. Kept until R8.

## Nov 14, 2026: end of R2.1a (the owner's first test-sheet list)

Scope: the screens that list touched: dialogs (Export to HTML, Rules and checks, Reset app), the export's progress and
end note, the top bar's Export menu, pane actions and grips, XY's header, Chart and values, the Explorer header, the
viewer's header. Screenshots: headless Chromium at 1440 × 900 against the built UI and the fake core, dark and light
(`dark-*.png`, `light-*.png` from a scratch script; not kept in the repo). The `anthropic-skills:apple-design` skill was
loaded and its headings used: response and feedback, spatial consistency, restraint and simplicity, typography, materials
and depth, motion and reduced motion.

### Fixed in this pass

1. **Feedback kinds: a finished export showed the warning dot** (`*-html-done.png`). Every top-bar note used the
   orange warning dot, so "Exported to … · Show in Finder" read like a problem. A note that reports success now uses
   the accent dot (`ui.noteOk`); failures keep the warning dot. `t_exporthtml`.
2. **Restraint and legibility: the Export menu's hints ran inline and were cut off** (`dark-export-menu.png`:
   "Export to HTML…A page anyone can open, with no…"). The three items are plain names; the hints are tooltips.
   `t_export`.
3. **Grouping: the progress bar sat at the far right, away from its label** (`dark-html-progress.png`). The bar and
   percentage now follow the label ("Exporting flight to HTML… ▬▬▬ 25%"). Screenshot.

### Checked, no change

- **Response.** The export dialog closes as soon as the folder is chosen, and the progress line appears in the same
  frame; pane actions, Duplicate, Split and Close act in one click.
- **Spatial consistency.** Every dialog opens centred near the top over a scrim and rises 8 px as it fades in (the
  prototype's), and closes the same way; the axis popover opens at its button. The Export menu opens from its button.
- **Calm UI.** Pane actions, XY's controls and the Events toggle show on hover or selection only (`*-main-hover.png`,
  `light-xy-cv.png`); the rarer ones give way when they don't fit. The viewer's "Read-only view" pill is the only new
  always-visible element and carries the export's provenance in muted text.
- **Typography and tokens.** Sizes in the new UI are 11.5, 12, 13 and 15 px; radii 4, 8 and 12; monospace only for the
  percentage, the command line and numbers.
- **Reduced motion.** The progress dot's pulse and the bar's width transition stop under `prefers-reduced-motion`.
- **Materials.** The app uses opaque surfaces with a scrim for modal dialogs, as the prototype does; translucent chrome
  is not part of its design, so the skill's material advice doesn't apply.

### For the owner (not changed: they would change the design)

- **The XY header's "Fit" when disabled** is a faint box (`light-xy-cv.png`), as the prototype's `.xyb:disabled`. The
  skill would hide a control that can't act. Recommendation: keep it (the prototype's, and it shows where Fit is).
- **Chart and values' grip at the pane's bottom** follows the owner (sheet B5), not the prototype (whose grip is under
  the plot). Recommendation: keep the owner's; note it for the design doc.

## Nov 15, 2026: R2.2, browser-only mode and the viewer (light and dark)

Scope: browser-only mode (the start page, the Explorer empty state, a CSV open with three panes) and the viewer over an
HTML export of the same file. Screenshots: headless Chromium at 1440 × 900 against `app/browser/dist` and a folder export
made by the release CLI, dark and light (`{dark,light}-browser-empty.png`, `-browser-open.png`, `-viewer.png` from a scratch
script; not kept in the repo). This audit covers what exists: R2.2's binary formats, derived channels, events, checks and
several files in a tab are not built yet (ledger S5.10-04), so their screens are not audited. Headings from the
`anthropic-skills:apple-design` skill: wayfinding, familiarity, simplicity, feedback, typography, materials, motion.

### Fixed in this pass

1. **Wayfinding: the start page and Explorer offered what a browser tab can't do** (`dark-browser-empty.png`). "Open folder…"
   was the primary button, "Connect live source…" sat beside it, the Explorer said "Open a folder" and "drop a CSV or .tlm
   file", and Connections listed "None saved". None of these can work with no app behind the page: a press did nothing. In
   browser-only mode the start page now offers Open recording… as the primary button, no folder or live buttons, no
   Connections section; the Explorer says "Choose a CSV file, or drop one on the page" and its header says "This browser"
   (a label, as the viewer's says "Export"). `t_browseronly`.

### Checked, no change

- **Responsiveness while a file loads.** The parse runs in a Worker; a 600,000-row CSV opens while the page keeps drawing
  frames (`t_browseronly`). The open shows the usual progress note.
- **The viewer is the app, with less** (`dark-viewer.png`, `light-viewer.png`): the same layout, the same tokens, no editing
  controls, a "Read-only view" pill with the export's file, date and version. Light and dark match the app's themes; plots
  read well in both (the series colours are the app's).
- **Typography and tokens.** Nothing new: sizes 11 to 15 px, radii 4, 8 and 12, monospace only for numbers and units.
- **Materials and motion.** Opaque surfaces and a scrim, as the prototype; no new motion. Reduced motion is unchanged.

### For the owner (not changed)

- **The viewer's provenance text is cut with an ellipsis at 1440 px** ("… TelemetryBench 0…."). The full text is in the pill's
  tooltip. Recommendation: keep; at narrower widths it must give way, and the version is the part that matters least.
- ~~Browser-only mode keeps the rail's Live, Rules and checks, and Layouts icons.~~ Closed Nov 15 by the owner's rule (sheet
  R12: every control acts, or is left out, or is disabled with the reason): Live is gone from the rail in a tab, and
  Settings leaves out browser access, plugins, live recording and shared configuration. Layouts and Rules & checks stay
  until R2.2 builds checks and layouts, then are checked again (ledger D-brow-05).

## Nov 15, 2026: the viewer, Locked and Unlocked (R12), light and dark

Scope: the viewer over a flight-1 export (a chart pane with two channels, a chart, a table), Locked and Unlocked, light and
dark, 1440 × 900 (`{light,dark}-{locked,unlocked}.png` from a scratch script; not kept in the repo). Headings from the
`anthropic-skills:apple-design` skill.

### Fixed in this pass

1. **Feedback: a control that looked live but only said "locked" afterwards.** The first build let every pane control
   through to a note. Locked now greys them with "Unlock the view to…" (chips and rows stop being draggable, the pane
   actions, the add-pane row, the height grips, the ⋯ menu), so the state is visible before a press, not after.
2. **Wayfinding: two padlocks.** The pill first carried a padlock beside the toolbar's "Lock the time view" padlock. The
   pill is text only ("Locked", "Unlocked"); the provenance (file, date, version) stays in its
   tooltip and in the muted text beside it.
3. **Simplicity: settings that could not apply.** Settings in a viewer showed rules for plugins, live recording, browser
   access and the like. They are left out (not greyed): a viewer shows only how it draws.

### Checked, no change

- **Familiarity.** Unlocked, the viewer is the app: the same drag, the same copy key, the same pane actions on hover.
- **Typography and tokens.** The pill is 12 px, radius 12; nothing new. **Materials, motion.** Opaque surfaces; no new motion.
- **Light and dark.** Both read well; the greyed controls keep their contrast above the disabled floor.

### For the owner

- **Whether an unlocked arrangement is kept across reloads** (sheet R12). Recommendation: no. A reload is the exported
  view, which is what a reader expects of a shared link, and nothing is stored. If you want it kept, it would go in that
  browser's storage only, with a "Back to the exported view" action.

## Nov 15, 2026: R3.0, the whole app against the prototype (dark, 1440 × 900)

Scope: every scene of `just app-parity` (the app on the fake core against `prototype/plotter.html`), read side by side for
the main view, start page, Connect, Import, the tab and ⋯ menus and the table; the README screenshots (`node
app/ui/tests/shots.js`, including the viewer and browser-only mode). The `anthropic-skills:apple-design` skill was loaded;
headings from its principles. Nothing changed in this pass: each finding is a Port row in `parity-classes.md`, where it
is ranked with the parity differences.

1. **Simplicity and hierarchy: the start page is a small panel over the workspace** (`start_app.png`). The tab and the
   Explorer behind it compete with it, and the three ways in are equal-weight buttons without saying what each opens. The
   prototype's full page with cards and two columns answers "where can I go" at a glance. P1.
2. **Restraint: the ⋯ menu is 19 items and scrolls at 900 px** (`more-menu_app_crop.png`), and half of it is now in the top
   bar's Export menu or the menu bar. P3.
3. **Restraint: every Explorer row shows its unit and pane** (`main_app.png`). Useful on hover, noise as a column of
   "pane 3 rpm" on every row. P2.
4. **Feedback: a mouse-opened menu shows the keyboard focus ring on its first item** (`tab-menu_app_crop.png`). It reads as
   a selection the user didn't make. P9.
5. **Craft, spatial consistency: the time range changes width as you zoom** (its decimals follow the zoom), so the text and
   its neighbours shift. P10.
6. **Familiarity: rates read as "1000.000 Hz" and "0.04167 /hour"** (table, import). People say "1 kHz" and "daily". P5, P6.
7. **Legibility: the viewer's tab cuts a long layout name at the left** ("ltitude and …", `app-viewer.png`). P11.

Checked, no change: dialogs share one frame, open centred over a scrim and close the way they came (B1); pane actions and
XY's controls appear on hover only (B5); sizes and radii stay on the tokens; reduced motion is honoured (earlier audits).

The owner approved every "App is better" row and decided P3 (trim the ⋯ menu) and P10 (fixed-width time range) as recommended, Nov 15.

## Nov 15, 2026: end of R3.1 and R3.2 (dark, 1440 × 900; run by Sonnet, the Opus pass is still owed)

Scope: the tab menu, the ⋯ menu, menu focus, the time range, the viewer's tab, the Layouts panel's rename, the Explorer's
file rows and channel rows, Open with layout ▸, the recipe dialogs, the start page. A screenshot of the start page was
read (`tests/out/start.png`); the rest from the code and the tests. Principles from `anthropic-skills:apple-design`.

1. **Restraint, done:** the ⋯ menu is View, All panes and Window (no Export, no bulk removals on the desktop app); a
   channel row is a name and a tick until the pointer is on it. Both fade with `prefers-reduced-motion` honoured.
2. **Feedback, done:** a menu opened with the mouse has no ring; an arrow key or Tab brings it back. Rename says why a name
   is refused in the field, not in a note.
3. **Spatial consistency, done:** the time range holds a 26 ch minimum with tabular numbers, so its neighbours stay put.
4. **Finding, left:** on the start page the Layouts rows are greyed with no file open, because a layout opens on the file
   in front. The tooltip says so, but a person with only a folder open may wonder. Recommendation: keep it; opening a
   file's right-click ▸ Open with layout is the other way in. Needs the owner's eye in the real window.
5. **Finding, left:** Open with layout ▸ swaps the file menu's list in place (a Back item first) instead of a flyout. It
   keeps arrow-key and focus behaviour simple; a real flyout would need Menu to nest. Owner pass: does it read as a submenu?
6. **Owner pass (real window):** the ⋯ height at 900 px, the focus ring after a click in WebKit (Tauri's engine decides
   `:focus-visible` differently from Chromium; the menu now sets it itself), the viewer tab's name, the start page at a
   narrow width.

## Nov 15, 2026: R2.2's folders and hidden controls, and R3.3's UI rows (run by Sonnet; the Opus pass is owed)

Scope: the browser page's start page, Explorer and menus; pane names; Open together; the pane and chip menus for several files;
the event tooltip; Stop at. From the code, the tests and the existing screenshots; no new screenshots of the browser page.

1. **Restraint, done:** a browser tab hides what comes after v1 (rail, Explorer, channel, file and tab menus, Events editing, ⋯, Reset
   app); nothing is greyed. The Events panel stays but is empty there: **question for the owner** (U2) whether it goes too.
2. **Honesty, done:** where the browser has no folder picker the start page and the Explorer say so, once, and keep Open recording….
3. **Feedback, done:** a pane's name is typed in the header (Enter keeps, Escape leaves, blur keeps); a pane's name and the event tip
   use the existing tokens (12 px, the tip's own style). Stop at keeps its menu open while categories are ticked.
4. **Finding, left:** Duplicate for file N, From file N and Add from every file are menu items (one per file), not the submenu the
   owner's wording has (Menu doesn't nest). Fine up to a few files; with many files the menu gets long.
5. **Owner pass (real window):** U1 to U5 on the sheet.

## Nov 16, 2026: end of R2.2, browser-only mode (Opus; light and dark, 1280 × 800, Chromium)

Scope: every screen browser-only mode has, after descriptors and packets (D-brow-08), WASM plugins (D-brow-09) and the
folder's `.tlmbench/` (D-brow-10): the start page, a folder in Explorer, the import dialog, a CSV open, the descriptor form on a
binary file, Settings › Plugins (the folder's plugin waiting, then trusted), and a file opened through a plugin. Screenshots
taken with a scratch Playwright script over `app/browser/dist`; the apple-design skill's headings (feedback, restraint,
honesty of copy, spatial consistency, materials) and CLAUDE.md's tokens.

### Fixed in this pass

1. **Wayfinding (ranked first):** a file the folder's plugin names showed "no descriptor" until the folder was trusted, which
   sends the person to the wrong fix. It now lists as openable, and opening it says the folder's plugin waits for their OK in
   Settings › Plugins (`t_browserfolder`).
2. **Feedback kinds:** a native plugin in the folder read in error red, with "runs with your rights", which isn't true in a tab.
   It is a status, not an error: muted, "Native", "Needs the app: a browser tab runs WASM plugins only" (`t_browserfolder`).
3. **Restraint:** the start page's right column (Live sources, Layouts) was half there in a tab: Layouts showed with nothing a
   tab can do with it. The column is left out in a tab; the subtitle no longer offers a live source and says the file stays in
   this browser.
4. **Copy:** Explorer's empty text said "Choose a CSV file" though the page now reads Parquet, `.tlm`, described binaries and
   plugin formats: "Choose a file". The descriptor form promised "the logger's live stream" in a tab, which has no live
   sources: left out there. Settings' Layout section said "app cache": "this browser".

### Checked, no change

- The descriptor form, the folder listing and the plugin rows use the app's own components, tokens and spacing in both themes;
  nothing clipped at 1280 × 800.
- The trust block in Settings › Plugins wraps to many lines in the sidebar's width (dark-6). It is the app's own wording and
  layout; the same in the app's sidebar. Left as it is.
- Opening a large plugin file shows the existing progress under the top bar; a plugin that runs too long ends with a note that
  says so (`t_browserplugin`).

### For the owner

- Firefox and Safari: plugins need Workers with `FileReaderSync` and module Workers (both there today); folders need
  `showDirectoryPicker` (Chromium only, as before). Real browsers: R5.

## Nov 17, 2026: R3.4, the whole app before the freeze (Opus; dark and light, 1440 × 900, Chromium; `shots.js` and the parity harness's 31 scenes)

Screens: the main view, light, several files with Alignment, live, Settings, Connect, Export to HTML, the viewer, browser-only
mode, and every parity scene (`parity-classes.md`, "Re-run Nov 17"). Headings as the apple-design skill's; CLAUDE.md's
conventions win where they differ.

**Fixed in this pass** (each with its test):

1. *Craft, layout breaks* (Settings, `app-settings.png`): in the sidebar's Basic view, "When a file opens" and "Files opened
   for the first time" showed "…" where their choice should be, and Time format's was clipped: a long label squeezed the
   select to nothing. A choice that doesn't fit beside its label now goes under it (`Settings.svelte` `.row` wraps).
2. *Craft, layout breaks* (Events, parity `events`): "Charts follow these filters" wrapped into a tall column and stretched
   every category chip into a 97 px pill. Now the prototype's link toggle in the chip row (P13; `t_layoutevents`,
   `t_eventmarks`).
3. *Craft* (channel editor, parity `channel-editor`): Treat as missing · Valid from · Valid to ran past the dialog's edge.
   The three fields share the row (P14).
4. *Calm UI / restraint* (D-ui-10, `t_quiet`): with Quiet interface on, empty chip readouts, folder slot numbers and table
   grips wait until they matter, as the prototype's quiet rules.
5. *Grouping and mapping* (Connect, parity `connect`): Host and Port side by side, Reconnect beside them, Save recordings
   to beside Record (D-live-11).
6. *Familiarity* (parity): Chart and values back in Add pane, "Recipes and profiles…", the Alignment controls at the
   sidebar's 24 px, the Events panel's boxes at 24 px.

**Checked, nothing to change:** reduced motion stops every animation (`style.css`), and the failing-check flash becomes a
static outline; the live dot pulses at 0.6 Hz (not the 0.2 Hz the skill warns about); dialogs rise over a scrim from their
place and leave the same way; menus open from their trigger.

**Open, for the owner (recommendation each):**

- *Feedback kinds* (live, `app-live.png`): a healthy source's state word, "Streaming", is red in the Explorer and on its card,
  the colour of errors elsewhere; only the LIVE badge needs red (recording). Recommendation: the word in the accent colour,
  the badge stays red. **Owner, Nov 17: as recommended. Built Nov 22 (`t_livecsv`).**
- *Wayfinding* (Alignment, `app-slots.png`): the fit's residuals are dots with no axis or scale (known since step 5.6), so
  "Fit 97%" can't be read against anything. Recommendation: a zero line and the residual range as two numbers (R3.3 polish,
  or post-v1). **Owner, Nov 17: as recommended, v1. Built Nov 22: a dashed zero line, the highest and lowest residual in
  ms beside the plot (`t_slots`).**
- *Simplicity* (Explorer header): seven unlabelled icons in a row; each has a tooltip. Recommendation: keep, since the
  owner's convention is icons with tooltips that retire, and a label row would not fit a 300 px sidebar. **Owner, Nov 17:
  keep.**
- The Events panel's top row (App's "Marker at A · Range A–B" against the prototype's "+ Event · Share… · Categories"):
  App is better or Port (`parity-classes.md`).

## Nov 22, 2026: R3.4, what the audit can't see (Opus; by reading the code against the prototype)

The whole-app apple-design audit, with motion and reduced motion, is the Nov 17 section above. This pass covers the rest of
R3.4: keyboard coverage, every tooltip and empty state, and the copy.

**Keyboard, against the prototype's handlers** (each `keydown` in `prototype/plotter.html`, listed with its keys, then
found in `app/ui/src`): modes B, P, C; F; Esc (cursors, menus, focus mode, the start page, a selection); Backspace and
⌥← / ⌥→; ← → pan; + − ↑ ↓ zoom; L; T; E; A and B over a plot or a table row; Space; ⌘B and ⌥⌘B; ⌘.; ⌘D and ⇧⌘D;
⇧⌘N; ⌘S; Ctrl+PageUp / PageDown and with Shift; Delete, Enter and Space on a tab; ⌘A, Enter and Esc in Explorer; ↑ ↓
PageUp PageDown Home End in a table; ↑ ↓ on the height grips; Enter and Space on a value tile, a start-page card and the
time range; Enter on a check row; the expression fields' ↑ ↓ Enter Tab Esc; Esc in a search field (the browser's own).
**One was missing: End, back to the live edge** (the strip's Jump to live). Added (`t_live`). The app adds ⌘O, ⇧⌘O,
⌘Z, ⇧⌘Z and ⌘Y, ⌘, (Settings) and ⌘C in a table.

**Tooltips** (163 `data-tip`s read): plain and in sentence case. One fault: shortcuts were spelled three ways (⌘S, ⌥←,
Ctrl+B), and the Mac's symbols showed on Windows and Linux. The app now writes them the Mac way and `keyName`
(`commands.ts`) turns them into Ctrl+, Alt+ and Shift+ elsewhere, for tooltips, menus, the start page and Settings' hints
(`t_keynames`). The longest tips (Share's, Clear cache's, the XY Fit's) say what happens to data and stay; Short mode shows
their first sentence.

**Empty states:** every panel says what to do when it has nothing: Explorer (no folder, no file, only open files shown),
Events (none, none matching, browser tabs), Rules & checks (no sets, no file), Layouts (none, nothing shared), Measure (how
to place cursors), an empty pane, a Gauges or Values pane, the table, XY (one channel; nothing in view), the spectrum (no
channel; too few samples), the Report (no folder), recipes, plugins, sessions and saved connections. One rewording:
Measure's "A and B also place them at the pointer" now says "or press A and B with the pointer over a chart".

**Copy:** a search for title case in labels, buttons and notes found only names (the Light tier, the Measure panel).
Nothing else changed.

**Undo:** a layout's rename and delete are steps of the one ⌘Z history now (they undid only from their note). They belong
to no file, so they stay in the history when the tab in front changes (`t_layouts`).

## Nov 22, 2026: after the Nov 22 runs, before R4's dry run (Opus; the whole app, dark and light, motion and reduced motion; Chromium, 1440 × 900)

Screens: `shots.js` (main view in both themes, cursors, view, ⋯ and export menus, Export to HTML, Settings, Connect, live,
Alignment, the viewer, browser-only mode), the parity harness's 31 scenes in dark and light (280 differences, the same
count and classes as Nov 17: nothing regressed), and a script for what Nov 22 added and no scene covers: Your widgets
(empty, SVG, code, the widget menu), the Report tab (new, grid, pass rates, its tab menu), the results tree of two files,
Events with a read-only event, quiet and normal pane headers, the Install command-line tool note, Icons, Layouts. A scan of
every visible text's computed size against the type tokens ran on each screen. Reduced motion: `document.getAnimations()`
is empty with menus, Settings, Export and a pane hover open. Headings as the apple-design skill's; CLAUDE.md wins.

**Fixed in this pass** (each with its test), ranked:

1. *Craft, layout breaks* (results tree, `dark-results-tree.png`): in the tree of files (W2) a failing check's name was cut
   to "Roll s…" beside "1× · 1.0000 s · first …". As the prototype's `.crow`, a violation's detail now takes the line
   under the name; a pass stays on one line (`Checks.svelte`; `t_slotevents`).
2. *Craft, layout breaks* (Explorer, `light-install-note.png`): a selected file of a two-file tab showed Open and Only
   this, and its name shrank to nothing while "same clock" wrapped over two lines. The slot word gives way first, on one
   line; the name keeps at least 3 em (`Explorer.svelte`; `t_slotevents`).
3. *Craft, layout breaks* (Settings › Plugins, `dark-icons.png`): the sentence beside Open folder and Rescan ran down a
   column a word wide, seven lines. A row's text keeps at least 120 px and its buttons go under it, on the right; the
   cache's two buttons are one group (`Settings.svelte`; `t_tokens`).
4. *Typography, the type tokens* (the widget editor's hints, Settings' notes, the Events file chips, the Checks panel):
   `<small>` was left to the browser's "smaller", landing at 10, 10.8 and 9.6 px; the ▲ ▼ steps were 9 px (the
   prototype's are 11). `small` is 11 px app-wide, the steps 11 px (`style.css`, `Checks.svelte`; `t_tokens`,
   `t_slotevents`).
5. *Typography, monospace for numbers only* (Explorer, `app-slots.png`, `app-live.png`): the words "primary",
   "correlated", "same clock" and "Streaming" were in the data font. Words are in the UI font; counts stay monospace
   (`Explorer.svelte`; `t_slotevents`).
6. *Feedback, a dead control* (Report tab, `dark-report-grid.png`): the all-panes Charts, Tables and Both stayed enabled
   with no panes to act on. Disabled when the tab has no panes (`TopBar.svelte`; `t_checkfolder`).
7. *Craft, consistency* (Report tab, `light-report-rates.png`): "Run 11/22/2026, 7:57:46 PM" in the locale's form beside
   the trend's "2026-10-12 → 2026-10-18". The run's time is "2026-11-22 19:57" (`Report.svelte`; `t_checkfolder`).
8. *Copy* (Events, `light-events.png`): "2 events· 0 yours": Svelte drops the space at the start of an `{#if}`. The same
   slip in "· checking rules…" and the table's "· other files' values" (`Events.svelte`, `Table.svelte`; `t_slotevents`).
9. *Reduced motion* (the tab strip's ‹ ›): a script's smooth scroll escapes the CSS rule; under reduced motion the arrows
   now jump (`TopBar.svelte`; `t_narrow`).

**Checked, nothing to change:** quiet pane headers show only the view menu and ⋯ (`dark-quiet.png`), as Y5 expects;
"Streaming" in the accent and LIVE red; the residuals' zero line and range; the widget editor's list and form, scrolling
with a live preview in both themes; the widget menu flips above its trigger and scrolls when long; the Install note's
Copy the line; the Report tab's menu (Close only); dialogs over a scrim, menus from their trigger; the light theme's Icon
box showing part of a third line is the textarea's own scroll; opening a folder brings its own session (by design).

**For the owner:** nothing that would change the design. Two ideas went to `docs/post-v1.md` (a selected file's actions
in a narrow Explorer; a top bar that shows only what the Report tab can use).

**Not seen:** the real window (WKWebView, fonts, Retina) and the drags of Y1: R5 and the owner's sheet.

## Dec 11, 2026: rc.5 and rc.6 additions (Opus; dark and light, 1440 × 900, Chromium)

Scope: what rc.5 and rc.6 added and no audit covered: the import dialog for HDF5 and MAT files, One pane each stacked, in
a row and in a grid, the width grip between panes in a row, the Gauges and Values panes' height grips, the table band's
tag on charts, the channel editor when the folder's `channels.toml` supplies values, the Alignment section's rule line,
Derive's "Files with this import profile" on a MAT file, Help › Third-party licences, Connect's "nothing is listening"
error and Save image of a scrolled layout. Screens from a scratch script against the built UI and the fake core
(`dark-*.png`, `light-*.png`, not kept), with a scan of computed font sizes, radii and monospace use, Tab order and focus
rings.

### Fixed in this pass

1. **Copy: a MAT or HDF5 file spoke of columns and a header** (`dark-import-mat.png`). The import dialog now says
   "needs a time array", "Also for files with these arrays", "No arrays match." and "Array in the file: …", and the
   Events and Time unit tips say array; Derive's "Files with this import profile" says "every file with these arrays"
   for them (`ImportDialog.svelte`, `DeriveDialog.svelte`; `t_import`).
2. **Copy: "Left out: 1 values, not 500"** (`dark-import-mat.png`, the `gain` array). Now "1 value" (`ImportDialog.svelte`;
   `t_import`).
3. **Feedback: a left-out array's Name, Unit and Type looked editable** (`dark-import-mat.png`): they are disabled, but
   only Category was dimmed. All four dim alike, as Category did (`ImportDialog.svelte`; `t_import`).
4. **Copy: "yours win when you set them.Saved in settings…"** (`light-chedit-folder-display.png`): Svelte dropped the
   space at the end of the `{#if}`. Spaced (`ChannelEditor.svelte`; `t_chshare`).
5. **Alignment: "Use for new files in this folder" sat centred** in the Alignment section, under left-aligned rows
   (`light-align-userule.png`; "Stop using for new files" too). It lines up with the section's text
   (`Alignment.svelte`; `t_alignrule`).

### Checked, no change

- **One pane each** in a row and in a grid (`*-eachrow.png`, `*-eachgrid.png`): even widths, wrapping as the note says,
  the note's "3 across" one click. The **width grip** shows the accent line on hover, full pane height, with its tip;
  the **Gauges and Values height grips** take Tab, show the focus ring and step with ↑ ↓, their tips name what they size.
- **Table band tag** (`*-bandtag*.png`): 11 px in the UI font, outlined in the accent, the table pane outlined while the
  pointer is on the band; "Pane 2 · rows" and its tip "Select and show that table" are short and plain.
- **Channel editor from the folder** (`*-chedit-*.png`): "From the folder's channels.toml. Use mine instead" and
  "Yours, over the folder's. Use the folder's" take Tab and Enter; the scan found no off-token size or radius.
- **Alignment rule line**: "From the folder's rule for new files" and "From your rule for new files in this folder" read
  plainly in 11.5 px muted text.
- **Connect** (`*-connect-nolisten.png`): "Couldn't connect: nothing is listening at 127.0.0.1:9100" in the danger
  colour, 12 px, above the footer; the dialog stays open with the form as typed.
- **Save image** of ten panes scrolled halfway: the PNG holds every pane, top to bottom, and the stack stays where it was.
- **Help › Third-party licences**: sentence case, spelled as the app's other British words (Colour).
- Contrast: the light theme's warning text (`#a35f00` on `#f7f9fb`, about 4.6:1) and the danger text pass for 11 to
  12 px text.

### For the owner

**Owner, Dec 11: all six as recommended, to build for v1.0.0** (not rc.7): disabled fields dimmed; the width grip by
keyboard; focus held in every open dialog, in one place; the channel editor's title in the unit in force; no selection
in saved images; the second file's Explorer row by the file rows' rule.
**Built Dec 12** (`git log --grep 'Dec 11 UI finding'`), each with a test that fails without it: 1 `t_chshare`; 2 `t_widths`; 3 `focustrap.ts` with the 17 dialogs that have a scrim marked `aria-modal`, `t_dialogs`; 4 `t_chshare`, `t_display`; 5 `t_image`; 6 `t_slots`.

1. **Disabled text fields look editable app-wide.** `input.sel` has no disabled style (a disabled `select` gets the
   browser's 0.7), so the channel editor's Unit label and limits from the folder's `channels.toml` look like fields you
   can type in (`light-chedit-folder-display.png`). Recommendation: one rule in `style.css`, `input.sel:disabled,
   textarea.sel:disabled { opacity: 0.6 }`, checked across Settings and dialogs.
2. **The width grip can't be reached by keyboard** (`tabindex="-1"`), while the height grips take Tab and ↑ ↓.
   Recommendation: Tab to it, ← → move the share by a step, as the height grips do.
3. **The import dialog doesn't hold focus**: Tab past Open goes on to the rail behind the scrim. Other dialogs likely
   do the same. Recommendation: keep Tab inside open dialogs, app-wide, in one place.
4. **The channel editor's title shows the recorded unit** ("rpm rpm") while the folder's unit (krpm) is in force on
   tiles and charts. Recommendation: show the unit in force there.
5. **Save image keeps the selected pane's accent bar** (`light-saved-image.png`, pane 1). Recommendation: leave the
   selection out of saved images.
6. **The Explorer row of a second file in a tab** squeezes its name to "g…" while "time channel" and "Make primary"
   wrap on two lines when selected (`dark-align-folderrule.png`); the Nov 22 fix covered file rows, not this one.
   Recommendation: the same rule (the method word gives way first, on one line).

## Dec 12, 2026: apple-design audit of the rc.5 and rc.6 additions, motion and reduced motion (Opus)

Scope: the same additions as the Dec 11 pass, read against the apple-design skill (response, direct manipulation,
interruptibility, spatial consistency, feedback, reduced motion, restraint), the CSS and the drag code, with the tests
run under `prefers-reduced-motion: reduce` where motion matters.

### Fixed in this pass

1. **Reduced motion: the table's "here it is" flash vanished.** Go to column (and a cell's flash) mark the column with
   a 0.9 s fade; the global reduced-motion rule turns animations off, so nothing marked it. Now a still highlight for
   the same 0.9 s, as the check badge's outline does (`Table.svelte`; `t_tablecols` under `reducedMotion: 'reduce'`).
2. **Feedback: Save image gave no status while it worked**, only a greyed button, and a tall layout takes a moment at
   2×. The button says "Saving…" (`ExportDialog.svelte`; `t_image`).

### Checked, no change

- **Width and height grips:** respond on pointer-down (the accent line on `:active`), track 1:1 from where they were
  grabbed with pointer capture, and stop at 200 px a pane / 60 to 800 px as a desktop split view does (a rubber band
  suits touch, not a splitter); the keyboard steps (Dec 11 finding 2) are instant.
- **Reduced motion app-wide:** one rule in `style.css` stops every animation and transition; the view's zoom glide
  (`app.ts`) and the tab strip's smooth scroll check the setting too; the indeterminate progress bar turns into a full
  bar and the pulsing dots stand still. Nothing loops slower than 0.6 Hz.
- **Dialogs** (the import dialog for HDF5 and MAT among them) rise 8 px and fade in, the same for all; they close at once,
  which keeps Escape and Cancel immediate. Menus scale from 0.96, no overshoot anywhere: right for a desktop tool.
- **Table band tag:** the pane it names is outlined while the pointer is on the tag (the mapping is visible before the
  click), and the click selects and scrolls to it without animation.
- **Connect's "nothing is listening"** is inline and keeps the form as typed (an error, said where it happened).
- **One pane each** in a row or grid, Save image of a scrolled layout (painted in one task, so the stack never shows
  the scrolling), the channel editor's folder values and Help › Third-party licences have no motion to review.
