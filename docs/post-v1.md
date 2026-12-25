# After v1

Work the owner has placed after the v1.0.0 release, and ideas found along the way. Nothing here is v1 scope; the owner
ranks it after release. Agents add to it instead of growing v1.
Each item says who placed it here and when.

## Browser-only mode beyond the design (owner, Nov 15, 2026)

The design promises a tab that opens raw files dropped on it, with descriptors and WASM plugins working there, and its
cache in the browser's private storage; the owner added read-only folders, as the prototype has (sheet F2). Those are v1
(ledger S5.10-04, D-brow-01 to D-brow-10). What a browser page leaves out until after v1 (a
phone layout) is listed item by item in the manual, `docs/manual/18-browser-only.md`, "What the browser builds don't do": that
is the one list (owner, Nov 28). Notes for whoever builds them:

- Several files in one tab came with the owner's yes of Dec 23 (D-brow-19). Left there: finding a folder's alignment for a
  file renamed since (the app's identity of a file reads its modified time in nanoseconds, which a page isn't given).
- Events came with the owner's yes of Dec 23 (D-brow-20). Left there: a folder's events for a file
  renamed since (as above). An events file and a layout file somebody sent came with them (owner, Dec 24: D-brow-21).
- Rules, checks and the folder's report, and a folder's recipes and check sets, came first (owner, Dec 23: D-brow-16 and
  D-brow-17). Left there: results kept across a reload (the app's cache keys them by contents and the set's version), and
  a PDF of the report, once the app has one.
- Saved layouts came with the owner's yes of Dec 23 (D-brow-18). The app still opens a `.tlmview.json` you
  were sent only from a folder; a tab opens it by itself (D-brow-21).
- A phone layout: the prototype's `t_phone` (release review decision 8).

## Distribution (owner, Nov 15)

- A Homebrew cask first, then winget, Flathub and crates.io as the owner ranks them (release decision 10).
- Windows signing (owner, Dec 1, 2026): SignPath Foundation declined the project for "not enough recognition", so v1
  ships unsigned on Windows. Reapply once v1 has releases, downloads and stars behind it. The plan then: two signing requests per
  release, each approved by hand (the app and CLI first, then the setup and `.msi` built around them), with
  `signpath/github-action-submit-signing-request` in `release.yml`; the policy page gets its SignPath sections back (git
  history, Nov 30). Another free route: the
  Microsoft Store (free for individual developers; Microsoft signs MSIX packages), which needs an MSIX packaging step in
  CI and Store certification for each release. winget makes installing easier but doesn't remove SmartScreen's warning.

## Ideas and measured limits (from the step notes, Nov 2 to Nov 11)

Not gaps: v1 meets its budgets without them. Each would make something faster or remove a known limit.

- **Pyramid and views:** an exact whole view of a cold 10 GB, 20-channel file takes 1.7 to 2.3 s after the 0.22 s coarse
  view; a finer coarse-to-exact handoff could cut it. Masked views (Apply to charts) read every raw sample in view;
  buckets that touch no excluded run could come from the pyramid. A writer thread for builds was tried and gave nothing
  (one SSD).
- **Live:** UDP reads one datagram per call (45% of a core at 4 × 1 MHz; `recvmmsg` would cut it); a tail polls every 20 ms
  (kqueue or inotify would shorten the window a truncation loses); live checks re-read the whole recording every 2 s (the
  changed tail would do for rules and sample checks).
- **Checks:** `tlmbench check` streams each row on one thread (rows could run in parallel).
- **Checks on bursts and short dropouts** (review of the check fixes, Dec 24, 2026): a file with bursts of three or more
  values once a second has one violation for each burst, so a longer grace lets them pass, as in 1.0.1; whether the time
  between bursts is missing data is the owner's to say. In a recording that is mostly slow, two bad values on either
  side of a short dropout in its fast part can join, since the usual spacing is long (rare).
- **Derived channels:** replay for rolling windows by time; two passes of a one-number recipe in one read.
- **Plugins:** compile once into the app cache (`Engine::precompile_component`) instead of at each scan; reload a plugin
  when its file changes; WASI's secure random still comes from the OS.
- **Several files:** two tabs aligning the same pair differently overwrite one pair's saved time map (the last wins); an XY
  plot across files needs interpolation.
- **Tabs after a restart (review, Dec 24):** with two layouts of the same name on one file, yours and the folder's, the session
  keeps only the name of the one in front, so the other may come back in front. A recipe that can never apply to a tab of
  several files is tried again, with its note, each time the folder's configuration is read.
- **Windows and the daemon:** a tab can't be dragged between browser tabs; a Unix socket beside the WebSocket.
- **Copy as CSV** stops at 100,000 rows (owner, Nov 8); a bigger copy would be an export.
- **The folder run's lockstep test** (`crates/store/src/checks.rs`, `mod lockstep`) allows a worker the window plus
  the longest stride plus a step back (142 samples, owner Dec 20: keep 142), measured where the gate is entered. A
  tighter test would measure where each worker waits and check the window alone.

## From the Nov 22 apple-design audit (after the UI freeze)

- **A selected file's actions in a narrow Explorer:** Open and Only this sit on the file's row, so in the 300 px sidebar a
  short name in a two-file tab still ends in "…" (it no longer vanishes: fixed in the audit). Room for the whole name would
  mean moving the two buttons (a second line, or hover only): a design change.
- **The Report tab and the top bar:** Lock and the Events toggle stay live on the Report tab, where they have nothing to act
  on (harmless; Charts, Tables and Both are disabled there since the audit). A top bar that shows only what the tab in
  front can use would be calmer.

## Limits (owner, Nov 27, from the rc.3 test plan 5.2)

- **More from a table's summary (Dec 23, while building it).** The summary row, the one-number percentiles and Check
  this… are built (the manual's chapters 4 and 5). Left: median and percentiles in the Stats pane and panel, which would
  read the file as the summary does; Check this… there too; a percentile of your own in the summary (`p99.9`; a check
  takes any). Two small ones where its lines step (Dec 24, its review): a scroll that began over the rows and turns
  round over the summary moves both (`wheel` should return when `!e.cancelable`), and ▼ pressed by keyboard up to the
  last line turns off while it has the focus.

## Companion files and settings for plugins (owner, Dec 23): built

Built on a branch after 1.0.1; [the decoder guide](developers/decoder-plugins.md#companion-files-and-settings) says how
it works, and the design doc's [Companion files and plugin settings](design.md#companion-files-and-plugin-settings-dec-23-2026)
holds the decisions. Left for later, when someone asks:

- **Native and alignment plugins** can't ask for files or settings (native ones need a change to the C interface).
- An open tab doesn't reload by itself when a companion file changes; the next open reads it.
- **Share…** shares the descriptor and a plugin's settings, not a companion file kept only in your own `decoders/`:
  copy it into the folder by hand.

## Security and accessibility (Dec 11)

- **The HDF5 reader's limits on Windows (Dec 24).** HDF5 files are read in a second process of the app
  (`crates/decode/src/reader.rs`). On Windows it can start no program and its time is bounded, but the network and the
  person's files stay in reach: an AppContainer, given the file and the cache entry, would close both.
- **Clear the advisory warnings (owner, Dec 21).** `just advisories` finds no vulnerabilities at 1.0.0 but prints
  warnings no release can fix yet: chrono unmaintained (RUSTSEC-2026-0543, through arrow and parquet 60.2, in every
  lock file), and on Linux only, through Tauri's gtk3 stack, zbus_names, zvariant, zvariant_derive and
  proc-macro-error unmaintained and glib's `VariantStrIter` unsound (RUSTSEC-2024-0429; the app never calls it).
  Take parquet/arrow and Tauri releases that drop them, then check the warnings are gone.
- **An accessibility audit (owner, Dec 11).** Never done: screen readers (roles and names across the shell, the pane
  stack, tables and dialogs), contrast in both themes, focus order. Keyboard use was covered by R3.4.
- **Every file's stats side by side: what is left (owner, Dec 12; built Dec 23 as the File stats tab and
  `tlmbench stats`).** Not in it: percentiles across the files (when the core has a whole channel's), a span other than
  the whole file, converting units, and the tab in browser-only mode.
- **Import settings for one file (owner, Dec 12, rc.7 14.4).** Settings are kept per header, so every CSV with the same
  columns imports the same way; Import settings… could offer "Just this file", kept in the app cache.

## Exports (owner, Dec 14)

- **A print stylesheet for the HTML export's viewer (owner, Dec 14)**, for a browser's own Print. The report of
  check results (PDF and HTML) is built: `crates/export/src/check_report.rs`, the manual's chapter 8.
- **The check report's next steps (found Dec 23, while building it).** Charts of a saved layout's panes rather than
  the checks' own (`--layout`, as `export html` has); limits from a channel's warn and alarm limits on checks that use
  `past_warn` and `past_alarm`; tagged PDF for screen readers and PDF/A for archives; fonts for scripts the report's
  don't have (Chinese, Japanese and Korean file and channel names print as boxes; the HTML shows them).

## UI findings left open (from `ui-audits.md` and `docs-findings.md`, Nov 14 to Dec 12; moved Dec 21)

The audits' other findings were fixed or decided (git history keeps `docs/release/ui-audits.md`). These were left as they
are for v1, each with the audit's recommendation; none was answered either way.

- **Menus that nest.** A pane's per-file items (Duplicate for file N, From file N, Add from every file) are one item per
  file, not a submenu, so the menu gets long with many files; Open with layout ▸ swaps the file menu's list in place,
  with Back first, instead of a flyout. Both because Menu doesn't nest. Recommendation: teach Menu to nest (arrow keys
  and focus included), then use it for both.
- **The start page's Layouts rows are greyed with no file open**, since a layout opens on the file in front; the tooltip
  says so. Recommendation: keep; a file's right-click › Open with layout is the other way in.
- **The XY header's Fit, when it can't act, is a faint box** (the prototype's). The apple-design skill would hide it.
  Recommendation: keep, it shows where Fit is.
- **The viewer's provenance text is cut with an ellipsis at 1440 px**; the whole text is in the pill's tooltip.
  Recommendation: keep; the version is the part that matters least.
- **Real browsers other than Chromium** for browser-only mode and exports: folders need `showDirectoryPicker` (Chromium
  only); plugins need module Workers and `FileReaderSync`. The browser test plan covers Chromium.
- **A file aligned by a Time channel comes back with "In this file" empty after a restart** (Dec 24, from the 1.1.0
  reviews). The alignment itself is right; only the pick isn't shown, and picking a method again starts without it. The
  session keeps the primary's channel but not this file's (`Session.groups` and `alignSaved` have no `inTarget`; the
  pair's own saved map does). Recommendation: keep it in the session too.
