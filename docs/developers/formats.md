# File formats

What the code reads and writes, for people who write other tools against it. The code's own doc comments are the
reference where a table here is short: `crates/decode/src/reference.rs`, `descriptor.rs`, `crates/core/src/wire.rs`,
`crates/store/src/lib.rs`.

## The `.tlm` reference format

Fixed-width records behind a small header that embeds the file's own descriptor, so a file opens with no extra
configuration. Little-endian.

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 8 | magic `TLMBENCH` |
| 8 | 2 | format version (1) |
| 10 | 2 | flags (0) |
| 12 | 4 | header length: bytes before the first record, a multiple of 64 |
| 16 | 4 | descriptor length in bytes |
| 20 | 4 | reserved (0) |
| 24 | n | the descriptor (UTF-8 TOML), zero-padded to the header length |

Records follow back to back; a trailing partial record is ignored. The descriptor's `header_size` is ignored: the header
length wins. `tools/gen` (`tlmbench-gen`) writes it; `tlmbench convert` writes CSV, Parquet, Arrow IPC, HDF5 and MAT.

## Descriptors

A descriptor is a TOML file that lays out fixed-width records (or packets), so a new binary layout is a config file, not
a recompile. `schema = 1`.

```toml
schema = 1
name = "Bench records"
files = ["*.bin"]       # the files this descriptor decodes, by name (`*` matches any text)
endian = "little"       # little | big
header_size = 0         # bytes before the first record
record_size = 12

[time]
source = "field"        # rate | field | counter | index
field = "t"             # an integer, or f32/f64 rounded to the nanosecond
unit = "us"             # ns | us | ms | s
# channel = false       # the field is only the time, not a channel too (field and counter; a channel by default)
# t0_ns = 0             # added to every time (rate, field and counter)
# source = "rate": rate_hz = 1000.0, t0_ns = ...
# source = "counter": field = "ticks", clock_hz = 1000000.0, wraps_at = 65536

[[fields]]
name = "battery"
type = "i16"            # i8 i16 i32 i64 u8 u16 u32 u64 f32 f64
offset = 8
unit = "V"
scale = 0.001           # value = raw * scale + value_offset (`offset` above is the byte offset)
```

Also: `bits = { shift = 4, width = 3 }` on a field takes a run of bits; `sequence = "seq"` names an integer field counting
frames (a live source counts the lost ones); `[packets]` frames records in packets (`sync`, `header_size`, a length field,
`checksum`, `compression`), and `[[packet_types]]` give each type its own layout; `plugin = "name"` hands a field or a
packet type to a payload plugin; `companion = "telemetry.def"` names a file those plugins read
([Companion files and settings](decoder-plugins.md#companion-files-and-settings)); `events = ["mode"]` names fields whose changes are events; a field's `category`
groups it in the channel list. [`.tlmbench/` configuration files](../reference/config.md)
has every key (unknown keys are rejected).
A folder's `.tlmbench/decoders/` holds the descriptors it shares; the ones you save yourself stay with the app.

The same descriptor decodes the live stream from the logger, which is recorded raw, the bytes as received (Dec 1): a
session keeps a copy of it (`header_size = 0`, a stream has no file header) naming its recording, and of the companion
file it names. Over UDP the datagrams
are recorded back to back, exactly as received, and read as one byte stream, so **a sender should put whole records in
each datagram**: one that ends part-way through a record shifts every record after it. Over TCP or a serial port each
connection is a file of its own, and a record cut short at its end is left out by the reader.

## The cache

Under the cache root (`--cache`, `$TLMBENCH_CACHE`, or the OS cache folder), never beside the data:

- `csv/<key>/`, `parquet/`, `hdf5/`, `mat/`: a decoded CSV, Parquet, HDF5 (or MAT v7.3) or MAT v5/v7 file: `manifest.json`, one plain little-endian file per column (`t.i64` for times,
  `c<k>.f64` per numeric column, `x<k>.f64` a text column's codes), memory-mapped on reopen. The key joins the
  file's fingerprint with its import profile, so another profile decodes into its own entry. Written to a temporary folder and renamed into place, so a
  failed build leaves nothing. An `hdf5/` entry's manifest lists under `outside` every place where the reader looked for
  another file (a virtual array's, a link's, external storage) with the size and time of what was there; when one
  differs, or the list is missing (1.0.1), the entry is made again under the same name, with another `mark`: a program that opens it reads the mark
  again once the files are open, and starts over when it isn't the one it began with. The list is part of the keys
  below, so summaries, derived channels and check results follow, while events and alignments stay with the file.
- `pyr/v3/<key>/`: the pyramid: `manifest.json`, `levels.pyr` (every channel in one file, channel after channel; each
  channel's levels back to back, level 4 first, 88-byte little-endian summaries: first and last times, min and max with
  their sample indexes, first and last values, sum, sum of squares, count; v2 had a file per channel), `gaps.bin` and
  `times.bin`. The key hashes the source's fingerprint with how it is decoded (descriptor,
  scale and offset, profile), so a changed file never reads stale summaries. A build resumes after an interruption
  (`progress.json`), and `manifest.json` is written last. The cache is held to its limits (`limits.json`, below): the
  least recently opened entries go first, and entries in use are kept.
- `derived/<key>/`, `events/<fingerprint>.json`: derived channels and the events you added.
- `packets/`, `plugin/`, `payload/`: a packet file's index, and what a decoder or payload plugin decoded. A plugin's
  key also joins the contents of each companion file it was lent and its settings, so a changed one decodes again.
- `live/`: a live view's decoded records (a scratch `.tlm` per source), dropped with the view; the recording itself is
  the raw file in the session folder (where Settings records live sessions, or `$TLMBENCH_RECORDINGS`), never in the cache.
- `use/`: a lock file per source in use, so a trim never removes what a process has open.
- `limits.json`: the cache's size limit, written by the app from Settings › Cache, for example
  `{ "cap_gb": 20.0, "keep_newest": true }`. Every `Store` that opens the cache root reads it (the app, the CLI, the
  Python bindings), so they all trim by the same rules; a missing or unreadable file means the defaults (20 GB, keep
  newest on), and a cap under 1 GB reads as 1 GB. A trim (after a pyramid build, or when the limit changes) removes the
  least recently opened entries while the cache is over `cap_gb` or the disk has under 10 GB free (not a setting). With
  `keep_newest`, it never removes the entries of the source opened last (every entry with its fingerprint, so a plugin's
  decode and its pyramid stay together), even when they alone are over the cap. Entries in use are never removed. Clear
  cache ignores `keep_newest`: it removes every entry not in use.

## `.tlmbench/`: shared configuration

A folder's `.tlmbench/` holds what a team shares, one small file per object: TOML for files people edit, JSON for layouts.
Only **Share** (and `tlmbench config`) writes it. [`examples/recordings/.tlmbench/`](../../examples/recordings/.tlmbench)
is a worked example, and [`.tlmbench/` configuration files](../reference/config.md) lists every key of every file.

| Path | What |
| --- | --- |
| `checks/*.toml` | rule-and-check sets: `[[check]]` tables (`kind` = `check` or `rule`) |
| `categories.toml` | event categories, `[[category]]`: `id`, `name`, `color` (`"#rrggbb"`), `show_on_charts` (default true), `icon` (a name in `icons/`) |
| `recipes/*.toml` | derived-channel recipes |
| `views/*.tlmview.json` | shared layouts |
| `widgets/<id>/` | a widget: `widget.toml` (manifest) and its SVG or `widget.js` (code; runs only after the trust prompt) |
| `decoders/*.toml` | format descriptors; a companion file one names may lie beside it, in its own format |
| `profiles/*.toml` | import profiles: `schema`, `header` (a CSV's column names, or an HDF5 or MAT file's array names) and `[profile]` (the time, the rate, each column's name, unit, kind and category, and the check sets, recipes, layout, panes, event columns and prefix its files open with); every key is in [the reference](../reference/config.md) |
| `icons/*.svg` | icons that categories and widgets name |
| `events/*.toml` | events added to a file, by file |
| `timemaps/*.toml` | how a pair of files lines up: the method, its channels (`channel`, and `in_target` when the other file names it otherwise) and the knots |
| `alignment.toml` | `schema = 1`; how a new pair of the folder's files lines up: `method` (`starts`, `clock`, `timesrc`, `xcorr`, `events`, `plugin`) and what it needs (`channel`, `in_target`, `plugin`, `params`) |
| `channels.toml` | `schema = 1`; by channel name, `[channels.<name>]`: `unit`, `decimals`, `labels` (stored value as text = label), `alarm_low`, `warn_low`, `warn_high`, `alarm_high`, `color` (palette slot 1–8 or `"#rrggbb"`), `width` (1 thin, 2 thick, 3 heavy), `dash`, `step`. Unknown keys are refused. The folder's unit, decimals, labels and limits win over a person's own; their colour and line win over the folder's. The CLI's `check` and derived channels and Python read its labels and limits |
| `plugin-settings/<plugin>.toml` | `schema = 1`, `plugin` (its name) and `[settings]`: a plugin's settings by key, as text, a number or `true` and `false`; values only, never a chosen file. They win over a person's own unless they set the folder's aside. Unknown keys and a plugin's personal settings are left out, with a note |
| `plugins/*.wasm` | sandboxed plugins (never native ones) |

`tlmbench validate` lints a `.tlmbench/` folder.

## The view reply

The binary reply to a viewport query: little-endian, every array 8-byte aligned so the UI's `Float32Array`s view it with no
copy. A batch (one `view` request: every pane and the overview under one generation) frames one message per entry.

```text
message header (40 B):  magic "TLMV" · u16 version (3) · u16 flags · u32 generation · u32 trace count
                        · i64 origin_ns · f64 x_scale_ns · i64 built_until_ns
per trace (32 B):       u32 channel · u32 n · u32 kind · u32 reduce_us · f32 y_min · f32 y_max · u32 d · u32 0
                        · f32 x[n] · f32 y[n] · u32 dashed[d] (padded to 8 bytes)
batch header (16 B):    magic "TLMB" · u16 version · u16 0 · u32 generation · u32 entry count
per entry (16 B):       u32 id · u32 0 · u32 offset · u32 length   (then the messages, back to back)
```

Flag bit 0: the pyramid is still being built, only samples up to `built_until_ns` are summarised. Trace kind bits:
M4 (else raw), coarse (drawn from whole summaries, to be replaced by an exact reply), from the pyramid. A sample's time is
`origin_ns + x * x_scale_ns`; a NaN in `y` is a gap. `crates/core/src/wire.rs` is the reference, the UI's `wire.ts` decodes
it, and `t_wire` checks the two against a golden batch.

## The daemon's frames

`tlmbench-app --daemon` serves the app's commands over a loopback WebSocket guarded by a token. A request is a command
name and its arguments as JSON; replies, channel messages (build progress) and events come back as binary frames
`[kind u8][id u32 LE][payload]`: kind 0 a JSON reply, 1 a raw reply (the view reply above), 2 an error, 3 and 4 a JSON or
raw channel message (payload `[index u32 LE]` then the message), 5 an event. `app/src-tauri/src/daemon.rs` is the reference.

## HTML exports

A folder: `index.html`, the viewer's script, the core as WebAssembly, `export.json` (the manifest) and the data in chunks
with a BLAKE3 checksum each, under `data/f<k>/` per file: `t.<j>.bin` times (i64 ns, none for a fixed rate),
`c<n>.<j>.bin` shown values (f64 little-endian, NaN for missing) and `c<n>.pyr.bin` pyramid levels.
`crates/export/src/html.rs` is the reference. The manifest's `display` holds how the app drew the export when it was
made: `gap_lines`, and by channel name `limits`, `channels` (alias, colour, decimals, unit, line) and `labels` (value
maps); the viewer takes them as its settings. A single-file
export holds the same in one page. [the manual's Exporting chapter](../manual/12-exporting.md) says what a user sees,
[`viewer-store.md`](viewer-store.md) what the manifest lists (pyramid levels, raw windows, checksums) and the rule
the viewer keeps: every value shown is a raw sample or an exact aggregate, and a view without the samples it needs says
"finer detail not in this export".
