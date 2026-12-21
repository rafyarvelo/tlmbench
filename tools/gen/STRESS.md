# Stress files

`tlmbench-gen --stress` writes recordings shaped to push the readers rather than to look nice: many rows, 2,000
channels, no time at all, power cycles, mixed packet types and damaged files. Only the generator is in the repository;
the files are rebuilt from the seed, the same every time on every OS.

```sh
just gen-stress                  # small: every case, ~90 MB, a second; into $TLMBENCH_DATA/stress-small
just gen-stress large            # ~22 GB, about 3 minutes (4 cores)
just gen-stress huge long,resets # ~2,500 times small: 10 to 30 GB a file, so pick cases and check the free space
just stress-read large           # every file through the CLI, timed

# or directly
cargo run --release -p tlmbench-gen -- --stress wide,damaged --preset small --out /tmp/stress
tools/gen/stress-read.sh /tmp/stress
```

`--seed` and `--start` work as for the other files; `--samples`, `--channels`, `--rate` and `--format` don't apply.

## The cases

Each case is a folder. Binary files have their descriptor in the folder's `.tlmbench/decoders/`, with `files = […]`
naming them, so the app and the CLI open them with no options. Rows below are the small preset; large is 250 times
that, huge 2,500 times.

| Folder | Files | What it pushes |
| --- | --- | --- |
| `long/` | `long.csv`, `long.parquet`, `long.bin`, `long.zstd.bin` | 200k rows of 4 channels at 1 kHz: CSV with µs times, Parquet in row groups of 100k, fixed-width records behind a 64-byte header, zstd packets of 1,000 records (CRC-32) |
| `wide/` | `wide.csv`, `wide.parquet`, `wide.bin` | 2,000 channels (`bus00.cell000` … `bus19.cell099`, V) plus 20 text columns, at 100 Hz; 8,008-byte records with a category per bus |
| `no-time/` | `no-time.csv`, `no-time.parquet`, `no-time.bin` | 100k rows of 8 channels and nothing that says when: the x axis is the row number |
| `resets/` | `uptime.csv`, `uptime.parquet`, `uptime.bin`, `rtc.csv`, `ticks.bin` | 100k rows with 20 power cycles (500 large, 5,000 huge) at random places: time since power-on that starts again at 0; a real-time clock that reads 2000-01-01 for 3 s after each power-on until GPS sets it; frames timed by a u16 tick counter that restarts at 0 |
| `mixed/` | `mixed.zstd.bin`, `frames.bin` | Packet types in one file: zstd packets of imu (1 kHz, 100 records a packet), gps (10 Hz) and status (1 Hz, bit fields), plus a type no descriptor claims every 5 s; and fixed frames of two sizes (no length field: the type gives the size, CRC-16) |
| `damaged/` | `messy.csv`, `quoted-late.csv`, `damaged.zstd.bin`, `no-footer.parquet` | A byte-order mark, CRLF, a repeated and an empty column name, and about one row in 500 broken (too few or too many fields, a time that doesn't parse, `NA`/`null`/`-`, `#VALUE!`, the header again, a blank line, a time 10 s back); a quoted field with a line break only after the rows a reader samples; packets with a flipped byte, junk before them, an impossible length or cut short; a Parquet file with no footer |

`expected.json`, beside the folders, lists every file with its size and what a reader should find: rows (per packet
type), channels, power cycles, how many places the time starts again (`time_restarts`), how
many of each kind of damage, and the records lost with the damaged packets. The test
`stress_files_open_with_the_rows_and_trouble_expected_json_says` (`tools/gen/tests/cli.rs`) opens every small file
through the real readers and checks them against it.

## Live

The live path has its own generator modes, which take any size:

```sh
tlmbench-gen --send tcp://127.0.0.1:5555 --rate 100K --channels 64 --seconds 600 --descriptor-out live.toml
tlmbench-gen --append grow.csv --rate 10K --channels 32 --seconds 600 --rotate-at 300   # a growing log, cut once
tlmbench-gen --verify recording.bin --rate 100K --expect 60000000                        # every record, in order
```

## What the first run found, and the fixes (Dec 20 and 21, 2026)

`just stress-read large`, each file with a cold cache of its own, on Linux with 4 cores and a release build. Open is
`tlmbench info` (a CSV or Parquet file is read into the cache here); stats is `query stats`, which builds the summaries
the charts draw from and then reads every value. Before is `v1.0.0-rc.10`; after is the fixes below.

| File | MB | Rows | Open s before → after | Stats s before → after |
| --- | --- | --- | --- | --- |
| `long/long.csv` | 2,413 | 50M | 2.8 → 3.1 | 0.4 → 0.4 |
| `long/long.parquet` | 1,472 | 50M | 2.2 → 2.5 | 0.3 → 0.3 |
| `long/long.bin` (fixed-width) | 1,200 | 50M | 0.7 → 0.7 | 1.0 → 1.0 |
| `long/long.zstd.bin` (packets) | 835 | 50M | 1.4 → 1.3 | **48.9 → 3.0** |
| `mixed/mixed.zstd.bin` (3 types) | 1,278 | 50.6M | 6.2 → 2.2 | **73.8 → 4.8** |
| `mixed/frames.bin` (2 types, uncompressed) | 625 | 27.5M | 4.9 → 5.3 | **52.5 → 1.6** |
| `resets/ticks.bin` (one-record frames) | 825 | 25M | 3.6 → 3.5 | **60.8 → 2.6** |
| `damaged/damaged.zstd.bin` | 420 | 24.5M | 1.1 → 0.5 | **23.5 → 1.7** |
| `wide/wide.csv`, `.parquet`, `.bin` | 994 to 1,407 | 100k × 2,000 | 2.9 to 4.0 → 0.5 to 3.5 | **failed → 0.5 to 1.2** |
| the rest (no-time, uptime, rtc, messy, quoted-late) | 853 to 1,810 | 25M | 0.02 to 3.8, the same | 0.1 to 2.0, the same |

What was wrong, and what changed:

1. **A file over about 4 KB a row with more than one build block couldn't be charted**: its summaries failed as "the
   cache entry is damaged: wrong size" on `times.bin`, every time. A block is 16k rows at that width, shorter than the
   64k rows a time-index entry covers, and the index took an entry at each block's start. It now takes one every 64k
   rows (`crates/store/src/pyr.rs`; test `a_wide_recording_with_blocks_shorter_than_a_time_chunk_builds_and_reopens`).
2. **Packet files built 25 to 50 times slower than fixed-width.** The gap scan read each record's time on its own, and
   each read decoded the record's packet again through a small shared cache. `Times::fill` now reads a range at once
   (packets decode each packet once for it), the gap scan reads by the 64k-row chunk, and each thread keeps one
   Zstandard context instead of making one a packet (`crates/core/src/gaps.rs`, `time.rs`, `crates/decode/src/packets.rs`,
   `packets_core.rs`; test `the_scan_reads_times_by_the_chunk`).
3. **Power cycles collapsed the timeline**: a time that starts again was held at the latest time so far, so 86% (small)
   to 98% (large) of `uptime.*` stacked at one instant. Now, where a row reads earlier than the latest time, it and the
   rows after follow the latest time one usual interval on, keeping their own spacing, until the file's own time
   passes them again (a clock set again: `rtc.csv` returns to real time after each GPS fix). It is still flagged, one
   note place per restart, and never reordered; the time column keeps the numbers as written. CSV, Parquet, HDF5 and
   MAT caches and packet indexes are built again once (`crates/decode/src/backwards.rs`, `strided.rs`).
4. **Damaged packets and skipped CSV rows were counted but never shown.** Notes now say how many rows were left out for
   their time, how many packets were damaged, how many are of a type the descriptor doesn't name, and how many bytes
   are in no good packet.
5. **One bad cell in the first 10,000 rows dropped a numeric column.** A column is numbers when 99% of its sampled
   values parse; the rest read as missing, and a note names how many and the first (`messy.csv`: "Column "Current": 3
   of the first 9998 values aren't a number (first "#VALUE!")").
6. **`tlmbench cache build` refused a file with packet types.** It builds each type, or the one `--type` names.

The test `stress_files_open_with_the_rows_and_trouble_expected_json_says` checks 3 to 5 on the small files; nothing
crashed or hung before or after, and the Parquet file with no footer is still refused with its name (exit 2).
