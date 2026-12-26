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

## What is measured

The figure is the Rust workspace's own test run (`cargo llvm-cov nextest --workspace`). **`crates/web-parquet`'s tests
are not counted** (owner, Nov 25): that crate is the WASM build that includes `decode`'s `parquet_core.rs` as source,
and its tests run in a browser engine, not in this run. What `decode`'s Parquet code does is covered by native tests in
`decode` itself: `parquet.rs`'s (every time column and value type, with and without nulls) and `parquet_pages.rs`'s
(files written with the `parquet` crate's `WriterProperties`: every compression, dictionary on and off, v1 and v2 data
pages, several pages to a chunk; page headers written by hand; files cut or bit-flipped on purpose).

## What stays uncovered, and why

Only these may stay unreached; each is a range with its reason. Anything not listed is a gap to close. The line
numbers here and below are as measured: Nov 29 (`89f821a`) for the older rows, Dec 12 for `hdf.rs`, `arrays.rs`,
``raw.rs` and the store's config (the rows marked Dec 12). Older rows' numbers may have moved since; the next run lists them
again.

**The HDF5 reader** (`reader.rs`, `confine.rs`, Dec 24) is a process that can write nowhere but its cache entry, so on Linux
and macOS it can't write its coverage either, and reads as uncovered from `serve` on. To measure it, let it write to the
folder of `LLVM_PROFILE_FILE` in a scratch copy of `confine.rs` (not committed: it would be a way out of the sandbox).

**What an HDF5 file refers to** (`sources.rs`, Dec 24): on Linux as root "which can't be opened" isn't reached (a file in
the folder that its owner may not read).

**Measure from an empty `target/llvm-cov-target`** (Dec 12): `cargo llvm-cov report` reads every test binary in that
folder, and one left from an earlier build (another session's, or a build of one package) counts a file twice: on Dec 12
`hdf.rs` (748 lines) read as 1,025 lines at 64%. Delete the folder first, or the figures are wrong.

| File | Lines | Why |
| --- | --- | --- |
| `crates/decode/src/cache.rs` | `cache_root`'s `TLMBENCH_CACHE` branch | Reading an environment variable: a test would have to set it for the whole process, which races with the other tests of the same binary under `cargo test`. The CLI's and the gates' runs use it. |
| `app/ui/src/gate.ts`, `selftest.ts` | all | The release gates' own driver: it runs only in the release window (`just gate`, `gate2`, `gate3 app`, `gate4 app`), whose results `docs/developers/gates.md` records; and the app's self-test, which runs in the real window (`just app-selftest`). |
| `app/ui/src/browser-worker.ts`, `browser-plugin-worker.ts`, `parquet-wasm.ts` | all | What runs in a web worker (the page reads Parquet itself only where there are no workers): Playwright's coverage is the page's own thread. |
| `crates/live/src/lib.rs` | 284, 292, 340, 395 | A thread that can't be started (`thread::Builder::spawn(..)?`): the OS refusing a thread. |
| `crates/live/src/lib.rs` | 355, 387 | `Demux::new`'s sync-word error (validation before it refuses the same word) and the `File`/`Replay` arm of the packet match (`start_packets` refuses those first); both guard an invariant. |
| `crates/live/src/lib.rs` | 384, 670 | A packet stream or a source on an open serial port: needs a pty, which the Linux CI test `a_serial_port_is_recorded` makes; there is none on the Mac or Windows. |
| `crates/live/src/lib.rs` | 464-466 | A source thread that panicked (`join` fails): nothing in the ingest or writer panics on any input; guards an invariant. |
| `crates/live/src/lib.rs` | 540, 607-608, 692, 700, 716 | An address that resolves to nothing, `set_read_timeout`/`set_nodelay` failing, a UDP socket that can't be made or read: OS failures on a working machine. |
| `crates/live/src/lib.rs` | 709 | `ErrorKind::Interrupted` on a UDP read (EINTR): a signal during `recv`. |
| `crates/live/src/lib.rs` | 759, 769, 822-823 | `sync_data`, the header write and the record writes failing: disk full or a broken disk. |
| `crates/live/src/lib.rs` | 1002-1003 | `$TLMBENCH_RECORDINGS` set: the test checks whichever branch the environment gives (setting a variable races with the other tests of the process, as in `cache.rs`). |
| `crates/live/src/lib.rs` | 1039, 1042, 1045, 1069, 1091, 1111 | The session folder, its `.held` lock and `session.json` failing to be made or written: OS errors. |
| `crates/live/src/lib.rs` | 1261, 1315 | A test's own timeout assertion (runs only when a source stalls). |
| `crates/live/src/tail.rs` | 37, 85, 116 | `metadata()`, `identity()` and `seek()` on a file just opened or read failing: OS errors. 173: the `unreachable!` of `Parser::Unknown` after it was replaced. 637, 652, 736, 778, 800: tests' own timeout assertions and the root-user early return of the permission test. |
| `crates/live/src/packets.rs` | 184, 189 | A framed packet whose id is in no plan (the plans and the framing's known ids come from the same descriptor), and a stream with no rings at all; both guard an invariant. |
| `crates/live/src/replay.rs` | 163 | A test's `panic!` for the wrong endpoint kind. |
| `crates/decode/src/hdf.rs` | 25, 36, 40, 61, 80, 128-129, 142, 147, 155, 246-265 (Dec 12) | The HDF5 library or the OS failing on a file just opened, listed or written (`member_names()` on an open group, `dataset` for a path just listed, the cache writers); 260's length check can't fail, since each array's length comes from the shape it is read with. |
| `crates/decode/src/arrays.rs` | 110, 272, 329 (Dec 12) | `head.get(i)?` when the preview is shorter than the arrays (the caller sizes both alike), and two defensive arms after a refusal of the same input. |
| `crates/decode/src/reader.rs` | 60, 279-281 (Dec 24) | `current_exe`: Linux names its own process instead (macOS and Windows run it). `deep`: runs the stack out, on purpose, so its process ends without writing coverage (`a_reader_that_fails_fails_its_file_and_nothing_else` sees what it does). |
| `crates/decode/src/confine.rs` | 59-61 (Dec 24), and the macOS and Windows modules | The handler of a fault: it ends the process at once, so without writing coverage (the same test). The other systems' modules are measured only there. |
| `crates/live/src/raw.rs` | 85, 312, 342, 351-352, 363, 429 (Dec 12) | `.held` failing to open in a fresh folder, the OS refusing a thread, `sync_data` or a write failing (disk). |
| `crates/live/src/raw.rs` | 296-300 (Dec 12) | The serial arm: needs a pty (the Linux CI test makes one). |
| `crates/live/src/raw.rs` | 384, 638 (Dec 12) | Unreachable by construction: the packet decoder's no-op part boundary (only fixed-width streams have parts), and `grown()`'s else (`wait` is false only when fresh or done). |
| `crates/live/src/raw.rs` | 445 (Dec 12) | `write_decoder` failing for a later part: a reconnecting fixed-width source doesn't pass a descriptor copy there (to read again next run; a test makes the source fail but the line stays unreached). |
| `crates/live/src/raw.rs` | 965-998, 1042, and the tests' own failure closures (Dec 12) | The `Ticks` test plugin's own error branches and the plugin lock; a test's timeout or failure message, run only when it fails. |
| `crates/store/src/config.rs` | 799, 1041-1042, 1144, 1156, 1237 (Dec 12) | A path with no parent (callers never pass one), re-reading a file just read failing, `from_toml` on bytes that already round-tripped, the root-only return of the permission test. |
| `crates/store/src/config_core.rs` | 332 (Dec 23) | An icon file that isn't text, which is left out. (`out.icons.push`, unreached on Dec 12, is covered on a clean run.) |

## Left to do in `decode` (R6c.3's first crate)

Done: the descriptor's refusals; CSV's quoted reader, label limits, empty files and profiles (which found the `stamp [ms]`
bug, `868883c`); every field type in fixed-width and packet files; packet framing and streams; `payload.rs`; the cache's
chunk boundaries; a plugin column of every type; every Parquet time column and value type; a decoder plugin's faults; a
reference file's header; `parquet_pages.rs` (Nov 25, third pass); a file that can't be opened, by each way of opening
(`tests/unopenable.rs`). Nov 25: each earlier test of a tricky path was broken on purpose (Date64's factor, a Boolean or
half-float time, a null written as 0, a plugin's duplicate-name, column-count, column-size, time-count and `next()`
checks, a reference header's alignment, length and UTF-8 checks, the field wrapper's masked view) and every break made a
test fail.

Left (decode is 97.1%, 171 lines; list them with the recipe under "Measuring"):

- **Not producible in a test, by design** (a reason each; they are not yet in the table above because the owner's
  rule is a written reason per range, and these are one reason for many lines): the `?` that returns an OS error from a
  file just opened, created, written, flushed, renamed or removed (disk full, a file deleted while it is read): `cache.rs`
  (`fingerprint`/`Source` reads 52-128, the cache writers 248-340 and 388-456, `bytes::map` 306-360, 525-531),
  `plugin.rs` 98-192, `parquet.rs` 30-128, `payload.rs` 93-287, `packets.rs` 117-153 and 738-751, `profile.rs`
  237-254, `descriptor.rs` 457, 861-902, `fixed.rs` 58-65 and 483-486, `preview.rs`' unreadable-file arms, `csv.rs`
  1059-1067. `unreachable!` arms of matches the validation before them excludes: `parquet_core.rs` 174 and 225,
  `packets_core.rs` 43, `strided.rs` 141. Windows-only or OS-failure paths in `bytes.rs` (35, 48, 56, 70-71, 77). Failure
  branches of the tests themselves (a `wrong.push` that runs only when a case fails: `parquet.rs` 310-312, 405-407,
  424-426; `parquet_pages.rs` 302-304, 416, 645). `parquet_pages.rs` 172: the depth check after a field in `fields` can't
  be reached, because `skip` refuses that depth first (a candidate for removal).
- **Behaviours** (Dec 23): `tests/coverage.rs` checks what this list named: CSV's time-unit spellings and ISO times read by
  a profile or an override, the descriptor's refusals and the files discovery skips, a preview of every type in both byte
  orders, counters of every integer type, damaged packets and a packet time that starts again. What decode still misses
  (145 lines of 7,850) is the kind of line in the first item.

## Done in `store` and `export` (R6c.3, Nov 26, fifth pass)

`store` 93.9% -> 98.8%, `export` 88.5% -> 97.2%. New files: store `tests/coverage_config.rs` (every kind of file in a `.tlmbench/` that doesn't
read, compare rows, failed writes and pulls, the app mirror, the folders read beside the cache), `coverage_align.rs`
(refusals, a fake estimator plugin, offsets in words, three-window matching), `coverage_checks.rs` (sets, JSON, roll-ups,
scopes, live rows against whole runs at every step, the library, cached results), `coverage_derived.rs`, `coverage_live.rs`,
`coverage_group.rs`, `coverage_io.rs`, `coverage_lib.rs`, `coverage_pyr.rs`, and test modules inside `pyr.rs` and `lib.rs`
for what only the crate can reach (reading a level through, a pyramid not started, `concat`); export `tests/coverage.rs`
(every column type, time format, layout, HDF5/MAT naming, resampling, refusals) and `coverage_html.rs` (detail spellings,
viewer packs, one-file limits, spans, provenance, the SVG sanitiser's odd inputs). Mutation checks on export: dropping the
quote from the CSV quoting rule, the detail cap's clamp and HDF5's duplicate-name suffix each made a test fail; store was not
re-broken (a store change relinks about 25 test binaries of 700 MB each, and the disk had 9 GB).

**Found and fixed (Nov 26):** a recipe that names a channel of another file in the tab (`x + "Y·2"`) was computed on the
grid of the *longer* of its operands (`elementwise` led with the longest series, the last on a tie), so with the other
file at a higher rate the derived channel failed ("computed 492 samples for 50"), and with equal lengths but different
start times it came out one sample out. Now the evaluator asks the recording for its own grid (`Env::grid`, only when
other files' channels are about): what combines with it, and a result of only other files' channels, is held (or
`interp`) onto the recording's samples. `group.rs`'s `a_recipe_with_a_faster_or_later_files_channel_is_on_its_own_files_samples`
covers a faster file and a later one, in pieces, with a window, in one piece and alone.

Left in `store` (4,951 lines, 60 not reached), each with its reason:

| File | Lines | Why |
| --- | --- | --- |
| `lib.rs` | 208, 223, 243, 252-253, 327, 341, 375, 993-996, 1018-1019, 1059-1061 | `?` of an OS error (a cache folder, a lock file, a folder that can't be read) |
| `lib.rs` | 494, 602, 624, 686, 722, 768-769, 789-792, 807, 828, 956 | `}` or closure ends the counter attributes to a line already run, a `let ... else` for a pyramid that is absent, and a guard that cannot be reached with a built pyramid |
| `pyr.rs` | 108, 235, 260, 270, 317-318, 359, 438, 446, 469, 479, 493-519, 534-535, 550-604 | the `?` of a file made, written, synced, locked or renamed (disk full, a broken disk); `TLMBENCH_SLOW_BUILD` (an environment variable, as `cache.rs`'s) |
| `derived.rs` | 274-290, 317-324, 333-394, 417, 437-438 | the same `?` on a cache file; `computed a number where samples were expected` and `computed N samples for M` guard an invariant of the evaluator |
| `checks.rs` | 173, 226, 230, 341-345, 416, 556-558, 665, 750, 762-764, 994, 1115 | `Masked::series` (the trait requires it; nothing calls it), a serde error arm that `skip_serializing_if` makes unreachable, a rename that fails after its temporary file was written |
| `config.rs`, `config_core.rs` | 693, 726, 935-936, 1019, 1031, 1093, 171 | `update_renamed`'s re-read of a file `renamed_recordings` read a moment before (a race), closing braces, the root-user skip of a permission test |
| `align.rs` | 140, 159, 179, 214, 275, 290, 308, 337-349, 395, 401 | `from_pairs` errors that the checks before them exclude, a fine window that finds no overlap after a coarse match (needs a match the fine search can't confirm) |
| `live.rs` | 68-80, 103, 116, 129, 151, 164, 176, 184, 201, 212, 220, 247, 313, 346-368, 404-414 | `?` on files of a live folder just made or written |
| `events.rs`, `recipes.rs`, `sys.rs`, `widgets.rs`, `group.rs` | events 106-135, recipes 62 and 168-170, sys 37 and 91, widgets 97-98, group 87, 266, 416 | `?` on writes; `Head::series`, which nothing calls; `statvfs` and `getrusage` failing |

Left in `export` (1,343 lines, 37 not reached): `columnar.rs` 34-36, 106-115, 140-147, 160-163, `hdf.rs` 21-23, 96-256, `html.rs` 306-317,
354-356, 433-458, 502-505, 579-597, 633-645, 659, 680-681, `lib.rs` 57-59, 242, 266, 293-347, `csv.rs` 72, 142, 158 and
`widgets.rs` 110: the `?` of a file that can't be created, written, renamed or read, the `unreachable!` for formats that have
their own writers, the `Format::extension` arms for HDF5 and MAT (called by the CLI), and closing braces.

## Done in `core`, `expr`, `plugin` and `cli` (R6c.3, Nov 29)

Sonnet wrote the tests (`62772a6`, `201e040`, `eba9092`, `1ba0e7c`, `f3265ab`); Opus fixed what they found. **Two bugs,
fixed with their tests:** a time map with a step down as steep as the knots allow overflowed below (`baf45e3`: debug
builds panicked, release wrapped; an estimator plugin can return such knots), and a relative time before the start read
`+-5 s`, a negative duration `00:-1:-30`, in the CLI's `info` range and check reports (`d620d0b`).

What is left on purpose:

- **core** (98.7%): the ignored release-only timing test in `table.rs`; `Recording::missing_mask`'s default body (every
  implementer overrides it); guards in `pyramid.rs` that a real sample always passes; test helpers' unused arms; the
  golden test's `TLMBENCH_BLESS` branch.
- **expr** (99.3%): the `?` after `elementwise(..)` and some `walk(..)` calls, which can't fail (dropping them would be a
  cleanup), the lexer's "isn't a number" (it only hands over digits), the parser's `(` after a function name (the lexer
  guarantees it), three `unreachable!`.
- **plugin** (92.8%, Dec 23: a native plugin of the wrong ABI, with symbols missing, of every dtype, and failing without a
  word is now built by the test): types the WASM template plugins never return, a sniff instance rebuilt after a trap, the
  sandbox's clock resolutions and monotonic clock (no plugin asks), the loader's own `?`.
- **cli** (96.7%): what needs a terminal (`record`'s live line, `cache build`'s progress), an interrupted build, a closed
  stdout, a sort past its row limit, an untrusted `--config` folder (they are always trusted), a payload recording with
  no samples, OS errors.
- **app** (88.6%): see the next section.
- **tools/gen** (97–99%, `56d3033`): its progress line on stderr and I/O errors (a full disk, a broken pipe).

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

What is left (540 of 4,744 lines):

- the window itself: `main()`, `menu.rs` (the native menu), the page code widgets run in, a file dropped or opened while
  the window starts. `just app-selftest` runs them, and isn't counted;
- what asks the system to open or show something (`reveal_path`, `open_with_system`, `cache_reveal`, `plugins_reveal`, the
  manual and the licences): a test would open windows on the machine it runs on;
- `gate_report` and the gates' own switches (`docs/developers/gates.md`);
- the `?` and `map_err` of a task that can't be joined or a file that can't be written;
- a payload plugin's stream in the Connect dialog, and the progress of a tab whose files are still being prepared.
