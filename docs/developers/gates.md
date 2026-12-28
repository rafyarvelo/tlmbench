# Gates and measurements

A gate is a scripted run with a pass condition, so a performance or correctness claim in the design is judged by a number. They run on the Mac, in the release build, with the window visible (a hidden window or a sleeping display pauses animation frames and the run is reported invalid). Results are written with the commit they judged; the release candidate reruns every one on its own build.

## Large test recordings

Recordings are generated, never stored or committed: the generator is deterministic from a seed. They go to
`$TLMBENCH_DATA` (default `~/tlmbench-data`); point it at an external drive for the 10 GB and 100 GB sets. 10 GB serves
the first-paint target and the CLI's flat-memory claim for `convert` and `check`; 100 GB serves `convert`'s. Neither suits
CI runners (about 14 GB free), so they run on the Mac (`just gen-gate2`, below). Mounted read-only (an `hdiutil` image),
they also extend `just ro-test`.

## The Phase 1 gate

`just gen-gate` writes the gate recording (100M samples, one channel, as `.tlm` ~400 MB and CSV ~2.4 GB) to
`$TLMBENCH_DATA/gate`. `just gate` builds the release app and runs a scripted 30 s sweep over it (zoom from the whole
file to 1 s and back, pans), then prints a JSON report and exits 0 on pass. Keep the window visible: a hidden window
or sleeping display pauses animation frames, and the run is reported as invalid.

Pass: at most 1% of frames miss a vsync and no interval exceeds 3 refresh periods; the core reduces views of up to
1M samples in p95 < 5 ms (timed in Rust; the webview's clocks round to 1 ms). Whole-file views are reported only.

Last run (MacBook Air M1, 8 GB, 59 Hz, 2264 px): pass. 1799 frames, 3 missed; reduce p95 1.4 ms for views of up to
1M samples, whole-file p50 21 ms (657 ms on a cold first read); round trip p50 4 ms.

## The Phase 2 gate

`just gen-gate2` writes the Gate 2 recording (a 10 GB `.tlm`, 20 channels × 125M f32 samples) to
`$TLMBENCH_DATA/gate2` in about 30 s. It needs about 12 GB free: the file and its 1.1 GB pyramid. `just gate2` builds the
pyramid with the CLI into a fresh cache, drops the file's and the cache's pages from memory (`ci/evict.py`, no root),
and times a reopen in the release app; then it clears the cache and times a first-ever open. It prints two JSON reports,
exits 0 when the reopen passes, and deletes the 10 GB file afterwards (`just gate2 <file> 1` keeps it). Keep the window
visible.

Pass: the reopen's first paint of the whole view (all 20 channels, coarse counts) within 1 s of asking to open.
Reported: when the exact view replaced it, the 30 s sweep of Phase 1 over all 20 channels, and for the first-ever open,
when axes and progress showed and how long the build took.

`TLMBENCH_GATE2_MODE` may name the layout a new file opens with, `reopen:table` or `first:starter` (the run sets
Settings › Files opened for the first time and puts it back after). A layout saved for the gate's own file is set aside
for the run and put back after, so the gate measures what a file opens with, not someone's panes (Dec 15: three tables
saved for `gate2-10G.tlm` held the sweep at 23 fps). Both modes also report `pane_close_ms`: the owner's
rc.4 layout of a wide file (four tables of a quarter of the channels each, and a chart), then the time from closing one
of its tables to the stack drawn without it. The wide-file runs (a descriptor file of 773 f64 channels at 58 MB, 580 MB
and 10 GB) use these with `tlmbench cache build` and `ci/evict.py` as `just gate2` does.

Last run (MacBook Air M1, 8 GB, 59 Hz, 1736 px, 30 GB free): pass. First paint 70 ms (coarse), exact 1.3 s; the
20-channel sweep missed 1 of 1,800 frames, longest interval 40 ms, zoomed 20-trace replies p95 4.4 ms in the core (15.7 ms
before the chunk cache and view batches). First-ever open: axes and progress in 62 ms, build 9.9 s (1,014 MB/s; the disk
reads the file cold in 9.5 s; the run before took 12.5 s). Leave 20 GB free:
on a nearly full disk writes slow to 74 MB/s and the build takes 20 s.

## The Phase 3 gate

`just gate3 core` judges the live path without the app (`ci/gate3.py`): `tlmbench-gen --send` streams records (a u64
sequence number and an f32 per channel) at 4M samples/s to `tlmbench record` on localhost, for 60 s in each of two
shapes, 4 channels at 1 MHz and 32 at 125 kHz, over TCP and then UDP. Each recording is then checked record by record
against the sender (`tlmbench-gen --verify`) and deleted. Since Dec 1 every recording is raw (the bytes as received,
read back through the session's copy of the descriptor), so a run covers the capture and the decode beside it: "dropped
by the ring" counts the capture's dropped bytes too, and "recorded" is the records the decoder wrote. Then it tails a growing CSV (`tlmbench-gen --append`, lines
cut mid-way, truncated once half-way) at 1M and 4M samples/s with `tlmbench record file://…`. It needs about 2 GB
free while a run lasts and takes about 7 minutes; `just gate3 core 5` runs 5 s each, for a quick check.

Pass (TCP runs): every record recorded and identical, none dropped by the ring buffer, no sequence number missing or
repeated, and the ring never more than half full. A run where the sender fell more than 0.1 s behind its schedule is
invalid, not failed. Reported: UDP runs (localhost UDP can lose datagrams in the kernel, which shows as missing
sequence numbers) and CSV tails (whether the tail kept up, rows identical, and the rows a truncation took before they
were read). `just gate3 app` runs the same TCP shapes into the release app (keep its window visible): a live tab follows each
stream with a 10 s window until it ends. Pass: at most 1% of frames missed while following, nothing dropped or
missing, the ring at most half full, and the recording identical to what was sent (checked after); the longest
frame is reported. Last run: 0 of 3,539 and 3 of 3,541 frames missed (longest 24 and 36 ms), every record kept.

Last run (MacBook Air M1, 8 GB, Nov 2, 2026): pass. Every TCP and UDP run recorded all its records bit for bit, none
dropped or missing, the ring buffer at most 0.7% of its 229 MB; the recorder took 3.7% of a core for TCP 4 × 1 MHz
(22.9 MB/s written), 6.5% for TCP 32 × 125 kHz (16.2 MB/s), 45% and 22% for UDP (one datagram a read). The CSV tails
kept up at both rates with every recorded row identical, at 11% and 17% of a core; the truncation took 5,221 rows
(about 20 ms) at 1M samples/s and none at 4M. A finished CSV is tailed at about 7.5M rows/s.

## Zoomed views and the chunk cache

`cargo bench -p tlmbench-store --bench chunks` times 1M-sample views (1736 px, a raw reduction) of all 20 channels of
an interleaved f32 `.tlm` (4M samples a channel, written to a temp folder): read in place (no chunk cache, as before
the cache), decoding their chunks, and with the chunks decoded. Disk-cold numbers come from the same views of a 2 GB
file (`just gen --size 2G --channels 20 --format tlm`) with its pages dropped by `ci/evict.py` before each view.

Last run (MacBook Air M1, 8 GB):

| 1M samples × 20 channels | File in the page cache | File pages evicted |
| --- | --- | --- |
| Read in place (before) | 20.1 ms | 82–88 ms |
| Decoding the chunks | 10.5 ms | 44–52 ms |
| Chunks decoded | 3.5 ms | — |

## The formats gate

`just gate4 [matrix|packets|app]` (`ci/gate4.py`): one synthetic recording is written as `.tlm`, CSV, a big-endian scaled
fixed-width file with its own descriptor and packet files (uncompressed, zstd, lz4, gzip), and converted to Parquet, Arrow
IPC, HDF5 and MAT. Every format the core reads must open with the same per-channel count, extremes, mean and standard
deviation, and the same view bit for bit in the binary formats. `packets` adds a compressed packet file of about 10 GB: its
first index build is reported, and a reopen with the index and pyramid cached must draw the whole view in under 1 s (it
needs about 12 GB free). With `app`, every format is opened in the release app too.

## The v1 gate (`just gate5`)

`ci/gate5.py` writes a 2 h flight (20 channels at 100 Hz) and two short ones, runs a check set over the folder, exports
the flight with every channel and its checks, requires it to fit 250 MB in Full mode, serves the folder with a plain
static file server and opens it in headless Chromium (`ci/gate5_open.mjs`), requiring the first chart view in under 2 s and
no page errors. CI doesn't run it (it needs the viewer built and Chromium).

## Budgets measured in the release app (R6)

`python3 ci/perf_app.py table|gauges|ram` runs the release app with the window visible (`TLMBENCH_GATEPERF=<file>`, the
gate modes in `app/ui/src/gate.ts`), generating its recording first if `--file` isn't given. Frames are judged as in
Phase 1 (at most 1% missed, none over 3 periods) and also against the display's own rate (at least 50 fps), the lesson of
Gate 3. `just gate3 app` now also reports the display latency: the sender writes when its schedule starts
(`tlmbench-gen --start-stamp`), a record is due `n / rate` after it, and the page times the newest sample on screen from
its due time to the end of the frame's draw (the pixel follows at the next vsync: one refresh period more, which the
check adds). It is gated at 50 ms for the 95th percentile and reports how often the drawn data moved on, the latency
by minute of the run (`latency_by_minute`), and the page's clock against the system's at the start and end
(`clock_gap_ms`). With a start stamp the sender keeps its schedule on the system clock, the one the stamp and the page
use: on its own clock (Instant, the raw clock on macOS) it drifted 1.2 ms a minute from the system clock on Dec 15, which
a 15 min run read as 18 ms more latency (see rc.9). It also reports
each run of the live tab's check sets (every 2 s): `check_pass_ms`, and the slowest runs by when they began, to tell a
long frame caused by checks from one caused elsewhere. The app runs on your own settings and cache, so a set of yours
that runs on any file runs there too; the soak writes about 2 GB a minute (the raw recording and its decoded copy), so
start it with the room for the whole run and some to spare.

- `table`: a million rows of 8 channels in view, scrolled by script at 1, 10 and 60 rows a frame (26 to 1,560 px), then
  jumps. A script's scrollTop is not a trackpad's compositor scroll; it exercises the page's work per frame.
- `gauges`: a Gauges pane of 100 channels (one arc each), the view moving every frame. `--zoom 1s` keeps the page at
  its size with small cards (35 on screen), `--zoom 0.35s` zooms the page out until all 100 are on screen (the zoom
  makes the page's own layout slow; read the widgets' time, not the frame rate, from that run).
- `ram`: the app's resident memory when idle, with and without a recording open.

Last run (MacBook Air M1, 8 GB, 59 Hz, Nov 30, 2026, the release build of `87ecac1`):

| Measurement | Result |
| --- | --- |
| Table, 1 row a frame | 59 fps, 0 to 3 of 360 frames missed |
| Table, 10 rows a frame | 59 fps, 11 to 26 of 330 frames missed (one frame in 15; longest 149 to 166 ms). Each read of the next 200 rows costs the page 18 ms (median; p95 30 ms) to render, decode and decimals under 1 ms, the core's round trip 6 ms |
| Table, 60 rows a frame | 36 to 43 fps, half the cells still … when drawn |
| Table, a jump twice a second | 12 to 14 of 340 frames missed (55 to 62 ms) |
| 100 widgets, view moving | the page's time to bring every card up to a frame: 1 ms with 25 cards (no turns), 3 ms with all 100 on screen (turns on in 24 of 26 passes: each updates half the cards, so a full frame is about 6 ms). Per card 42 µs against the budget's 20 µs |
| Idle memory, no file | the app 85 MB resident (23 MB footprint) and 141 MB for WebKit's helpers: 227 MB |
| Idle memory, 400 MB .tlm open | the app 523 MB resident, of which 223 MB footprint (the chunk cache is within its budget of 25% of RAM; the rest is the mapped file), and 173 MB for WebKit |
| Live display latency (`gate3 app`, 30 s) | 4 x 1 MHz: 37 ms median, 57 ms p95, 71 ms max, drawn data updated 55 times a second; 32 x 125 kHz: 58 ms, 83 ms, 99 ms, 32 times a second. Before the poll and refresh periods were cut: 117 and 112 ms median, 15 and 16 updates a second |

The CLI's budgets and the fuzzers, run by hand on Nov 30 (nothing is automated; the external APFS card reads at 40 MB/s and
writes at 26 MB/s, so every run here is bound by it; `ci/evict.py` before each, `/usr/bin/time -l`, peak footprint is the
memory the process owns, the resident size also counts the mapped file):

- `tlmbench check` (three rows) on a 10 GB 20-channel `.tlm`: 1,028 s against 250 s to read it once; peak footprint 26 MB.
  The same check on a 2 GB file on the internal SSD: 0.87 s with the pages in memory, 3.2 s with them evicted, against a
  pyramid build of 1.2 s and a plain read of 0.59 s.
- `tlmbench convert --to csv` of the 10 GB file (26.4 GB of CSV written): 1,278 s, bound by the card's 26 MB/s writes;
  peak footprint 18 MB. `convert` writes `<name>.csv` through a temporary file next to it, so the output can't be sent
  to `/dev/null` and a 100 GB input has nowhere to write its 264 GB of CSV: use `--resample` for a small output.
- `convert --resample 10Hz` over the first 2.5 GB of the 100 GB file: 63 s for one channel (40 MB/s: disk speed), over 11
  minutes for all 20; over the whole 100 GB file it had not finished after 2 h 20 min, with a footprint between 13 and 255
  MB throughout. The input is read once for each channel.
- `just fuzz-smoke 600` could not build (see the ledger's D-test-03); `cargo +nightly-2026-10-31 fuzz run <target> --dev` ran
  600 s for each of `reference` (309,529 runs), `csv` (100,520), `parquet` (64,334) and `packets` (65,613) without a finding.
- `just bench`, `just bench-record` (25 medians, `bench/history.json`, not tracked): see the ledger's S4.1-11.

## The release candidate's pass

On the final commit's release build, in this order: `just testdata big` (the 100M-sample file in
`tools/testdata/make.py`), `just gen-gate` and `just gate`; `just gen-gate2` and `just gate2`; `just gate3 core` and
`just gate3 app`; `just gate4`; `just gate5`; then the soak, an hour of a live tab at 4M samples per second. Check
`df -h /` first: the big files need 10 GB and more, and each recipe deletes what it wrote.

### 1.1.0 (Dec 27, 2026, `c68babd`)

The commit that sets the version to 1.1.0. Same Mac, power settings and empty home folders as in the entry below, on the
release build of `c68babd`, from 15:03 to 18:00, with 26 to 37 GB free. Every step has a pass; `just gate` needed its one rerun.
CI passed on the same commit (Linux, Windows, macOS, wheels, advisories), and so did the Release workflow run by hand,
which publishes nothing. `just gate3 core` and the core's half of `just gate4` with its 10 GB packet file were not run
again: their results are in the entry below.

| Step | Result |
| --- | --- |
| `just gate` | **failed on the first run, pass on the rerun**: 1 of 1,801 frames missed, longest 2.4 periods (40 ms; the limit is 3), zoomed reduce p95 0.96 ms, round trip p50 4 ms. The first run was valid, with its zoomed reduce p95 at 0.80 ms, so it failed on missed frames or on one long frame; its log was overwritten, so which of the two isn't known. On the gate file from an earlier run, its cache built beforehand |
| `just gate2` | pass: reopen first paint 81 ms (coarse), exact 0.82 s; the 20-trace sweep 0 of 1,801 frames missed, longest 1.1 periods, 59 Hz, zoomed reduce p95 1.22 ms. First-ever open: axes and progress 70 ms, build 6.7 s (1,491 MB/s) |
| `just gate3 app` | pass, display latency included: 4 × 1 MHz 0 of 3,537 frames missed, latency p50 39 ms, p95 43 ms; 32 × 125 kHz 1 of 3,531 missed, p50 39 ms, p95 43 ms; round trip p95 13 and 6 ms; every record identical |
| `just gate4 app` | pass: every file of the matrix reads the same in the app, and every conversion reads back |
| `just gate5` | pass: the 2 h flight's Full export, 121.4 MB; first chart view 396 ms |
| Soak | **5 min only**, a pass: `ci/gate3.py --app --shape 32 --seconds 300`. 37.5M records sent, recorded and verified, none dropped or missing, the ring under half full; 4 of 17,928 frames missed; latency p50 38 ms, p95 41 ms, and flat by minute (p95 23.9 ms before the frame allowance in the first minute, 25.3 ms in the fifth) |

`just gate2`, `just gate3 app` and `just gate4 app` each ran twice and passed both times: the first runs' logs were
overwritten by a mistake in the script that ran them, so the numbers are the second runs'.

A 15-minute soak was tried twice the same day on `167ca5c`, the code before the version change, and came out invalid both times, not
failed: all 112.5M records were correct in each, 26 of 53,885 and 13 of 53,907 frames missed, latency p95 43 ms. Free space
fell to 7 GB during those runs. The long soak therefore has no valid run on 1.1.0.

### 1.1.0, before the owner's try (Dec 27, 2026, `65bd2a9`)

MacBook Air M1, 8 GB, 59 Hz, macOS 27.3; under `caffeinate -d -i -u`, each step in an empty home folder of its own (default
settings, no saved layouts), not on the owner's settings as in the runs below. Every step ran on the release build of
`65bd2a9`, from 04:43 to 06:43, with 20 to 30 GB free, each once Spotlight was idle. Every step passed on its first
run. The version still reads 1.0.1. CI passed on the same commit (Linux, Windows, macOS, wheels, advisories).

| Step | Result |
| --- | --- |
| `just testdata big` | written, to a temporary folder |
| `just gate` | pass, with the longest frame at the limit: 2 of 1,798 frames missed, longest 3.0 periods (51 ms; the limit is 3), zoomed reduce p95 0.85 ms, round trip p50 4 ms. On the gate file from an earlier run (`just gen-gate` left out), its cache built beforehand |
| `just gate2` | pass: reopen first paint 100 ms (coarse), exact 0.43 s; the 20-trace sweep 0 of 1,801 frames missed, longest 1.1 periods, 59 Hz, zoomed reduce p95 1.16 ms. First-ever open: axes and progress 68 ms, build 7.2 s (1,390 MB/s) |
| `just gate3 core` | pass: 4 × 1 MHz (60M records) and 32 × 125 kHz (7.5M) over TCP, every record identical, none missing, ring at most 0.28%; UDP and CSV tails reported: UDP lost nothing, both tails kept up |
| `just gate3 app` | pass, display latency included: 4 × 1 MHz 0 of 3,537 frames missed, latency p50 39 ms, p95 43 ms; 32 × 125 kHz 1 of 3,532 missed, p50 39 ms, p95 42 ms; round trip p95 13 and 6 ms |
| `just gate4` | pass: the format and convert matrix with no failures; the 10 GB packet file's first open and build 72.7 s (142 MB/s), cached reopen whole view 0.08 s |
| `just gate4 app` | pass: every file of the matrix reads the same in the app |
| `just gate5` | pass: the 2 h flight's Full export, 121.4 MB; first chart view 383 ms; the folder check exits 1 with its three reports, as it should |
| Soak | **5 min only**, a pass (not the hour, nor the 15 min of earlier runs, which needs about 30 GB): `ci/gate3.py --app --shape 32 --seconds 300`, 29 GB free. 37.5M records sent, recorded and verified, none dropped or missing, the ring under half full; 6 of 17,921 frames missed; latency p50 38 ms, p95 41 ms, and flat by minute (p95 24.0 ms before the frame allowance in the first minute, 24.4 ms in the fifth) |

### 1.0.0, owner's pass fixes (Dec 21, 2026, `73bd066`)

The fixes from the owner's manual pass change playback's readouts and the Stats and Measure refresh, so the gates that
time playback and display ran again, on the release build of `73bd066` (from 22:31 to 23:12, same Mac, settings and
`caffeinate`; build output now on the internal disk). The rest of the 1.0.0 run below stands: nothing else the gates
measure changed.

| Step | Result |
| --- | --- |
| `just ci-native` | lint passed; the tests were stopped (memory pressure from linking), as CI's macOS job runs the same recipe and passed on `73bd066` |
| `just app-test` | pass: 193 suites, 0 failed |
| `just testplan-runner mac` | written: 144 items, 52 need a person |
| `just gate` | pass: 2 of 1,800 frames missed, longest 2.1 periods, zoomed reduce p95 1.02 ms, round trip p50 4 ms |
| `just gate3 app` | **pass, display latency included**: 32 × 125 kHz 1 of 3,530 frames missed, latency p50 38 ms, p95 41 ms, round trip p95 6 ms; 4 × 1 MHz on the second run (`ci/gate3.py --app --shape 4`) 1 of 3,530 missed, p50 38 ms, p95 41 ms, round trip p95 12 ms. The first 4 × 1 MHz run was invalid, not failed: it drew 717 frames in 60 s, with every record verified |

### 1.0.0 (Dec 21, 2026, `7baad04`)

MacBook Air M1, 8 GB, 59 Hz, macOS 27.3; under `caffeinate -d -i -u`, the app on the owner's settings and cache (backed
up and restored afterwards). Every step ran on the release build of `7baad04`, from 12:23 to 18:00, with two minutes'
rest after each gate file was written. `main` has since moved to `d23fd72`, which changes only docs, the manual, the
test plan, the reference generator, the Python package's README and links, CI and one comment's place in the UI's
source: none of it changes what the app does.
Build output is on a microSD card on USB 2 (`target/release`, `target/debug`, `python/target`), 27 to 49 GB free during
the gates; gate data and recordings on the internal disk.

The first attempt was invalid: the card filled (458 MB free), and the CLI tests, the read-only check and the gate file
failed writing to it. The card's debug build (86 GB) was deleted and the run restarted. Each step that didn't pass ran
once more, after the rest.

| Step | Result |
| --- | --- |
| `just ci-native` | lint passed (after a stale HDF5 build cache in `python/target` was deleted: its CMake cache had `BUILD_TESTING=ON`, the first run's failure); the tests, the app build and its self-test were stopped while linking on the card (about 2 h), as CI's macOS job runs the same recipe and passed on `d23fd72` |
| `just app-test` | pass: 191 suites, 0 failed |
| `just ro-test-mac` | pass: 8 paths unchanged on a read-only image |
| `just testplan-runner mac` | written: 139 items, 47 need a person |
| `just testdata big` | written |
| `just gate` | pass on the settled file: 1 of 1,799 frames missed, longest 2.8 periods, zoomed reduce p95 0.77 ms, round trip p50 4 ms. The run two minutes after the gate file was written failed on one 247 ms frame (14.5 periods; 1 of 1,787 missed, zoomed reduce p95 0.87 ms), as on rc.1, rc.3 and rc.9 |
| `just gate2` | pass: reopen first paint 94 ms (coarse), exact 0.42 s; the 20-trace sweep 0 of 1,800 frames missed, longest 1.1 periods, 59 Hz, zoomed reduce p95 1.03 ms. First-ever open: axes and progress 82 ms, build 6.2 s (1,624 MB/s) |
| `just gate3 core` | pass: 4 × 1 MHz (60M records) and 32 × 125 kHz (7.5M) over TCP, every record identical, none missing, ring at most 0.98%; UDP and CSV tails reported, both kept up |
| `just gate3 app` | **pass, display latency included**, on the second run: 4 × 1 MHz 0 of 3,537 frames missed, latency p50 39 ms, p95 42 ms; 32 × 125 kHz 2 of 3,533 missed, p50 39 ms, p95 42 ms; round trip p95 12 and 6 ms. The first run failed 4 × 1 MHz on latency only, p95 54.5 ms (37.5 ms before the frame allowance), none dropped or missing; its 32 × 125 kHz run passed, p95 43 ms |
| `just gate4` | pass: the format and convert matrix with no failures; the 10 GB packet file's first open and build 110.4 s (93 MB/s; 71.4 s on rc.10), cached reopen whole view 0.21 s |
| `just gate4 app` | pass: every file of the matrix reads the same in the app |
| `just gate5` | pass: the 2 h flight's Full export, 120.8 MB; first chart view 360 ms; the folder check exits 1 with its three reports, as it should |
| Soak | **pass, 15 min**, on the second run (not the hour: no drive for its 120 GB, as for rc.8 to rc.10): `ci/gate3.py --app --shape 32 --seconds 900`, internal disk, 42 GB free. 112.5M records sent, recorded and verified, none dropped or missing, the ring under half full; 5 of 53,934 frames missed; latency p50 39 ms, p95 43 ms, and flat by minute (p95 24.1 ms before the frame allowance in the first minute, 26.5 ms in the fifteenth). The first run was invalid, not failed: it drew 34,209 frames in 900 s (38 a second), with every record verified and the app's checks met |

The CI release workflow, started by hand on `d23fd72`, passed every job: the app on all three systems, the CLI for six
targets, the wheels and sdist, the Docker image, the site and the smoke tests (Gatekeeper rejects the ad-hoc signed app,
as expected); publishing to PyPI and the release are for a tag only.

### 1.0.0-rc.10 (Dec 16–17, 2026, `f8be266`)

MacBook Air M1, 8 GB, 59 Hz; under `caffeinate -d -i -u`, the app on the owner's settings and cache (backed up and
restored afterwards). Every gate ran once, in order, on the release build of `f8be266`, overnight from 22:57 to 01:21,
with 32 to 35 GB free and two minutes' rest after each gate file was written. No run was invalid and none was repeated.

| Gate | Result |
| --- | --- |
| `just testdata big` | written |
| `just gate` | pass, twice: straight after the gate file was written, 1 of 1,799 frames missed, longest 2.9 periods; on the settled file 0 of 1,801, longest 1.3 periods. Zoomed reduce p95 0.78 and 0.80 ms; round trip p50 4 ms |
| `just gate2` | pass: reopen first paint 100 ms (coarse), exact 0.45 s; the 20-trace sweep 1 of 1,801 frames missed, longest 1.6 periods, 59 Hz, zoomed reduce p95 0.91 ms. First-ever open: axes and progress 101 ms, build 5.7 s (1,760 MB/s) |
| `just gate3 core` | pass: 4 × 1 MHz (60M records) and 32 × 125 kHz (7.5M) over TCP, every record identical, none missing, ring at most 0.46%; UDP and CSV tails reported, both kept up |
| `just gate3 app` | **pass, display latency included**: 4 × 1 MHz 2 of 3,527 frames missed, latency p50 38 ms, p95 42 ms; 32 × 125 kHz 0 of 3,534 missed, p50 38 ms, p95 42 ms; round trip p95 13 and 7 ms |
| `just gate4` | pass: the format and convert matrix with no failures; the 10 GB packet file's first open and build 71.4 s, cached reopen whole view 0.16 s |
| `just gate4 app` | pass: every file of the matrix reads the same in the app |
| `just gate5` | pass: the 2 h flight's Full export, 120.8 MB; first chart view 342 ms; the folder check exits 1 with its three reports, as it should |
| Soak | **pass, 15 min** (not the hour: no drive for its 120 GB, as for rc.8 and rc.9): `ci/gate3.py --app --shape 32 --seconds 900`, internal disk, 35 GB free. 112.5M records sent, recorded and verified, none dropped or missing, the ring under half full; 10 of 53,912 frames missed; latency p50 38 ms, p95 43 ms, and flat by minute (p95 25.0 ms before the frame allowance in the first minute, 25.9 ms in the fifteenth) |

### 1.0.0-rc.9 (Dec 15, 2026, `af13586`)

MacBook Air M1, 8 GB, 59 Hz; under `caffeinate -d -i -u`, the app on the owner's settings and cache. Every gate ran first
on the release build of `d78313f` (overnight, Dec 15); gates 1, 2 and 3 app ran again on the release build of `af13586`,
which adds a reopening fix, gate 2's handling of a saved layout, gate 3's reports and the sender's clock. Gates 3 core, 4
and 5 test the CLI, the formats and exports, unchanged since `d78313f`.

| Gate | Result |
| --- | --- |
| `just testdata big` | written |
| `just gate` | pass on the settled file (`af13586`, runs 2 and 3): 1 and 0 of 1,800 frames missed, longest 2.1 and 1.4 periods; zoomed reduce p95 0.73 and 0.75 ms; round trip p50 4 ms. The run straight after the gate file was written failed by one 54 ms frame, 3.2 periods, as on rc.1 and rc.3. On `d78313f`: pass, 1 missed, longest 1.8 periods |
| `just gate2` | pass (`af13586`): reopen first paint 102 ms (coarse), exact 0.48 s; the 20-trace sweep 0 of 1,801 frames missed, longest 1.2 periods, 59 Hz, zoomed reduce p95 0.92 ms. First-ever open: axes and progress 111 ms, build 6.4 s (1,560 MB/s). On `d78313f` it passed but swept at 20 Hz: the owner's settings held a layout saved for `gate2-10G.tlm`, three table panes (found by setting the settings' keys aside in halves). Gate 2 now sets a layout saved for its own file aside (`833f49c`); its pass rule (first paint) is unchanged |
| `just gate3 core` | pass (`d78313f`): 4 × 1 MHz (60M records) and 32 × 125 kHz (7.5M) over TCP, every record identical, none missing, ring at most 0.54%; UDP and CSV tails reported, both kept up |
| `just gate3 app` | **pass, display latency included** (`af13586`): 4 × 1 MHz 1 of 3,530 frames missed, latency p50 38 ms, p95 42 ms; 32 × 125 kHz 0 of 3,534 missed, p50 38 ms, p95 42 ms; round trip p95 13 and 7 ms. On `d78313f` also a pass: p95 43 ms for both |
| `just gate4` | pass (`d78313f`): the format and convert matrix with no failures; the 10 GB packet file's first open and build 81.3 s, cached reopen whole view 0.17 s |
| `just gate4 app` | pass (`d78313f`): every file of the matrix reads the same in the app |
| `just gate5` | pass (`d78313f`): the 2 h flight's Full export, 120.8 MB; first chart view 327 ms |
| Soak | **pass, 15 min** (not the hour: no drive for its 120 GB, as for rc.8), on the app of `af13586`'s release build with its sender: `ci/gate3.py --app --shape 32 --seconds 900`, internal disk, 37 GB free. 112.5M records sent, recorded and verified, none dropped or missing, the ring under half full; 7 of 53,925 frames missed; latency p50 38 ms, p95 42 ms, and flat by minute (p95 24 to 26 ms before the frame allowance, from the first minute to the last) |

The soak took seven runs to get there; each is kept here as it went:

1. `d78313f`, 06:09: invalid. The disk filled (31 GB free at the start; the soak writes about 2 GB a minute).
2. `d78313f`, 06:25, after space was freed: invalid. 69 frames missed in stalls around 06:00 that later runs didn't have.
3. `d78313f`, 08:50: fail on latency only, p95 52.6 ms. Free space fell to 1.9 GB during the run, and late frames
   were slow.
4. `6d18836`, 13:53, 37 GB free: fail on latency only, p95 61.9 ms. Spotlight was indexing at over one core
   afterwards.
5. 14:22, Spotlight idle throughout: invalid (the sender fell behind), p95 74.2 ms.
6. Two A/B runs of 60 s followed, one per build. They put rc.8's published build at p95 65 ms and this build at 41 ms,
   so the build had not regressed. Five minutes of this build gave 40.6 ms.
7. 16:07, with latency by minute: fail, p95 57.9 ms. The median climbed steadily from 21 ms in the first minute to
   42 ms in the fifteenth, while the page's clock stayed within 1 ms of the system's. The system clock was measured
   against the raw clock: it gained 1.20 ms a minute, the climb. The sender scheduled records on the raw clock and
   the gate dated them from the system clock. With the sender on the system clock (`af13586`), the run at 16:36
   passed (above).

Rc.8's soak passed on Dec 13 at p95 39 ms, likely on a day the system clock was trimmed less. Earlier latency
readings of gate 3 over 30 to 60 s runs carry under 1.2 ms of this.

### 1.0.0-rc.8 (Dec 13, 2026, `c2c85f8`; tagged on `7e5703c`, which changes only CI's link checker, a test and docs)

MacBook Air M1, 8 GB, 59 Hz; every gate on the release build of `c2c85f8`, under `caffeinate -d -i -u`, run overnight
after CI was green (owner, Dec 12: gates before the tag, the owner tests the published build). No gates ran for rc.7.
Gate 3's display-latency criterion (D-live-10) has still never passed.

| Gate | Result |
| --- | --- |
| `just testdata big` | written |
| `just gate` | pass: 2 of 1,798 frames missed; round trip p95 5 ms |
| `just gate2` | pass: reopen first paint 85 ms (coarse), exact 0.43 s; the 20-trace sweep 0 of 1,801 frames missed, longest 1.4 periods, zoomed reduce p95 0.88 ms. First-ever open: first paint 142 ms, build 5.9 s (1,701 MB/s) |
| `just gate3 core` | pass: 4 × 1 MHz (60M records) and 32 × 125 kHz (7.5M) over TCP, every record identical, none missing, ring at most 0.88%; UDP and CSV tails reported |
| `just gate3 app` | **fail on display latency only**: 4 × 1 MHz 3 of 3,527 frames missed, latency p50 39 ms, p95 61 ms; 32 × 125 kHz 0 of 3,535 missed, p50 35 ms, p95 54 ms. Full rate, none dropped or missing, ring under half in both |
| `just gate4` | pass: the format and convert matrix with no failures; the 10 GB packet file's first open and build 80.2 s, cached reopen whole view 0.16 s |
| `just gate4 app` | pass: every file of the matrix reads the same in the app |
| `just gate5` | pass: the 2 h flight's Full export, 119.3 MB; first chart view 338 ms, no page errors |
| Soak | **15 min, not the hour** (owner, Dec 13: no drive that can take the hour's 120 GB is at hand; see rc.6), run Dec 13 on the release build of `509b3eb` (D-live-10's latency fix), internal disk, 37 GB free at the start and 10 GB at the end: `ci/gate3.py --app --shape 32 --seconds 900`, a live tab on 32 × 125 kHz (4M samples/s) over TCP. Pass on every check: 112.5M records sent, recorded and verified, none dropped or missing, the ring under half full; 6 of 53,926 frames missed (longest 51 ms), 59.8 data updates a second; latency p50 35 ms, p95 39 ms (pixel, with the frame allowance); round trip p95 7 ms, core reduce p95 5.2 ms, join and upload p95 1 and 2 ms. App memory 147 to 897 MB, mean 650 MB in the first quarter and 373 MB in the last (no growth); WebKit 76 to 112 MB. The app's decoded scratch (16 GB in the cache's `live/`) stays after the gate quits the app, until the next start's sweep |

### 1.0.0-rc.6 (Dec 6, 2026, `a3f130b`; tagged on `abc1d04`, which changes only a test)

MacBook Air M1, 8 GB; the release build of `a3f130b`, run at risk after the tag on automated results only (owner, Dec
6). No gates ran for rc.5. The first gate 2 run had its file on an external USB drive (`TLMBENCH_DATA`), which writes
at 12.7 MB/s: its first-ever open took 315 s and its exact reopen 10.9 s. Rerun from the internal disk, both are faster
than rc.4. Gate 3's display-latency criterion (D-live-10, added Nov 30) has never passed: it fails here too.

| Gate | Result |
| --- | --- |
| `just testdata big` | written |
| `just gate` | pass: 1 frame missed |
| `just gate2` | pass, internal disk: reopen first paint 349 ms (coarse), exact 0.78 s; the 20-trace sweep 0 frames missed; first-ever open: build 6.0 s (the CLI's own cache build 6.5 s) |
| `just gate3 core` | pass: 4 × 1 MHz and 32 × 125 kHz over TCP, every record identical, none missing, ring at most 0.77% |
| `just gate3 app` | **fail on display latency only**: 4 × 1 MHz 2 of 3,526 frames missed, latency p50 43 ms, p95 62 ms (Nov 30: 37, 57); 32 × 125 kHz 0 of 3,534 missed, p50 34 ms, p95 50.5 ms (Nov 30: 58, 83). Full rate and every record verified in both |
| `just gate4` | pass: the format and convert matrix with no failures |
| `just gate4 app` | pass: every file of the matrix reads the same in the app |
| `just gate5` | pass: the 2 h flight's Full export, 119.3 MB in 0.3 s; first chart view 323 ms, no page errors |
| Soak | **not run to the hour**: 32 × 125 kHz over TCP on the internal disk, stopped at 14 min when the disk filled (28 GB free at the start). Until then none dropped or missing, the ring under half full, 17 of 50,243 frames missed at the full rate, latency p50 29 ms, p95 53 ms; app memory 375 to 680 MB. A second try of 30 min with `TMPDIR` on the external drive (a microSD card on a USB 2.0 hub, 13.9 MB/s) was invalid: the card held the app back, 112M of 225M records reached the recording and the display fell minutes behind; still none dropped from the ring, no errors, 16 of 108,259 frames missed |

Rerun on `9af4ff1` (Dec 7), after the recorder fix that macOS CI found (records before their part's file opened):
`gate3 core` pass, both shapes every record identical, ring at most 1.52%; `gate3 app` 32 × 125 kHz 0 of 3,534 frames
missed, every record verified, latency p95 49.8 ms (fails on the latency criterion with the vsync allowance);
4 × 1 MHz invalid (the window hidden or the sender late), still every record verified and 2 of 3,527 frames missed.
The release's tag moved to the fix (owner's OK: nothing had been published).

The soak writes about 33 MB/s, twice what the note below says: since `245ea7b` (Dec 1, every recording raw) a live tab
writes the raw bytes (the recording, under `TMPDIR`) and their decoded records (a scratch file in the app cache, under
`live/`, removed when the tab closes; the cache's sweep removes one a killed app left). An hour needs about 120 GB
free across the two, on a drive that writes 35 MB/s or more: set `TMPDIR` and `TLMBENCH_CACHE` both to it.

### 1.0.0-rc.4 (Nov 30, 2026, `aaeead4`; tagged on `b145ff6`, which changes only tests)

MacBook Air M1, 8 GB, 59 Hz; every gate on the release build of `aaeead4`, `caffeinate -d -i -u` held for the whole
run. This was the third run of the gates. The first (`f24c49c`) passed every gate but the soak, which drew a 32-channel
live tab at ~35 fps for the hour. Gate 3 had passed with the same fault, since it judged missed frames against the frame
rate it saw. Timed in the page, joining live tails took 22 ms per reply (rc.4's D-live-09): fixed in `70b0a6b`. The
second run (`70b0a6b`) missed 37 of 3,536 frames in `gate3 app`'s 32-channel shape, just over 1%. Trace uploads'
per-column allocation was cut in `2feec82` (5.5 → 3.1 ms a reply). Gate 3 now needs the display's full frame rate
(50 fps or more) and reports the page's join, upload and draw times.

| Gate | Result |
| --- | --- |
| `just testdata big` | written |
| `just gate` | pass, both runs (also the first, straight after the files were written): settled run 0 of 1,800 frames missed, longest 1.4 periods |
| `just gate2` | pass: reopen first paint 176 ms (coarse), exact 1.4 s; the 20-trace sweep 4 frames missed, longest 1.6 periods. First-ever open: build 6.5 s |
| `just gate3 core` | pass: 4 × 1 MHz and 32 × 125 kHz over TCP, every record identical, none missing, ring at most 0.21% (UDP 0.12%) |
| `just gate3 app` | pass: 4 × 1 MHz 0 of 3,536 frames missed, 32 × 125 kHz 1 of 3,539, both at the full rate (17 ms); every record verified |
| `just gate4` | pass: the format and convert matrix with no failures; the 10 GB zstd packet file's cached reopen 0.041 s (first index build 77.6 s) |
| `just gate4 app` | pass: every file of the matrix reads the same in the app |
| `just gate5` | pass: the 2 h flight's Full export; first chart view 331 ms, no page errors |
| Soak | pass, an hour (the external exFAT drive as `TMPDIR`): a live tab on 32 × 125 kHz (4M samples/s) over TCP. 450M records sent, recorded and verified, none dropped or missing, the ring under half full; 116 of 215,904 frames missed, at the full rate; joining tails 2 ms a reply (p50), uploading 3 ms |

### 1.0.0-rc.3 (Nov 27, 2026, `9ddc1e5`)

MacBook Air M1, 8 GB, 59 Hz; every gate on the release build of `9ddc1e5`, with `caffeinate -d -i -u` held for the
whole run (the screen locked overnight between gates the first time: `gate3 app`'s 4 × 1 MHz shape ran behind it and
was invalid, and was run again).

| Gate | Result |
| --- | --- |
| `just testdata big` | written |
| `just gate` | pass on the settled file (runs 3 and 4): 0 and 1 of 1,800 frames missed, longest 1.4 and 1.6 periods; zoomed reduce p95 0.87 and 0.83 ms; round trip p50 4 ms. The two runs straight after the gate files were written (2.8 GB) failed by one long frame each, 3.1 and 3.4 periods, as rc.1's first run did |
| `just gate2` | pass: reopen first paint 162 ms (coarse), exact 1.3 s; the 20-trace sweep 4 of 1,800 frames missed, longest 2.2 periods. First-ever open: build 6.6 s (1,507 MB/s) |
| `just gate3 core` | pass: 4 × 1 MHz and 32 × 125 kHz over TCP, every record identical, none missing, ring at most 0.12% (UDP 0.27%); recorder 2.4% of a core; CSV tails reported |
| `just gate3 app` | pass: 32 × 125 kHz 7 of 3,533 frames missed; 4 × 1 MHz (run again with the screen unlocked) 1 of 3,538; every record verified |
| `just gate4` | pass: the format and convert matrix with no failures; the 10 GB zstd packet file's cached reopen 0.042 s (first index build 77.5 s, 133 MB/s) |
| `just gate4 app` | pass: every file of the matrix reads the same in the app |
| `just gate5` | pass: the 2 h flight's Full export; first chart view 346 ms, no page errors |
| Soak | pass, an hour (Nov 27, the external exFAT drive as `TMPDIR`): a live tab on 32 × 125 kHz (4M samples/s) over TCP. 450M records sent, recorded and verified, none dropped or missing, the ring under half full; 124 of 215,918 frames missed. App memory 411 to 1,634 MB, mean 1,009 MB in the first quarter hour and 858 MB in the last (no growth); WebKit 100 to 196 MB |

### 1.0.0-rc.2 (Nov 26, 2026, `657160f`; tagged before the window gates, owner's call)

MacBook Air M1, 8 GB; the release build of `657160f`. The gates that open the app's window (`gate`, `gate2`, `gate3 app`,
`gate4 app`) and the soak are still to run: the screen locked during `just gate` and its window never drew (a locked
screen stops a window's frames even under `caffeinate -d`; turn off "Require password" for the run). A bug they find
starts rc.3.

| Gate | Result |
| --- | --- |
| `just gate3 core` | pass: 4 × 1 MHz and 32 × 125 kHz, TCP and UDP, every record identical, none dropped by the ring; CSV tails reported |
| `just gate4` | pass: no failures in the format and convert matrix; the 10 GB zstd packet file's cached reopen 0.041 s (first index build 75.9 s, 136 MB/s) |
| `just gate5` | pass: first chart view of the Full export 354 ms, no page errors |

### 1.0.0-rc.1 (Nov 24, 2026, `63360a1`)

MacBook Air M1, 8 GB, 59 Hz, a 1580 px window, 23 GB free; every gate on the release build of `63360a1`.

| Gate | Result |
| --- | --- |
| `just testdata big` | written (`big/big-100M.tlm`, 400 MB) |
| `just gate` | pass: 1 of 1,801 frames missed, longest 1.6 periods; zoomed reduce p95 0.73 ms, whole file p50 3.7 ms; round trip p50 3 ms. (On `a8d9652` the first of three runs failed by one 60 ms frame, 3.5 periods, right after the 2.8 GB of gate files were written; the next two passed.) |
| `just gate2` | pass: reopen first paint 154 ms (coarse), exact 1.3 s; 20-trace sweep 2 of 1,801 frames missed, longest 1.6 periods, zoomed replies p95 4.9 ms. First-ever open: axes and progress 99 ms, build 7.3 s (1,375 MB/s) |
| `just gate3 core` | pass: 4 × 1 MHz and 32 × 125 kHz, TCP and UDP, every record identical, none dropped or missing, ring at most 0.12%; recorder 2.4% and 5.5% of a core (TCP). CSV tails kept up at 1M and 4M samples/s |
| `just gate3 app` | pass: 0 of 3,539 frames missed in both shapes (longest 21 and 25 ms), every record verified |
| `just gate4` | pass: 53 format and convert checks; the 10 GB zstd packet file's cached reopen 0.048 s (first index build 80.5 s, 128 MB/s). On `a8d9652` it failed (53.5 s): with under 10 GB free, the pyramid's build evicted the packet index (fixed in `644df60`; the same low-disk case now reopens in 0.03 s) |
| `just gate4 app` | pass: all nine files read the same in the app |
| `just gate5` | pass: the 2 h flight exports Full at 118.8 MB in 0.3 s; first chart view 284 ms, no page errors |
| Soak | pass, an hour (Nov 24, external exFAT USB drive, `TMPDIR` pointed at it so the recording went there): a live tab on 32 × 125 kHz (4M samples/s) over TCP. 450M records sent, recorded and verified, none dropped or missing, the ring under half full; 178 of 215,893 frames missed (0.08%), longest 81 ms; core reduce p95 12.1 ms, round trip p95 15 ms. App memory 420 to 1,105 MB, mean 782 MB in the first quarter hour and 744 MB in the last (no growth); WebKit 139 to 208 MB, 154 and 169 MB. 57 GB written. A first run of 15 min on the internal disk: the same, 46 of 53,927 frames missed |

The hour needs about 60 GB free for its recording (a live tab writes everything it receives, about 16 MB/s at 4M
samples/s; 86 GB for 4 × 1 MHz), and as much again in the app cache for the decoded scratch since rc.5 (see
"1.0.0-rc.6"): run it with `TMPDIR` and `TLMBENCH_CACHE` on a drive that sustains 35 MB/s or more, e.g.
`TMPDIR=/Volumes/X python3 ci/gate3.py --bin target/release --app --shape 32 --seconds 3600`, with the app's memory
sampled each minute (`ps -axo rss=,comm=`).
