# Test coverage

How much of the code the tests run, how to measure it, and what is left uncovered on purpose. The goal (owner, Nov 24)
is as close to 100% as can honestly be reached, Rust and the UI; it was step R6c of the release plan
(in git history). Coverage is a report, not a target: a test exists to check behaviour, and a
line it reaches without checking anything doesn't count.

## Measuring

Every Monday `.github/workflows/coverage.yml` measures `main` on Linux: the tables are on the run's page (Actions ›
Coverage), what no test ran is at the end of its log, line by line, and the full reports are in its artifacts. It also runs by hand there (Run workflow, on any branch that has it), about
13 minutes for Rust and 30 for the UI. It is a report: tests that fail are named in it, and no merge waits for it.

On your machine (`ci/coverage.sh`, the same command):

```
just coverage rust                                                   # a table per crate, in target/coverage
python3 ci/coverage_report.py target/coverage/rust.json --lines      # the lines no test ran, per file (or --lines crates/live)
just viewer && just plugin-template && cargo build -p tlmbench && just app-build   # what the UI's tests need
just coverage ui                                                     # lines and branches per source file
cat target/coverage/ui/missed.txt                                    # the lines and branches no test ran, per file
```

**Rust** installs `cargo-llvm-cov` when it isn't there, and measures from an empty `target/llvm-cov-target`, which it
deletes after. It takes about 10 minutes on a four-core Linux machine and about 30 on the 8 GB Mac, and needs 17 GB of
disk. On the Mac add `CARGO_BUILD_JOBS=2` (four rustc at 2.8 GB each filled the swap) and never start a second cargo
command while one runs.

**The UI** takes about 25 minutes; never while cargo builds, or the harness fails at boot. The script builds the app, the
viewer and browser-only mode with their source maps, runs the suite with `TLM_JS_COVERAGE`, runs a test that failed once
more alone (measuring slows the pages), and builds them again without the maps. On GitHub's machines `t_viewerctl`, which
loads the viewer hundreds of times, runs out of time while it is measured, so the run names it as failed and `viewer.ts`
reads a little low; CI's Linux job runs it unmeasured, and it passes.

- `app/ui/tests/jscov.mjs` measures every page a test opens, in the browser of `lib.js` or in one of its own (until
  Dec 23 only `lib.js`'s, so `browser*.ts`, `wasmcore.ts`, `wasmcap.ts` and `viewer*.ts` had no figure).
- `app/ui/tests/jscov-report.mjs` merges the files one at a time (all at once they don't fit in memory), with two packages
  installed in a folder that is deleted after: nothing is added to the repository's dependencies. It prints the files no
  page loaded last. The app, browser-only mode and the viewer are three builds of the same sources, so a line counts when
  any of them ran it.

## Where it stands

| Measured | Rust lines | UI lines (branches) |
| --- | --- | --- |
| Nov 24, `ff087fc` | 76.5% | |
| Nov 24, `b6580c6` (R6c.1's five tests) | 77.5% | |
| Nov 24, `441c477` | | 91.7% (75.9%) |
| Nov 25, `f9ffec7` (R6c.3, decode's first pass) | 78.3% (decode 93.7%: csv 96.5%, packets_core 96.6%, fixed 97.1%, descriptor 95.5%, packets 94.9%, cache 95.2%) | |
| Nov 25, `00a1f9d` (R6c.3, decode's second pass) | 79.0% (decode 96.3%: payload 99.0%, plugin 100%, reference 100%, parquet_core 98.6%, parquet 97.4%, cache 97.4%, fixed 98.9%; parquet_pages 73.1%; live 93.8%, store 89.4%, core 94.3%, expr 95.3%, export 88.5%, plugin 81.4%, cli 79.8%, app 27.6%, tools 0%) | |
| Nov 25, third pass (R6c.3, decode; Sonnet) | 79.5% (decode 97.1%: parquet_pages 99.2%, lib 100%, reference 100%, plugin 100%, backwards 100%, payload 99.0%, fixed 98.8%, profile 98.6%, parquet_core 98.6%, parquet 98.1%; live 93.8%, store 89.4%, core 94.3%, expr 95.3%, export 88.5%, plugin 81.4%, cli 79.9%, app 27.6%, tools 0%) | |
| Nov 26, `93fa262` (R6c.3, live and store; Sonnet) | 81.5% (live 99.3%, store 93.9%: adjust, joined, events, widgets, xy, config_core, error, chunks, sys 100%; group 97.5%, lib 96.1%, live 95.8%, trigger 96.9%, derived 91.8%, pyr 91.8%, recipes 92.9%, checks 92.0%, align 93.6%, config 87.8%; decode 97.2%) | |
| Nov 26, `6f497e4` (R6c.3, store and export; Sonnet) | 83.0% (store 98.8%: group, joined, events, widgets, xy, trigger, adjust, chunks, sys, config_core 100%; checks 99.1%, config 99.1%, lib 98.1%, pyr 98.8%, live 98.9%, align 97.8%, recipes 97.6%, derived 95.9%; export 97.2%: csv, widgets 100%, html 98.1%, hdf 96.4%, lib 94.0%, columnar 92.0%; core 95.1%, expr 96.1%, live 99.3%, decode 97.3%, plugin 81.4%, cli 79.9%, app 27.6%) | |
| Nov 29, `7150672` (measured again before the next pass) | 83.0% (core 95.0%, expr 96.1%, plugin 81.4%, cli 79.9%, app 27.5%, tools 0%) | |
| Nov 29, `f3265ab` (R6c.3, core, expr, plugin, cli; Sonnet; bugs fixed by Opus) | 85.3% (expr 99.3%, live 99.3%, store 98.8%, core 98.7%, export 97.6%, decode 97.4%, cli 96.7%, plugin 88.7%, app 27.5%, tools 0%) | |
| Nov 29, `89f821a` (R6c.3, tools/gen; Sonnet) | 87.3% (tools/gen: main 97.4%, stream 98.8%; the rest as above) | |
| Dec 11, `4997227` (measured again: rc.5–rc.7's new code had never been) | 87.2% (decode/hdf.rs 84.4%, arrays.rs 88.5%, profile.rs 99.5%; live/raw.rs 95.3%, replay.rs 96.0%; store/config.rs 95.8%, config_core.rs 88.9%) | |
| Dec 12, the pass on that code (Sonnet; reviewed by Opus) | 87.95% (arrays.rs 99.85%, hdf.rs 93.6% before the MAT v7.3 fix, profile.rs 100%, raw.rs 97.7%, config.rs 98.7%, config_core.rs 94.4%). It found the import dialog refusing MAT v7.3 files (fixed with its test, Dec 12) | |
| Dec 23, `cbfea8b` (1.0.1, measured again before the pass below; Linux, 800 tests) | 88.5% (expr 99.4%, store 98.4%, core 98.3%, decode 97.8%, export 97.7%, live 97.6%, cli 96.6%, tools/gen 95.8%, plugin 89.4%, app 31.3%) | |
| Dec 23, the app's commands with the real core, and what was left in decode, plugin and gen (Linux, 874 tests) | 96.7% (app 88.6%, plugin 92.8%, decode 98.2%, store 98.6%, tools/gen 97.8%; the rest as above). It found three bugs, below | 93.6% (80.2%), with the tests that start their own browser for the first time: app.ts 94.9%, browser-only.ts 89.5%, viewer.ts 88.5% (GitHub, `a9a4e44` and again `0a70ad3`) |
| Dec 26, `d47d96c5` (every 1.1.0 feature and the audit's fixes; GitHub, 1,063 Rust tests, 223 UI) | 96.3% (expr 99.4%, export 98.9%, store 98.6%, core 98.1%, tools/gen 97.8%, live 97.6%, cli 96.5%, decode 95.8%, plugin 92.8%, app 89.1%). The HDF5 reader's process may write nowhere, its coverage included: `confine.rs` and part of `reader.rs` read as not run, and `hdf5_reader.rs` runs them. Seven tests that build `plugins/test-asking` failed, as it was measured by its crate name (fixed after) | 94.3% (81.1%). While measured, `t_viewerctl` ran out of time as before, and `t_envelope` and `t_watchreal` failed too; unmeasured, on the same commit, all 223 pass |
| Dec 27, `97a0823` (the gaps closed, the full disk and the development Mac's limits; 1,096 Rust tests on Linux, 232 UI on GitHub) | 96.7%, 40,000 of 41,350 (expr 99.4%, export 99.2%, store 98.7%, live 98.2%, core 98.1%, tools/gen 97.8%, cli 97.4%, decode 95.8%, plugin 93.2%, app 91.0%). Without what only a window or the HDF5 reader's process runs (`menu.rs`, `confine.rs`, `reader.rs`): 97.5% | 94.9%, 9,305 of 9,810 (82.6%). Without the gates' driver: 96.8%. While measured, `t_viewerctl` ran out of time as before; unmeasured, on the same code, all 232 pass |

## What is measured

The figure is the Rust workspace's own test run (`cargo llvm-cov nextest --workspace`). **`crates/web-parquet`'s tests
are not counted** (owner, Nov 25): that crate is the WASM build that includes `decode`'s `parquet_core.rs` as source,
and its tests run in a browser engine, not in this run. What `decode`'s Parquet code does is covered by native tests in
`decode` itself: `parquet.rs`'s (every time column and value type, with and without nulls) and `parquet_pages.rs`'s
(files written with the `parquet` crate's `WriterProperties`: every compression, dictionary on and off, v1 and v2 data
pages, several pages to a chunk; page headers written by hand; files cut or bit-flipped on purpose).

The UI's tests without a page (`t_*.mjs`) run the same sources in Node; since Dec 26 the script measures them too, in a
table of their own under the pages' (the two can't be added up line by line). What a **page opened from a file** runs isn't
measured: a one-file HTML export holds its code inside itself, and only scripts with an address are seen. So `viewer.ts`
reads as if it never unpacked its data (`unbase64`), which `t_exportreal` and `t_viewer` check.

## What stays uncovered, and why

Read anew on Dec 27, every line and range of the run's list on `97a0823`. That list names a line when any part of it
didn't run, so it is longer than the figure's count: 2,093 lines in Rust, of which most ran and only their error side
didn't. Anything not covered by a reason here is a gap to close.

**Rust, by kind:**

| Kind | Lines | Why |
| --- | --- | --- |
| The error side of a call: `?`, `map_err`, `Err(e) =>`, `return Err`, the default of an `unwrap_or` | 1,005 | The call ran and nothing went wrong in it. What a person meets when a disk is full, a folder is locked or the system refuses is tested once for each kind of work ("The system says no", below), not at each `?` that hands the same error on. |
| A closing bracket, or the end of a chain | 193 | The counter puts the way out through an error there. |
| Lines of the tests themselves | 165 | The message of an assertion that holds, a time limit that isn't reached, a test that runs only when asked for. |
| `#[tauri::command]` | 74 | The macro's answer to an argument that can't be read, which the page never sends. |
| `unreachable!` and `expect` | 16 | What the code before them rules out. |
| Everything else | 640 | The table below. |

**Rust, file by file** (functions rather than line numbers, which move):

| File | What | Why |
| --- | --- | --- |
| `app` `main.rs` | `main`'s window: its builder, single instance, menu, `widget_host`, `gate_report` | They run only with a real window: `just app-selftest` and the gates run them, and neither is counted. |
| `app` `main.rs` | what a second page, a drag between windows or a recording that shrank would take (`Window::position`, `continue` in a list, an empty answer for a file with no samples) | Guards on the way to an answer that the tests check. |
| `app` `menu.rs` | all | The native menu, which only a window has (`just app-selftest`). |
| `app` `daemon.rs` | the types of files served from `--ui` and `--install`, the window's events | A development switch; the pages' own files come from inside the program, and `t_browser*` load them. |
| `app` `install.rs`, `plugins.rs` | the folder of the link on macOS and Windows; the watcher's own errors | Other systems' lines, and a watcher the system doesn't stop. |
| `cli` | the texts for one or several, a value over 1 GB, a sort over 4 billion rows, an untrusted `--config` | Wording, and cases no test file can hold; a folder given on the command line is always trusted. |
| `decode` `reader.rs`, `confine.rs` | from `serve` on | The HDF5 reader's process, below. |
| `decode` `packets.rs`, `packets_core.rs`, `fixed.rs`, `strided.rs`, `bytes.rs` | empty ranges, a block that isn't in memory (`resident_share`, `prefetch`), a time in a type that validation refuses for it | Whether a file's pages are in memory is the machine's choice, and the values are the same either way; the rest are guards. |
| `decode` `cache.rs` | an entry that changes while it is opened, or is in use while it is out of date | Two programs in the same instant. `concurrent_builds_share_one_entry` checks two builds at once. |
| `decode` `csv.rs`, `hdf.rs`, `sources.rs`, `parquet*.rs`, `preview.rs`, `descriptor.rs`, `companion.rs`, `payload.rs` | an arm for a type, a name or a row that the step before leaves out | Guards. In `sources.rs` also what the HDF5 reader's process runs. |
| `live` `lib.rs`, `raw.rs` | `undo` after a file that opened can't be written, a source thread that panicked, `tcp`'s and `udp`'s socket options refused | `nothing_starts_on_a_full_disk…` fails the first write of each kind of source; nothing panics on any input. |
| `store` | `Env::series` and `samples` of the small environments (a trait's, never called), a live check that can't be read from a point on, statistics of a file whose summaries are being built elsewhere, an alignment window with nothing in it | Guards, and what a second program would have to do in the same instant. |
| `core`, `expr` | default bodies that every recording replaces, `test` for one value, `sort_of_10m_rows` | Nothing calls the first two, by design; the last is a timing test that runs when asked for. |
| `plugin` | column types that the template plugins don't return, the sandbox's clocks (no plugin asks), a plugin over its memory limit | A native plugin of every type is built and read by a test; the WASM ones go through the same table. |
| `export` | a column type that the format's own writer never gets, a page's parts for an empty report | Guards. |
| `tools/gen` | the largest presets, the progress line | They would fill the disk. |

**The system says no** (Dec 26). These were left out because the tests ran on the development Mac; each now has a test in
CI's Linux job, and says so where it is Linux only:

- **A full disk**, with nothing filled: the system refuses to let one process's files grow past a size
  (`crates/decode/tests/disk`). A recording, a decoded file's cache, summaries, layouts, sets, recipes, settings, every
  export and the reports: each says why, leaves the file that was there and no half of a new one, and works again once
  there is room. (`full_disk.rs` in `cli`, `decode`, `live` and the app; `coverage_io.rs`; `check_report`'s and `export`'s
  own.)
- **A folder that is locked**, for root too: `setpriv` starts the test without root's right to read and write everything.
- **The environment** (`TLMBENCH_CACHE`, `TLMBENCH_RECORDINGS`, `TLMBENCH_SLOW_BUILD`): a program of its own for each.
- **A terminal** (`script`), an output that is closed or full, a build that was killed, a recording put to sleep and woken
  in the middle of a read (`cli/tests/terminal.rs`).
- **A thread refused** (`crates/live/tests/refused.rs`), and a **serial port** (a pty, `a_serial_port_is_recorded`).
- **What opens a file, a folder or the manual**: stand-ins for the desktop's opener and file manager note what they were
  asked for (`app/src-tauri/tests/commands/system.rs`).

Still not tested: a disk that breaks (`sync_data`, a read that fails halfway through a file that opened), a socket the
system won't make, and what macOS and Windows do in their own code, which only their CI jobs run and don't count.

**The HDF5 reader** (`reader.rs`, `confine.rs`) is a process that can write nowhere but its cache entry, so it can't write
its coverage either, and reads as uncovered from `serve` on. Measured once on Dec 26 in a scratch copy whose sandbox let it
write to the folder of `LLVM_PROFILE_FILE` (never committed: it would be a way out of the sandbox), with `hdf5_reader.rs`,
and counting as the list does (a line with a part that didn't run is not run):

| File | In the run | With the reader's process |
| --- | --- | --- |
| `reader.rs` | 63% | 97.4% |
| `confine.rs` | 12% | 98.6% |
| `sources.rs` | 88% | 98.2% |
| `hdf.rs` | 90% | 97.9% |

What is left there is `current_exe` (Linux names its own process instead), and the two that end the process at once: the
handler of a fault, and `deep`, which runs the stack out on purpose. `a_reader_that_fails_fails_its_file_and_nothing_else`
sees what both do.

**The UI**: 505 lines and 3,044 branches that no page ran.

- `gate.ts` (194 of those lines) and `selftest.ts`, which drive the gates and the self-test in the real window; and what
  runs in a web worker (`browser-worker.ts`, `browser-plugin-worker.ts`, `parquet-wasm.ts`), since Playwright measures the
  page's own thread.
- Whole lines: `app.ts`'s `drawnEdge` (only the gates ask), `viewer.ts`'s unpacking (above), and what the canvas
  renderer and the SVG picture have for the interface they share with WebGL's and a canvas's (`free`, `setLineDash`). The
  rest are lines of which a part didn't run.
- Branches: the other side of a `?:`, `??`, `?.` or `&&` on a line that ran. The ones looked at were a state in which the
  control isn't shown (no file, no pane, nothing picked), the wording for one or several, another system's names for its
  keys and its file manager, and guards. They weren't read one by one: a behaviour may still hide among them. What was
  looked for instead is each menu item and button that no test names.
- **Gaps to close**: forgetting the kept reports in browser-only mode (`forgetReports`), and taking a layout from the folder
  in Share (`isWorkspace`).

**Measure from an empty `target/llvm-cov-target`** (Dec 12): `cargo llvm-cov report` reads every test binary in that
folder, and one left from an earlier build (another session's, or a build of one package) counts a file twice: on Dec 12
`hdf.rs` (748 lines) read as 1,025 lines at 64%. Delete the folder first, or the figures are wrong.

## Done in `decode` (R6c.3's first crate)

The descriptor's refusals; CSV's quoted reader, label limits, empty files and profiles (which found the `stamp [ms]`
bug, `868883c`); every field type in fixed-width and packet files; packet framing and streams; `payload.rs`; the cache's
chunk boundaries; a plugin column of every type; every Parquet time column and value type; a decoder plugin's faults; a
reference file's header; `parquet_pages.rs` (Nov 25, third pass); a file that can't be opened, by each way of opening
(`tests/unopenable.rs`). Nov 25: each earlier test of a tricky path was broken on purpose (Date64's factor, a Boolean or
half-float time, a null written as 0, a plugin's duplicate-name, column-count, column-size, time-count and `next()`
checks, a reference header's alignment, length and UTF-8 checks, the field wrapper's masked view) and every break made a
test fail.

Dec 23: `tests/coverage.rs` checks CSV's time-unit spellings and ISO times read by a profile or an override, the
descriptor's refusals and the files discovery skips, a preview of every type in both byte orders, counters of every integer
type, damaged packets and a packet time that starts again.

## Done in `store` and `export` (R6c.3, Nov 26, fifth pass)

`store` 93.9% -> 98.8%, `export` 88.5% -> 97.2%. New files: store `tests/coverage_config.rs` (every kind of file in a `.tlmbench/` that doesn't
read, compare rows, failed writes and pulls, the app mirror, the folders read beside the cache), `coverage_align.rs`
(refusals, a fake estimator plugin, offsets in words, three-window matching), `coverage_checks.rs` (sets, JSON, roll-ups,
scopes, live rows against whole runs at every step, the library, cached results), `coverage_derived.rs`, `coverage_live.rs`,
`coverage_group.rs`, `coverage_io.rs`, `coverage_lib.rs`, `coverage_pyr.rs`, and test modules inside `pyr.rs` and `lib.rs`
for what only the crate can reach (reading a level through, a pyramid not started, `concat`); export `tests/coverage.rs`
(every column type, time format, layout, HDF5/MAT naming, resampling, refusals) and `coverage_html.rs` (detail spellings,
viewer packs, one-file limits, spans, provenance, the SVG sanitiser's odd inputs). Mutation checks on export: dropping the
quote from the CSV quoting rule, the detail cap's clamp and HDF5's duplicate-name suffix each made a test fail.
`store`'s had their turn on Dec 26 and 27. A resumed build that skips a block, a time index off in short blocks, a damaged
pyramid believed, a cancel that isn't heard, and an eviction, a clear or a sweep that takes what is in use or newest each
made a test fail. Three changed no answer: resuming
another file's progress (the entry's folder is named by the fingerprint too), and either edge of a When's scope moved by a
sample (the edges lie between samples).

**Found and fixed (Nov 26):** a recipe that names a channel of another file in the tab (`x + "Y·2"`) was computed on the
grid of the *longer* of its operands (`elementwise` led with the longest series, the last on a tie), so with the other
file at a higher rate the derived channel failed ("computed 492 samples for 50"), and with equal lengths but different
start times it came out one sample out. Now the evaluator asks the recording for its own grid (`Env::grid`, only when
other files' channels are about): what combines with it, and a result of only other files' channels, is held (or
`interp`) onto the recording's samples. `group.rs`'s `a_recipe_with_a_faster_or_later_files_channel_is_on_its_own_files_samples`
covers a faster file and a later one, in pieces, with a window, in one piece and alone.

## Done in `core`, `expr`, `plugin` and `cli` (R6c.3, Nov 29)

Sonnet wrote the tests (`62772a6`, `201e040`, `eba9092`, `1ba0e7c`, `f3265ab`); Opus fixed what they found. **Two bugs,
fixed with their tests:** a time map with a step down as steep as the knots allow overflowed below (`baf45e3`: debug
builds panicked, release wrapped; an estimator plugin can return such knots), and a relative time before the start read
`+-5 s`, a negative duration `00:-1:-30`, in the CLI's `info` range and check reports (`d620d0b`).

## Done in the app (Dec 23)

Until now the Tauri commands had no test of their own: the UI's tests answer them with a fake core, and the self-test
drives them in the real window, which isn't counted. `app/src-tauri/tests/commands` starts the real `tlmbench-app
--daemon` in a home folder of its own for each test and asks for the commands over its socket, as the page does: reading
and drawing a recording, derived channels, checks and rules, tabs of several files, every export, Explorer and the import
dialog, Share, views and settings, live sources, and who may connect. macOS and Linux only: on Windows the settings folder
comes from the system, so a test would write into the real one.

**Three bugs, fixed with their tests:**

- A tab of several live sources froze the app (every later command waited for ever) when a check was tried in the editor
  or the tab was exported to HTML: looking up the tab's first file took a lock it already held.
- Share: a widget you had just shared read as changed, since the folder's copy is signed with your name.
- Browser access: the page never heard that a plugin was built again, nor how many files a folder being listed has so far.

## Done on Dec 26 and 27

Tests of what the page had listed as impossible on the development Mac, and of behaviour that no test had named. They found
twelve bugs, each fixed with its test (the changelog's Unreleased has them in a person's words):

- On a full disk: an HDF5 or MAT export closed the app; saving over a layout, a set, an export or a report lost the one
  that was there; renaming a recipe or a set deleted it; a cache entry that didn't fit left its columns behind.
- `tlmbench` panicked when its output couldn't be written; a live source refused a thread left an empty recording that
  blocked the next.
- Rules & checks: Escape in a category's name closed the editor with its edits; a new set was attached to the layout under
  the name it had before it was saved.
- The keyboard: Explorer's rows took Enter and Space from the buttons in them; Enter on a gauge that shows a statistic
  opened the limits instead of placing cursor A.
- Derive… from a channel such as "Phase A" wrote a broken expression; a tab put together just before its files' summaries
  were finished was never told that they were.

One test no longer reached what it checked (records that straddle the live ring's end: the ring's size had changed), which
the list of lines showed; it does again.
