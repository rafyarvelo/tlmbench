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
type), channels, power cycles, how many rows a reader that holds backward times flags (`rows_with_time_backwards`), how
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

## What the first run found (Dec 20, 2026: `v1.0.0-rc.10` and docs, Linux, 4 cores, release build)

`just stress-read large`, each file with a cold cache of its own. Open is `tlmbench info` (a CSV or Parquet file is read
into the cache here); stats is `query stats`, which builds the pyramid and then reads every value.

| File | MB | Rows | Open s | Stats s |
| --- | --- | --- | --- | --- |
| `long/long.csv` | 2,413 | 50M | 2.8 | 0.4 |
| `long/long.parquet` | 1,472 | 50M | 2.2 | 0.3 |
| `long/long.bin` (fixed-width) | 1,200 | 50M | 0.7 | 1.0 |
| `long/long.zstd.bin` (packets) | 835 | 50M | 1.4 | **48.9** |
| `mixed/mixed.zstd.bin` (3 types) | 1,278 | 50.6M | 6.2 | **73.8** |
| `mixed/frames.bin` (2 types, uncompressed) | 625 | 27.5M | 4.9 | **52.5** |
| `resets/ticks.bin` (one-record frames) | 825 | 25M | 3.6 | **60.8** |
| `damaged/damaged.zstd.bin` | 420 | 24.5M | 1.1 | **23.5** |
| `wide/wide.csv`, `.parquet`, `.bin` | 994 to 1,407 | 100k × 2,000 | 2.9 to 4.0 | **fails** |
| the rest (no-time, uptime, rtc, messy, quoted-late) | 853 to 1,810 | 25M | 0.02 to 3.8 | 0.1 to 2.0 |

What breaks:

1. **A file with more than about 4 KB of channels a row and more than one build block can't be charted.** Its pyramid
   build ends with "the cache entry is damaged (delete it to rebuild): wrong size" on `times.bin`, every time. A block
   is narrower than 64k rows when a row is wider than 4 KB (`block_level` in `crates/store/src/pyr.rs`: 256 MB a
   block), and the time index takes `(s..e).step_by(CHUNK_SAMPLES)` from each block's own start, so it gets one entry
   a block instead of one every 64k rows, and `open_built` refuses it. Seen with 2,000 f32 channels from 16,384 rows
   on, and with a 600-column CSV (f64) of 20,000 rows; a 500-column CSV of 70,000 rows is fine. The release test's
   `wide/wide-10G.bin` (773 f64 channels) has that shape; `wide-58M.bin` is one block, so it passes.
2. **Packet files build 25 to 50 times slower than the same records fixed-width**: 50M records in 49 s (4M samples a
   second, 42 s of it system time) against 1 s for `long.bin`, compressed or not (`frames.bin` is uncompressed).
3. **Power cycles collapse the timeline.** A time that starts again at 0 is held at the latest time so far
   (`crates/decode/src/backwards.rs`), so in `uptime.*` 86% of the rows at small (98% at large: every boot after the
   first until its uptime passes the longest before it) stack at one instant, in CSV, Parquet and binary alike. The
   note says so, but those rows can't be looked at by time. `rtc.csv` loses only the 3 s after each power-on;
   in `ticks.bin` at large, 191 of the 500 resets come from above half the counter's range and read as a wrap
   (time jumps 655 s on), the other 309 as time going backwards.
4. **Damaged packets and skipped CSV rows are counted but never shown.** `damaged.zstd.bin` loses the records of its
   bad packets (`bad_packets` and `skipped_bytes` in `packets.rs`) and `messy.csv` skips the rows whose time doesn't
   parse (`skipped_rows`), with no note in `info`.
5. **One bad cell in the first 10,000 rows drops a numeric column.** In `messy.csv` a single `#VALUE!` makes
   `Current` text, and with more than 256 different texts it is left out.
6. **`tlmbench cache build` refuses a file with packet types**, `--type` or not: it calls `Store::open`, not
   `open_part`. `query stats --type` works.

What holds: no crash or hang on any file; the Parquet file with no footer is refused with its name (exit 2); CSV with
a BOM, CRLF, ragged rows and a header again mid-file opens; quotes found after the sampled rows are read right; 2,000
columns open in 3 to 4 s; files with no time open on the row number.
