# Plugins

Custom code runs as a plugin: a **WASM component** (sandboxed, the default choice) or a **native library** (trusted, for
speed). The app never runs Python or other programs. Three kinds of plugin use the WASM interface:

- a **decoder** turns a file format into channels (`world decoder`, or `world growing-decoder` to also follow a file
  still being written: see below),
- a **payload decoder** turns the payload bytes of a packet type, or the bytes of one field, into values; a descriptor
  names it with `plugin = "name"`, and the app frames the packets, checks their checksums and decompresses them first
  (`world payload`),
- an **alignment estimator** finds how one file's clock maps onto the primary's (`world estimator`).

A decoder or payload decoder that needs files besides the recording, or fields of its own in Settings, asks for them
(`world asking-decoder`, `world asking-payload`): see
[Companion files and settings](decoder-plugins.md#companion-files-and-settings).

`crates/plugin` (`tlmbench-plugin`) hosts them. The interface is the WIT package
[`crates/plugin/wit/tlmbench.wit`](../../crates/plugin/wit/tlmbench.wit) (`tlmbench:plugin`, six worlds) and, for
native decoders, [`crates/plugin/include/tlmbench_plugin.h`](../../crates/plugin/include/tlmbench_plugin.h) (C, ABI 1).
The WIT file is the reference: read it for the exact records and what each function must do.
[Writing a decoder](decoder-plugins.md) walks through choosing a tier and building each, with worked examples in
[`examples/decoders/`](../../examples/decoders).

## Start a plugin

`plugins/` holds standalone crates, each with its own `target/`, outside the Cargo workspace:

| Folder | What |
| --- | --- |
| `template-decoder/` | A decoder. Copy the folder, rename the crate, replace the format code. |
| `template-estimator/` | An alignment method. Same way. |
| `template-payload/` | A payload decoder. Check it with `tlmbench plugins --check my_payload.wasm FILE --descriptor DESCRIPTOR.toml`. |
| `test-hostile/`, `test-native/`, `test-asking/` | Used by the tests, not templates: a decoder that misbehaves (loops, over-allocates, reads files and the clock, returns a bad chunk) to check the sandbox, a native decoder written in Rust against the C header, and a decoder that asks for files and settings of every kind. |

Start with [cargo-generate](https://github.com/cargo-generate/cargo-generate) (it asks which template and the name of your
crate, `cargo binstall cargo-generate@0.26.0`), or copy a folder:

```sh
cargo generate --path /path/to/tlmbench/plugins --name my-format     # pick template-decoder, -estimator or -payload
cd my-format
cargo test                                         # the harness: your format code on this machine, against sample bytes
cargo build --release --target wasm32-wasip2
tlmbench plugins --check target/wasm32-wasip2/release/my_format.wasm some-file.bin   # as the app runs it
# the .wasm goes in the plugins folder (Settings › Plugins › Open folder); the app reloads it when it changes
```

Each template's `cargo test` is its harness: the code that turns bytes into values runs natively (the host's imports are
stubs off WASM, so test the functions that take bytes, as the templates do). `tlmbench plugins --check` then runs the built
component in the app's sandbox, with its limits, and says what it decoded. A plugin can live in its own repository: it
needs only the WIT package.

A plugin exports `start`, not `open`: a guest's export named `open` collides with the C library's symbol.

## Live streams: following a growing file

The Connect dialog can decode a serial, UDP or TCP stream with a decoder plugin instead of a descriptor (Dec 1). The
stream is recorded as received to `source-N.<ext>` (the extension defaults to the plugin's first `*.<ext>` pattern, and
must be one of its `*.<ext>` patterns if it has any, so the recording reopens through it), and the live view is decoded
from that file while it grows:

- A plugin built for **`growing-decoder`** (which is `decoder` plus `export follows-growth: func() -> bool` answering
  true) keeps one session. After `next` returns none, the host calls `next` again once the file has grown, and
  `source.len` is then the new length. So read `len` in `next`, not once in `start`, take whole records only, and leave
  a record cut short at the end for the next call. `start` may be called before the file holds a whole header: return
  an error and the host tries again as more arrives (it gives up once 1 MB has come). The decoder template does this.
- A plugin built for **`decoder`** is opened again on the whole file at most once a second, and only the rows it hadn't
  given before go on. It works, but the cost grows with the recording.

A native decoder says the same with the optional `tlm_follows_growth` (returning 1); then `tlm_next` returning 0 means
"nothing more for now", and it reads the file's length again on the next call (`test-native` does).

## What a plugin can do

| | WASM component | Native library |
| --- | --- | --- |
| Files, network, clock | none: a decoder reads the file only through `source` (byte ranges) and the files it asked for only through `files` (bytes and a name, never a path), an estimator gets only the series it asked for | everything the user can |
| CPU | a budget per call: 30 s for a decoder's chunk, 2 s for an estimator | none |
| Memory | a cap: 1 GB for a decoder, 256 MB for an estimator | none |
| Where it is read from | your plugins folder, the open folder's `.tlmbench/plugins/` once you trust it; the CLI's `--plugins DIR` and the `plugins/` of each `--config`; Python's `plugins=` (a folder or a list) and the `plugins/` of each folder in `config=` | your plugins folder only, and only after you turn each one on: in Settings, with the CLI's `--native-plugin FILE`, or Python's `native_plugins=[FILE]` |
| In browser-only mode | decoders and payload decoders run, in a Worker of their own (estimators don't: a tab has no alignment) | never |

Where the plugins folder is: `plugins/` in the app's data folder; `tlmbench plugins` and Settings › Plugins show the path. The CLI and Python load through the same function (`tlmbench_plugin::install_for_tools`), so they find, sandbox and list plugins alike; `tlmbench.plugins()` returns what `tlmbench plugins --json` prints.

## The C interface

A native decoder is a shared library (`.so`, `.dylib`, `.dll`) exporting `tlm_abi`, `tlm_describe`, `tlm_sniff`,
`tlm_open`, `tlm_next` and `tlm_close`, and optionally `tlm_follows_growth` (see the header's comments for the rules: UTF-8 strings that are not
NUL-terminated, pointers valid until the next call on the session, never let a panic or exception cross). It runs in the
app with the user's own rights. Use WASM unless you need native speed.

## Keeping the copies of the interface in step

Each WASM template keeps its own copy of the WIT file. `just plugin-template` builds the templates and fails if a copy
differs from the app's. The plugin tests (`cargo test -p tlmbench-plugin`, `-p tlmbench --test plugins` — these two build
other feature sets than the workspace run does, so on a small disk prefer `cargo nextest run --workspace`) build the crates
themselves with a nested `cargo build --release` for `wasm32-wasip2`, so the first run adds about a minute.
