# Writing a decoder: a guide

For people who need TelemetryBench to read a binary format it doesn't know. It walks through the four ways in, from a
config file to C code, with a worked example of each that builds and runs against the current code. [Plugins](plugins.md)
is the reference this guide leans on (the sandbox's limits, where plugins load from, the C interface's rules), and
[`crates/plugin/wit/tlmbench.wit`](../../crates/plugin/wit/tlmbench.wit) is the interface itself.

CSV, TSV, Parquet, HDF5, MAT and `.tlm` files open as they are; a CSV family that needs the same names and units every
time wants an [import profile](../reference/config.md), not a decoder. Everything here is for binary formats.

## Pick the lowest tier that does the job

| Tier | You write | Runs | Choose it when |
| --- | --- | --- | --- |
| 1. Descriptor | a TOML file | in the core | records are fixed-width, optionally framed in packets (sync word, length, type, checksum, compression) |
| 2. Payload plugin | a WASM component (`world payload`) | sandboxed | a descriptor frames the packets, but one packet type's payload, or one field, needs code |
| 3. Decoder plugin | a WASM component (`world decoder` or `growing-decoder`) | sandboxed | the file as a whole is beyond a descriptor: blocks, mixed layouts, compression the descriptor doesn't offer, a clock that needs judgement |
| 4. Native decoder | a shared library against a C header | in the app, with the user's rights | as tier 3, when the sandbox is too slow or you must link an existing C library |

Each tier works the same everywhere a file opens: the app, `tlmbench`, the Python bindings, live streams, and (tiers 1
to 3) browser-only mode. A decoded file goes into the cache once and is read from there after, so the store, the
pyramid and every view never know which tier decoded it.

## The examples

[`examples/decoders/`](../../examples/decoders) holds one worked example per tier, and `make_samples.py` writes the
files they decode (standard-library Python, the same bytes every run):

```sh
python3 examples/decoders/make_samples.py /tmp/samples       # bench.pkt, bench.blog, bench.demo, bench.msg, bench.msgdef
```

The outputs below came from those files and a release build of `tlmbench` on this commit.

## Tier 1: a descriptor

A descriptor says where each field sits in a record and how records are timed. It needs no build and no trust: put it
in a folder's `.tlmbench/decoders/` (shared with the folder) or save it from the app's descriptor form (kept with the
app), and every file its `files` patterns match opens through it. `--descriptor FILE` names one for a single command.
[`.tlmbench/` configuration files](../reference/config.md#decodersnametoml-a-binary-record-or-packet-layout) lists every
key; unknown keys are refused, so a typo is an error, not a silently ignored line.

What it covers:

- **Records:** `header_size` bytes to skip, then `record_size`-byte records; `endian`; each field's `type`, byte
  `offset`, `scale` and `value_offset`, `unit`, `category`, and `bits` for a run of bits inside an integer.
- **Packets:** `[packets]` with a `sync` word, a `length` field (`counts` the payload or the whole packet, `adjust` for
  an off-by-n length), an `id` field, a `checksum` (`sum8`, `crc16-ccitt`, `crc32`) and a payload `compression`
  (`zstd`, `lz4`, `gzip`). The host scans for sync words, drops packets whose checksum fails (counted, not fatal),
  and decompresses each payload before reading it. A payload holding several records is read as several records.
- **Packet types:** `[[packet_types]]`, one per `id` value, each with its own `record_size`, time and fields. Each type
  opens as a recording of its own (`file · type`); the app shows them as slots of one tab, the CLI's `--type` picks one.
- **Time:** `source = "rate"` (evenly spaced), `"field"` (a time field in ns, µs, ms or s; an integer, or a float
  rounded to the ns), `"counter"` (a tick counter at `clock_hz` that wraps at `wraps_at`, 2 to the field's bits by
  default) or `"index"` (no time: the record number). `channel = false` keeps the time field off the channel list.
- **Also:** `sequence` (a counter field; a jump is records lost on a live link), `events` (fields whose changes become
  events), `companion` (a file its payload plugins read: [Companion files and settings](#companion-files-and-settings)).

### Worked example: `bench-packets.toml`

`bench.pkt` is a stream of packets: sync `A5 5A`, a `u16` length of the stored payload, a `u8` type, a flags byte and
two reserved bytes, then a gzip-compressed payload, then a CRC-16 over header and payload. Type 1 (`imu`) carries four
10-byte records timed by a 16-bit, 1 kHz tick counter; type 2 (`env`) one record a second timed by a millisecond field.
The logger power-cycles at 90 s and every clock starts again from zero.

```toml
schema = 1
name = "Bench packets"
files = ["*.pkt"]
endian = "little"

[packets]
sync = "A55A"
header_size = 8
length = { offset = 2, type = "u16" }       # counts the payload as stored (compressed), the default
id = { offset = 4, type = "u8" }
checksum = "crc16-ccitt"
compression = "gzip"

[[packet_types]]
id = 1
name = "imu"
record_size = 10
time = { source = "counter", field = "ticks", clock_hz = 1000.0, channel = false }
fields = [
  { name = "ticks", type = "u16", offset = 8 },
  { name = "accel_x", type = "i16", offset = 10, scale = 0.001, unit = "g", category = "IMU" },
  # accel_y, accel_z the same at 12 and 14
  { name = "mode", type = "u16", offset = 16, bits = { shift = 0, width = 4 } },
  { name = "fault", type = "u16", offset = 16, bits = { shift = 15, width = 1 } },
]

[[packet_types]]
id = 2
name = "env"
record_size = 8
time = { source = "field", field = "t_ms", unit = "ms", channel = false }
fields = [
  { name = "t_ms", type = "u32", offset = 8 },
  { name = "temp", type = "i16", offset = 12, scale = 0.1, unit = "°C" },
  { name = "pressure", type = "u16", offset = 14, scale = 0.1, unit = "hPa" },
]
```

Two things trip people up. **Offsets in a packet count from the packet's start**, header included: `accel_x` is byte 2
of the record and byte 10 of the packet. And the time field must be listed under `fields` even with `channel = false`.

Check it with the CLI before opening the app (the full file is
[`examples/decoders/descriptor/bench-packets.toml`](../../examples/decoders/descriptor/bench-packets.toml)):

```text
$ tlmbench info /tmp/samples/bench.pkt --descriptor examples/decoders/descriptor/bench-packets.toml
/tmp/samples/bench.pkt · imu
  Format    Bench packets
  Time      column "ticks", +0 s → +00:02:59.99 (00:02:59.99)
  Samples   18,000
  Channels  5
    accel_x  i16  g
    ...
  Note      Time goes backwards in 1 record (first at record 9001: it says 65.536 s, after 89.99 s). The time starts
            again there, as after a restart: from each such record on, the records follow the ones before, keeping
            their own spacing, until the file's own time passes them again. The file isn't reordered.
  Note      36 packets are of a type the descriptor doesn't name, and left out.

/tmp/samples/bench.pkt · env
  Time      column "t_ms", +0 s → +00:02:59 (00:02:59)
  Samples   180
  Note      Time goes backwards in 1 record (first at record 91: it says 0 s, after 89 s). ...
```

The first note is the power cycle. A descriptor has no idea of a reboot: the counter's drop at 90 s is smaller than half
its range, so it is time going backwards, not a wrap. The reader places the records after it one interval after the
last time before, so the second boot follows the first and the three minutes read as three minutes; but the note stays,
because the file's own clock did go back, and the descriptor can't say why. The second note is the bursts, type 3,
which this descriptor doesn't describe. When a format's clock resets, a descriptor shows it honestly and that's all;
tiers 2 and 3 know a reboot when they see one.

## Tier 2: a payload plugin

A payload plugin decodes the part a descriptor can't, and nothing else: the descriptor still finds the packets, checks
their checksums and decompresses them, and the plugin gets bytes and returns values. It is found by name: the
descriptor says `plugin = "name"` (the name the plugin's `describe` gives), either on a `[[packet_types]]` (the plugin
decodes that type's payloads into rows) or on a field (the plugin turns that field's `size` bytes into one value per
record). `params` on either is handed to the plugin as JSON text, `{}` when there is none.

The host calls, for each file:

1. `packet-schema(type-name, params)` once: the channels it makes and whether rows are timed.
2. `decode-packets(type-name, params, packets)` over and over, with batches of packets in file order. Each packet is
   its header as stored and its payload after checksum and decompression. Any number of rows per packet is fine,
   none included.
3. Or, for a field, `decode-field(field, params, dtype, size, count, data)`: `count` runs of `size` bytes in, `count`
   little-endian values of `dtype` out.

One instance decodes one file, so a plugin may keep state from one batch to the next, and `packet-schema` is where to
reset it. Columns are little-endian arrays, one per channel in the schema's order, `rows` values each; times are
nanoseconds. A time that goes backwards is flagged and placed after the rows before, as in tier 1.

### Worked example: vibration bursts

`bench.pkt` has a third packet type: a vibration burst, a `u64` start time in µs, a `u32` rate, a `u16` count, two
reserved bytes, then that many `i16` samples. One packet is 256 rows at 10 kHz under one timestamp, which no descriptor
can say. [`examples/decoders/payload-burst/`](../../examples/decoders/payload-burst) decodes it, and the descriptor
gains one type:

```toml
[[packet_types]]
id = 3
name = "burst"
plugin = "burst"
params = { scale = 0.001 }
```

The heart of the plugin (the rest is the template's shape):

```rust
fn decode_packets(_type_name: String, params: String, packets: Vec<Packet>) -> Result<Rows, String> {
    let scale = param(&params, "scale").unwrap_or(0.001);
    let mut out = (Vec::new(), Vec::new(), Vec::new());
    for p in &packets {
        decode_burst(&p.payload, scale, &mut out)?;   // a burst's rows: t0 + m / rate, sample × scale
    }
    let (time, vibration, reboots) = out;
    Ok(Rows { rows: time.len() as u32, time, columns: vec![vibration, reboots] })
}
```

It also handles the power cycle, which the descriptor couldn't: when a burst's start time is at or before the last row
it gave, the logger rebooted, so it adds an offset that carries the timeline on one sample after the last row, and
counts the reboots in a channel. That state lives in `thread_local!` cells between calls, and `packet-schema` clears
it for each new file.

```sh
cd examples/decoders/payload-burst
cargo test                                          # the format code, natively
cargo build --release --target wasm32-wasip2
```

```text
$ tlmbench plugins --check target/wasm32-wasip2/release/burst_payload.wasm /tmp/samples/bench.pkt \
    --descriptor ../descriptor/bench-packets-burst.toml
burst 0.1.0 (payload), .../burst_payload.wasm
  bench.pkt's vibration bursts: one start time, many samples
  decoded in 0.01 s (cached: a second run is instant)
  imu: 18000 samples
  ...
  burst: 9216 samples
    channel vibration            f32  g
    channel reboots              u8
    time 0 .. 170051100000 ns
    note: Decoded by the plugin "burst" 0.1.0
```

36 bursts of 256 samples, and no backwards note on `burst`. The bursts now run on past 155 s while `imu` and `env`
are still held: the plugin can only fix its own type's clock. When every type in a file needs the same judgement,
that is a sign the format wants tier 3.

## Tier 3: a decoder plugin

A decoder plugin reads the whole file. It gets no files (but the ones it
[asks for](#companion-files-and-settings)), network or clock, only `source.len()` and
`source.read(offset, len)` (at most 256 MB a call; fewer bytes at the end of the file), and it answers four calls:

1. `describe()`: its name, version, description and the file name patterns it decodes. Files matching a pattern come
   to it whether or not `sniff` agrees.
2. `sniff(head, name)`: true if it decodes a file with these first bytes (up to 4 KB) and this name. Keep it cheap
   and strict: the first plugin that claims a file gets it, and a descriptor whose `files` match comes first.
3. `start()`: read what it needs from the file's start and return the schema (channels with name, unit and type;
   `timed`). Called once per file. (It's not called `open`: that would clash with the C library's symbol.)
4. `next(max-rows)`: the next chunk of at most `max-rows` rows (the host asks for 65,536), or none at the end. The
   plugin keeps its own position.

The host checks every chunk: one column per channel, `rows` values of the channel's type each, `rows` times when timed
(nanoseconds), and no more rows than asked. A chunk that breaks a rule is an error that names the rule; a time that
goes backwards is flagged and placed after the rows before. Channel names must be unique and not empty. An error string from `start` or
`next` reaches the person as it is, after the plugin's name, so make it say what and where ("the block at byte 4120
holds 96 bytes for 8 records").

Each call has 30 s of CPU and the instance 1 GB of memory; past either, the call fails with a message that says which.
A panic fails the call the same way and doesn't crash the app. Standard output goes nowhere, the clock always reads
zero and random numbers are seeded, so a plugin's result depends on the file (and what it asked for) alone: debug with `cargo test` and with
error strings.

Build for `world growing-decoder` (which adds `follows-growth() -> true`) and the plugin can also decode a live stream
recorded as it arrives: after `next` returns none, the host calls `next` again once the file has grown. So read
`source.len()` on every `next`, take whole records only, and leave a record cut short at the end for later. `start`
may run before the header is all there: return an error and the host tries again as more arrives. A plugin built for
`world decoder` alone still works on a live stream, by being opened again on the whole file at most once a second.

### Worked example: the BLOG logger format

`bench.blog` is the kind of file the descriptor can't touch. A 16-byte header (`BLOG`, version, record size, the
logger's nominal period), then blocks: an 8-byte block header (kind 1 stored or 2 zlib, a record count, a body length)
and the body. Some blocks are compressed and some aren't, record by record the layout is fixed-width, and the clock
needs judgement:

- some records carry no timestamp (flag bit 0),
- the `u32` microsecond counter wraps at 30 s,
- the logger power-cycles at 100 s (a `boot` number counts up, the counter starts again).

[`examples/decoders/decoder-blog/`](../../examples/decoders/decoder-blog) decodes it in about 200 lines, with
[`miniz_oxide`](https://crates.io/crates/miniz_oxide) for zlib (pure Rust, so it builds for `wasm32-wasip2` with no C
toolchain). The parts worth reading:

**`next` reads the length each time and decodes whole blocks only**, so the same code reads a finished file and
follows a growing one:

```rust
fn next(max_rows: u32) -> Result<Option<Chunk>, String> {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let st = s.as_mut().ok_or("start was not called")?;
        fill(source::read, source::len(), max_rows as usize, st)?;   // whole blocks until max_rows are waiting
        let n = st.rows.len().min(max_rows as usize);
        Ok((n > 0).then(|| st.rows.take(n)))
    })
}
```

A block decodes into more rows than one chunk may hold, so decoded rows wait in the state until the next call. `fill`
takes a closure over the bytes rather than calling `source` itself, which is what lets `cargo test` drive it natively
with a file that grows between calls.

**The clock is the plugin's decision**, made once in `Clock::time`:

```rust
fn time(&mut self, boot: u16, t_us: Option<u32>) -> i64 {
    let t = match t_us {
        // no timestamp: one period after the row before
        None => self.last_ns.map_or(0, |l| l + self.period_ns),
        Some(raw) => {
            if self.boot.is_some_and(|b| b != boot) {
                // a reboot: carry the timeline on one period after the last row
                let at = self.last_ns.map_or(0, |l| l + self.period_ns);
                self.offset_ns = at - raw as i64 * 1000;
                self.wraps = 0;
            } else if self.last_raw.is_some_and(|l| l > raw && l - raw > u32::MAX / 2) {
                self.wraps += 1;                               // the counter wrapped
            }
            self.boot = Some(boot);
            self.last_raw = Some(raw);
            self.offset_ns + ((self.wraps << 32) + raw as i64) * 1000
        }
    };
    self.last_ns = Some(t);
    t
}
```

It also says what it did: `time_filled` is 1 on each row whose time it made up, and `boot` shows where each power cycle
starts, so a person can see both on a chart and a check can count them.

```text
$ tlmbench plugins --check target/wasm32-wasip2/release/blog_decoder.wasm /tmp/samples/bench.blog
blog 0.1.0 (decoder), .../blog_decoder.wasm
  The guide's BLOG logger format: blocks of records, some zlib-compressed
  claims this file: by name yes, by sniff yes
  decoded 18000 samples in 0.00 s (cached: a second run is instant)
  channel volts                f32  V
  channel temp                 f32  °C
  channel status               u16
  channel boot                 u16
  channel time_filled          u8
  time 4264967296000 .. 4444957296000 ns (Column { name: "time" })

$ tlmbench info /tmp/samples/bench.blog --plugins target/wasm32-wasip2/release
  Format    blog (plugin)
  Time      column "time", +01:11:04.967 → +01:14:04.957 (00:02:59.99)
  Samples   18,000
```

18,000 records in 179.99 s at 100 Hz: one unbroken timeline through the wrap, the reboot and the missing timestamps,
and no backwards note. (The timeline starts at 71 minutes because that's what the logger's counter said; a plugin may
leave a clock as the device kept it, or shift it, and should say which in its description.)

## Tier 4: a native decoder

The same four calls as tier 3, through a C interface,
[`crates/plugin/include/tlmbench_plugin.h`](../../crates/plugin/include/tlmbench_plugin.h) (ABI 1): `tlm_abi`,
`tlm_describe`, `tlm_sniff`, `tlm_open`, `tlm_next`, `tlm_close`, and optionally `tlm_follows_growth`. Write it in
anything that exports C functions. The differences from WASM:

- **It runs in the app with the user's rights.** No CPU or memory limits, and a crash takes the app down with it. So a
  native plugin loads only from your own plugins folder (never a shared folder's `.tlmbench/plugins/`), and only after
  you turn it on: in Settings, with the CLI's `--native-plugin FILE`, or Python's `native_plugins=[FILE]`. It never runs
  in browser-only mode.
- **`tlm_open` gets a path and reads the file itself.** Read the file's length again in `tlm_next` if you follow growth.
- **Pointers you return stay valid until the next call on that session**, or `tlm_close`. Strings are UTF-8 and not
  NUL-terminated (a pointer and a length). `tlm_next` returns 1 for a chunk, 0 at the end (for now, when following
  growth) and below 0 for an error, with `error` set.
- **Never let a panic or a C++ exception cross the boundary.** Catch it and return an error.
- `tlm_describe`'s `files` is one string of patterns separated by `;`.

### Worked example: DEMO in C

[`examples/decoders/native-demo/demo_native.c`](../../examples/decoders/native-demo/demo_native.c) reads the decoder
template's made-up DEMO format (`DEMO`, a `u32` record count, then `u64 µs`, `f32`, `i16` records), so it reads side by
side with [`plugins/template-decoder`](../../plugins/template-decoder). It keeps a chunk's arrays in the session, which
is what keeps the pointers valid until the next call:

```c
typedef struct {
    FILE *file;
    uint64_t declared, next_row;
    int64_t time[CHUNK];       /* this chunk's buffers: valid until the next call, as the header asks */
    float volts[CHUNK];
    int16_t status[CHUNK];
    const void *columns[2];
    char error[128];
} session;
```

and reads the file's length on every `tlm_next`, trusting it over the header's count, so a file cut short opens with
its whole records and a growing one is followed. It seeks with 64-bit offsets (`_fseeki64` on Windows, where `long`
is 32 bits).

```sh
cd examples/decoders/native-demo
mkdir -p DIR   # your plugins folder: --native-plugin names a file in it
cc -shared -fPIC -O2 -I ../../../crates/plugin/include -o DIR/libdemo_native.so demo_native.c   # .dylib on macOS, cl /LD on Windows
```

```text
$ tlmbench plugins --plugins DIR --native-plugin libdemo_native.so
libdemo_native.so        0.1.0    native  decoder    loaded

$ tlmbench info /tmp/samples/bench.demo --plugins DIR --native-plugin libdemo_native.so
/tmp/samples/bench.demo
  Format    demo-native (plugin)
  Time      column "time", +0 s → +0.999 s (0.999 s)
  Samples   1,000
  Channels  2
    volts   f32  V
    status  i16
```

`tlmbench plugins --check` loads WASM only; check a native plugin with `info` as above. A Rust native plugin looks like
[`plugins/test-native`](../../plugins/test-native).

## Companion files and settings

Some formats aren't described by their code or their own bytes but by a file beside them: a message definition, a
calibration table, a channel map. A plugin runs in a sandbox with no files, so it **asks** for what it needs and the
app lends it, read-only, for one recording at a time. It can ask for fields in **Settings › Plugins** the same way.

There are two ways in:

- **A descriptor names the file** for its payload plugins: `companion = "bench.msgdef"`, or a pattern (`"*.msgdef"`)
  when its name changes. Use this when the file belongs to the format the descriptor describes. The plugin reads it as
  the file `companion`, and needs nothing but `world payload`.
- **The plugin asks** by exporting `needs`: build for `world asking-decoder` (tier 3) or `world asking-payload`
  (tier 2). It lists the files it wants and the settings it wants a person to choose.

```rust
fn needs() -> Needs {
    Needs {
        files: vec![FileNeed {
            id: "companion".into(),            // what files::find and files::read call it
            name: "*.msgdef".into(),           // its name or pattern in a folder; empty: only ever chosen in Settings
            label: "Message definition".into(),
            required: true,                    // false: the recording opens without it too
        }],
        settings: vec![Setting {
            key: "hold".into(),
            label: "Hold values between messages".into(),
            help: Some("Off: a channel has a value only where its own message came.".into()),
            kind: SettingKind::Toggle,         // or Text, Number, Choice(list)
            default: "true".into(),
            personal: false,                   // true: a name, a path, a taste of each person's: never shared with a folder
        }],
    }
}
```

In `start` or `packet-schema`, the plugin reads them: `files::find(id)` gives the file's name and length,
`files::read(id, offset, len)` its bytes, `settings::get(key)` the value (always text; a toggle is `true` or `false`).
Parse the file once there and keep what came of it: every later call uses the same instance.
Keep what you need of it, not the whole file: each field that names your plugin has an instance of its own, with its own
copy. `sniff` is lent nothing.

**Where a file is looked for**, the first that has it:

1. the recording's folder,
2. the folder of the descriptor that names it,
3. the open folder's `.tlmbench/decoders/`,
4. the file chosen for the plugin in **Settings › Plugins**,
5. your own `decoders/`, beside the descriptors you saved.

So a file that travels with the data wins over the one you chose, and the one you chose serves every folder that
brings none. When none has it, a required file stops the open with an error that says where it looked; an optional one
is just not there.

**When it changes, the recording is decoded again** the next time it opens. The decode is cached under the contents of
every file lent and every setting's value, so an edited definition or another gain gets its own decode, and going back
to the first finds the first still cached. Copying or touching a file changes nothing. The file's notes in the app and
`tlmbench info` name what it was read with: `Read with bench.msgdef (5.6 MB, content 312cf4d3)`.

**The rules** (they hold for a shared folder's plugins and descriptors, which may come from anyone):

- A name is a plain file name, never a path: `/`, `\`, `:` and a leading dot are refused.
- A link that leads out of its folder isn't followed, except in your own folder or for the file you chose yourself.
- One file per name. A pattern that two files in a folder match is an error that names both.
- At most 64 MB each, read once for a recording however many fields and packet types use it. The plugin gets bytes and a name, never where the file is.
- Settings and chosen files are kept in `settings.toml` in your plugins folder. A folder's shared plugin has choices of
  its own, never the ones you made for yours, and a `settings.toml` that a folder brings is ignored.

**Sharing the settings with a folder.** In Settings › Plugins or **Share…**, a person can write a plugin's settings to the
folder's `.tlmbench/plugin-settings/<plugin>.toml`:

```toml
schema = 1
plugin = "messages"

[settings]
hold = "false"
```

- The folder's value wins over the person's own while a recording in that folder opens, until they pick **Use mine
  instead** for that plugin and folder. It is a value like any other in the cache key: the same value is the same
  decode, whoever set it, and a changed one decodes again at the next open.
- Only values are shared, never a chosen file or where it is. Mark a setting `personal: true` when each person has their
  own (an operator's name, a path, a colour they like): Share leaves it out and a folder's value for it is ignored.
- Settings aren't for secrets. They are kept as plain text in `settings.toml` and shown in Settings and by
  `tlmbench plugins --check`, so don't ask for a password or a key.
- A value is checked against the kind you declared before your plugin sees it. One that doesn't fit stops the open and
  names the file; a key you don't declare is left out, and the recording's notes say so.
- No trust question is asked, as values run nothing. They reach the plugin of that name, yours or the folder's.
- Without a file for it, the plugin gets the person's settings as before, so a read-only folder needs nothing.

**In the other places a file opens:** a live recording keeps a copy of the companion files it was decoded with, so it
reopens the same way later, and the settings a folder shared go with it. The CLI and Python use the same
`settings.toml` (or the one in the `--plugins` folder) and read what the folder shares. A browser tab finds the files and
the shared settings in the folder it opened, or keeps the ones you choose in its Settings; it can't share.

A value that is part of the format (which messages to show, a sensor's address) can go in the descriptor's `params`
instead, which always goes with the folder. Native plugins read files themselves and have no `needs`; the app
doesn't know which files those are, so it doesn't decode again when one changes. Alignment plugins can't ask either.

### Worked example: messages described by a 5.6 MB definition

`bench.msg` is a minute of messages, some split across packets, and `bench.msgdef` names 5,000 kinds of them in 5.6 MB of
text. [`examples/decoders/payload-messages/`](../../examples/decoders/payload-messages) puts the pieces back together
and reads each message as the definition says; the descriptor frames the packets, names the file, and says which
messages to show:

```toml
companion = "*.msgdef"

[[packet_types]]
id = 1
name = "messages"
plugin = "messages"
params = { show = "ENGINE,GPS" }
```

```text
$ tlmbench plugins --check target/wasm32-wasip2/release/payload_messages.wasm /tmp/samples/bench.msg \
    --descriptor ../descriptor/bench-messages.toml
messages 0.1.0 (payload), .../payload_messages.wasm
  Messages in pieces, read as a definition file says
  file companion            *.msgdef         from the recording's folder
  setting hold              "true" (default)  Hold values between messages
  decoded in 0.05 s (cached: a second run is instant)
  messages: 6600 samples
    channel ENGINE.rpm           f64  rpm
    channel ENGINE.oil_temp      f64  degC
    channel GPS.altitude         f64  m
    channel GPS.satellites       f64
    time 0 .. 59990000000 ns
    note: Decoded by the plugin "messages" 0.1.0
    note: Read with bench.msgdef (5.6 MB, content 312cf4d3)
```

A big definition costs little when the plugin reads it once. A 20-minute recording in this format (9 MB, 132,000 rows)
first opened with `tlmbench info` on a 4-core Linux machine (Dec 24, median of 5, 0.27 s of each is starting and
compiling the plugins):

| The definition | First open | Opened again |
| --- | --- | --- |
| 5.6 MB, lent as a companion file | 0.46 s | 0.24 s |
| cut down to the two messages shown (163 bytes) | 0.44 s | 0.22 s |
| 5.6 MB of text in the descriptor's `params` | 0.57 s | 0.27 s |

`params` are handed over with every batch of packets, so that way costs more the longer the recording is.

## Time: what each tier does with an awkward clock

| The file has | Tier 1 (descriptor) | Tiers 2 to 4 (code) |
| --- | --- | --- |
| No time at all | `source = "index"` (the record number) or `"rate"` | `timed: false` (rows numbered), or make times from a rate |
| A counter that wraps | `source = "counter"` with `wraps_at`: a drop of more than half the range is a wrap | count the wraps yourself, as BLOG does |
| A record with no timestamp | no way to say so: whatever the field holds is its time | fill it (BLOG: the time before plus one period) and say so in a channel |
| A value that's missing | none: a field always has a value | `NaN` in an `f32` or `f64` column is a missing sample everywhere (charts, stats, checks) |
| A reset (reboot, power cycle) | held: the records after it take the latest time until the clock passes it again, with a note | carry the timeline on, as the burst and BLOG examples do, or start from the new clock and let the host hold it |
| Time going backwards a little | held and noted | the same, unless you fix it first |

The host never reorders rows and never drops them for their time: what it does with a backward step is always the
same (each such row takes the latest time before it, and the file's note counts them). A row's time can't be
"missing" in a chunk: times are plain `s64` nanoseconds, so a plugin has to decide what a record with no timestamp
means.

A live socket source is the one place the host itself acts on a reset: when its time goes back by more than a second
it starts the next part of the recording (see the manual's [Live](../manual/10-live.md) chapter).

## Testing and debugging

- **`cargo test`** in a WASM plugin runs its format code natively. The host's imports are stubs off WASM, so test the
  functions that take bytes, or pass them a closure that reads bytes, as `decoder-blog` does. The templates and
  examples show the shape.
- **`tlmbench plugins --check PLUGIN.wasm FILE`** runs the built component in the app's sandbox, with its limits, and
  prints what it decoded (for a payload plugin, add `--descriptor`). Then `tlmbench info`, `tlmbench query stats` and
  `tlmbench query rows` on the same file show the values.
- **Bump the version, or use a fresh cache, when you change a plugin.** A plugin's decode is cached under the file's
  fingerprint, the plugin's name and its version, not the plugin's bytes: rebuild with the same version and `--check`,
  `info` and the app all show the old decode. `--cache /tmp/scratch` (or `TLMBENCH_CACHE`) during development avoids it.
  A descriptor's text is part of its key, and so are its companion files and the plugin's settings, so editing one of
  those needs nothing.
- **`--check` prints the time range but not a decoder's notes**; `tlmbench info` shows them (a backwards-time note
  among them).
- In the app, the plugins folder reloads when a file in it changes (**Settings › Plugins** shows what loaded, and why
  the rest didn't), and `tlmbench plugins` lists the same.

## Shipping it

- **Yourself:** the `.wasm` (or the shared library) in your plugins folder. **Settings › Plugins › Open folder**, or
  `tlmbench plugins`, shows where it is.
- **With a folder of recordings:** a `.wasm` in the folder's `.tlmbench/plugins/` and the descriptor, if any, in
  `.tlmbench/decoders/`, with any companion file beside it. Each person is asked to trust the folder's plugins before they load; native plugins are never
  read from there.
- **The CLI and Python:** `--plugins DIR` and `plugins=`, plus the `plugins/` of each `--config` folder; Python's
  `tlmbench.plugins()` returns what `tlmbench plugins --json` prints.
- **In a browser tab:** decoders and payload plugins run in browser-only mode, in a Worker of their own.

A plugin can live in its own repository: it needs only a copy of the WIT file (or, for a native one, the header).
Start from a template (`cargo generate --path /path/to/tlmbench/plugins`), as [Plugins](plugins.md) says; the examples
here are for reading, and are under MIT No Attribution like the templates.
