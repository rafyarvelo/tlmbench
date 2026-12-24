# After v1

Work the owner has placed after the v1.0.0 release, and ideas found along the way. Nothing here is v1 scope; the owner
ranks it after release. Agents add to it instead of growing v1.
Each item says who placed it here and when.

## Browser-only mode beyond the design (owner, Nov 15, 2026)

The design promises a tab that opens raw files dropped on it, with descriptors and WASM plugins working there, and its
cache in the browser's private storage; the owner added read-only folders, as the prototype has (sheet F2). Those are v1
(ledger S5.10-04, D-brow-01 to D-brow-10). What a browser page leaves out until after v1 (several files in one tab,
events, rules and checks, saved layouts, a folder's recipes and sets, a phone layout) is listed item by item in the manual, `docs/manual/18-browser-only.md`, "What the browser builds don't do": that
is the one list (owner, Nov 28). Notes for whoever builds them:

- Several files in one tab: `browser-only.ts` doesn't wire `group_set`, `group_state` and `group_map` as `viewer.ts`
  does, and `align_estimate` (Sync points, Event matching, Cross-correlation, Time channel, estimator plugins) needs
  `tlmbench_store::align` in the WASM core (found Nov 15). The simple methods need no data.
- A folder's recipes: the page's core computes recipes now (owner, Dec 14: derived channels and missing values in v1),
  so `config_of` reading `.tlmbench/recipes/` and `browser-only.ts` adding them under yours is what's left.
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
- **Derived channels:** replay for rolling windows by time; two passes of a one-number recipe in one read.
- **Plugins:** compile once into the app cache (`Engine::precompile_component`) instead of at each scan; reload a plugin
  when its file changes; WASI's secure random still comes from the OS.
- **Several files:** two tabs aligning the same pair differently overwrite one pair's saved time map (the last wins); an XY
  plot across files needs interpolation.
- **Windows and the daemon:** a tab can't be dragged between browser tabs; a Unix socket beside the WebSocket.
- **Damaged times over 292 years apart:** resampling a CSV on import (`crates/decode/src/cache.rs`, `crates/web/src/import.rs`)
  and the spectrum (`crates/store/src/derived.rs`, `crates/web/src/ops.rs`) subtract the first time from the last
  unguarded, so such a file gives a wrong row count there. Opening it as recorded is guarded (Dec 22).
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

## Python (owner, Nov 24)

- **`Recording.show()`:** write an HTML export to a temp folder (`export_html`), serve it on `127.0.0.1` with the standard
  library's `http.server` on a background thread, and open the browser; in a notebook return an iframe (`_repr_html_`).
  About a day: the function, notebook support, tests (the server answers, the first view loads, the temp folder goes away),
  and the manual's Python chapter. The risk is the wheel: it must carry the viewer (`app/viewer/viewer.pack`, 2.7 MB), so
  `python.yml` needs `just viewer` before `maturin`. A remote or cloud notebook can't reach the kernel's `127.0.0.1`; the
  single-file export would, with its size limit. Not a GUI over the Python core: the UI's command handlers live in the
  app crate, and a second server would be a second thing to keep in step.

## Limits (owner, Nov 27, from the rc.3 test plan 5.2)

- **Whole-column stats and checks from a table (owner, Dec 3).** Today a summary check (`max(x) < 80`, `pct(cond) >= 95`)
  covers a whole channel, and the Stats panel gives one channel's exact stats at a time. Wanted:
  - a **summary row** under a table, off until turned on in the table's menu and kept per table. Min, max, mean and std
    for the whole file or the visible range come at once from the pyramid; over the rows a filter keeps they come on
    demand (a full read), with blanks and a progress line until each is ready;
  - **one-number percentiles**: `median`, `p95`, `p99`, `pNN(x)` (a full read; only rolling forms exist today);
  - **Check this…** on a summary cell, pre-filling a summary check (`max(col) < value`), as **Set as limit** does for limits.

## Companion files and settings for plugins (owner, Dec 23): built, choices open

Built on a branch after 1.0.1; [the decoder guide](developers/decoder-plugins.md#companion-files-and-settings) says how
it works. The design doc (`design.md`, Files and Plugins) needs a section once the owner has gone through these picks:

| Choice | Pick | Instead |
| --- | --- | --- |
| Who names the file | the descriptor for its payload plugins, the plugin itself (`needs`) otherwise; a name or a `*` pattern | only one of the two |
| Which file wins | the folder's (it goes with its data) over the one chosen in Settings | the chosen one first |
| No file found | the recording doesn't open and the message says where the app looked; a plugin can mark a file optional | open with what can be read |
| Size | 64 MB a file | any other limit |
| A link that leads out of a shared folder | not followed | followed once the folder is trusted |
| A plugin's settings | per person, on this computer (`settings.toml` in the plugins folder); what depends on the data goes in the descriptor's `params` | shareable in a folder's `.tlmbench/` |
| A changed file | picked up at the next open | an open tab reloads by itself |
| A live recording | keeps a copy of the file it was decoded with | names it only |
| Native and alignment plugins | can't ask | add them (a change to the C interface) |
| **Share…** | shares the descriptor; a companion file kept only in your own `decoders/` is copied by hand | copy it too |

## Security and accessibility (Dec 11)

- **Read HDF5 in a separate process (security review, Dec 11).** The HDF5 C library parses a file in the app's own
  process, so a flaw in it is a flaw in the app. The CLI already ships beside the app: decode HDF5 (and MAT v7.3) there
  into the cache, as a child process with no network, and fuzz the HDF5 path (a `hdf5` target beside `mat5`).
- **Clear the advisory warnings (owner, Dec 21).** `just advisories` finds no vulnerabilities at 1.0.0 but prints
  warnings no release can fix yet: chrono unmaintained (RUSTSEC-2026-0543, through arrow and parquet 60.2, in every
  lock file), and on Linux only, through Tauri's gtk3 stack, zbus_names, zvariant, zvariant_derive and
  proc-macro-error unmaintained and glib's `VariantStrIter` unsound (RUSTSEC-2024-0429; the app never calls it).
  Take parquet/arrow and Tauri releases that drop them, then check the warnings are gone.
- **An accessibility audit (owner, Dec 11).** Never done: screen readers (roles and names across the shell, the pane
  stack, tables and dialogs), contrast in both themes, focus order. Keyboard use was covered by R3.4.
- **Every file's stats side by side (owner, Dec 12).** One table, a row per file of a folder or a set of tabs, the
  stat tiles' numbers across; after the v1 Stats pane and stat tiles.
- **Import settings for one file (owner, Dec 12, rc.7 14.4).** Settings are kept per header, so every CSV with the same
  columns imports the same way; Import settings… could offer "Just this file", kept in the app cache.

## Exports (owner, Dec 14)

- **A printable report (PDF), from the app and the CLI (owner, Dec 14).** For a file's or a folder's checks to sign, file
  or attach (flight test, QA, a customer): a layout that is the same on every machine and prints. The CLI must make it
  too (e.g. `tlmbench check flights/ --set "Flight limits" --pdf report.pdf`), and the app runs no external programs,
  so the PDF is written by the core (a Rust PDF writer in `crates/export`), one writer for both: the checks summary as
  a table, each chart drawn as vector paths from the pyramid, the file name and time span in a header. A print
  stylesheet for the HTML export's viewer is still worth having for a browser's own Print, but isn't the report.
  Looking at data stays the HTML export's job, and one picture the image export's (an SVG prints sharp).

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
- **On a Report tab, the Rules & checks panel says "Open a recording to run checks on it."** though a report is open
  (from the Nov 24 docs pass, `docs-findings.md`). Unclear, not broken: no file is in front. Recommendation: say that
  the report's checks run from the files' tabs, or Run on folder.
- **Real browsers other than Chromium** for browser-only mode and exports: folders need `showDirectoryPicker` (Chromium
  only); plugins need module Workers and `FileReaderSync`. The browser test plan covers Chromium.
