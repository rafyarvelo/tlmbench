# Decoder examples

The worked examples of the [decoder plugin guide](../../docs/developers/decoder-plugins.md), one per tier. Each
decodes a sample file that `make_samples.py` writes (standard-library Python, the same bytes every time):

```sh
python3 examples/decoders/make_samples.py /tmp/samples     # bench.pkt, bench.blog, bench.demo, bench.msg, bench.msgdef
```

| Folder | Tier | Decodes |
| --- | --- | --- |
| `descriptor/bench-packets.toml` | 1, a descriptor | `bench.pkt`'s `imu` and `env` packets: sync word, length, type, CRC-16, gzip payloads |
| `descriptor/bench-packets-burst.toml` | 2, the same plus a payload plugin | adds the `burst` packets, decoded by `payload-burst/` |
| `payload-burst/` | 2, a payload plugin (WASM) | one burst payload (a start time and 256 samples) into 256 rows; carries the timeline on after a reboot |
| `descriptor/bench-messages.toml`, `payload-messages/` | 2, a payload plugin (WASM) with a companion file and a setting | `bench.msg`: messages split across packets, described by `bench.msgdef` (5.6 MB of text the plugin asks for) |
| `decoder-blog/` | 3, a decoder plugin (WASM) | `bench.blog`: blocks of records, some zlib-compressed; missing timestamps, a counter wrap and a reboot |
| `native-demo/` | 4, a native decoder (C) | `bench.demo`, the decoder template's DEMO format |

The Rust examples are standalone crates outside the Cargo workspace, like the templates in `plugins/`. They read the
interface from `crates/plugin/wit/` in this repository, so they never hold a stale copy of it; a plugin in its own
repository copies the WIT file instead, as the templates do.

```sh
cd examples/decoders/decoder-blog
cargo test                                          # the format code, natively, against bytes made in the tests
cargo build --release --target wasm32-wasip2
tlmbench plugins --check target/wasm32-wasip2/release/blog_decoder.wasm /tmp/samples/bench.blog
```

The native example builds with any C compiler. Put the library in a plugins folder (`DIR` below): `tlmbench`'s
`--native-plugin` turns on a file of that folder by its name (`tlmbench info FILE --plugins DIR --native-plugin
libdemo_native.so`).

```sh
cd examples/decoders/native-demo
cc -shared -fPIC -O2 -I ../../../crates/plugin/include -o libdemo_native.so demo_native.c          # Linux
cc -shared -O2 -I ../../../crates/plugin/include -o libdemo_native.dylib demo_native.c             # macOS
cl /LD /O2 /I ..\..\..\crates\plugin\include demo_native.c /Fe:demo_native.dll                     # Windows (MSVC)
```

The examples are under MIT No Attribution (`LICENSE` in each plugin's folder), as the templates are: copy what you
like into your own plugin.
