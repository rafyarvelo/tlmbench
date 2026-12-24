#!/usr/bin/env bash
# The decoder plugin guide's worked examples (examples/decoders/, docs/developers/decoder-plugins.md) still build, pass
# their own tests and decode their sample files through the CLI, so the guide can't drift from the code.
# Usage: ci/decoder_examples.sh [path of tlmbench]   (default: target/debug/tlmbench; `just decoder-examples` builds it)
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD"
cli="$(cd "$(dirname "${1:-target/debug/tlmbench}")" && pwd)/$(basename "${1:-target/debug/tlmbench}")"
ex="$root/examples/decoders"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
samples="$tmp/samples"
trap 'echo "decoder-examples: failed at line $LINENO" >&2' ERR

python3 "$ex/make_samples.py" "$samples"

# Tier 1, a descriptor
"$cli" info "$samples/bench.pkt" --descriptor "$ex/descriptor/bench-packets.toml"

# Tier 2, a payload plugin with its descriptor
(cd "$ex/payload-burst" && cargo test --locked -q && cargo build --locked -q --release --target wasm32-wasip2)
"$cli" plugins --check "$ex/payload-burst/target/wasm32-wasip2/release/burst_payload.wasm" "$samples/bench.pkt" \
  --descriptor "$ex/descriptor/bench-packets-burst.toml"

# Tier 2 with a companion file: the definition is found beside the recording by the descriptor's pattern, and without it
# the recording doesn't open
(cd "$ex/payload-messages" && cargo test --locked -q && cargo build --locked -q --release --target wasm32-wasip2)
"$cli" plugins --check "$ex/payload-messages/target/wasm32-wasip2/release/payload_messages.wasm" "$samples/bench.msg" \
  --descriptor "$ex/descriptor/bench-messages.toml" | tee "$tmp/messages.txt"
grep -q 'Read with bench.msgdef' "$tmp/messages.txt"
mkdir -p "$tmp/alone"
cp "$samples/bench.msg" "$tmp/alone/"
if "$cli" info "$tmp/alone/bench.msg" --descriptor "$ex/descriptor/bench-messages.toml" \
  --plugins "$ex/payload-messages/target/wasm32-wasip2/release" > "$tmp/alone.txt" 2>&1; then
  echo "decoder-examples: bench.msg opened without its definition" >&2; exit 1
fi
grep -q 'msgdef' "$tmp/alone.txt"

# Tier 3, a decoder plugin
(cd "$ex/decoder-blog" && cargo test --locked -q && cargo build --locked -q --release --target wasm32-wasip2)
"$cli" plugins --check "$ex/decoder-blog/target/wasm32-wasip2/release/blog_decoder.wasm" "$samples/bench.blog"
"$cli" info "$samples/bench.blog" --plugins "$ex/decoder-blog/target/wasm32-wasip2/release"

# Tier 4, a native decoder in C, built into a plugins folder of its own (--native-plugin names a file in it)
mkdir -p "$tmp/plugins"
case "$(uname -s)" in
  Darwin) lib=libdemo_native.dylib; cc -shared -O2 -I "$root/crates/plugin/include" -o "$tmp/plugins/$lib" "$ex/native-demo/demo_native.c" ;;
  Linux) lib=libdemo_native.so; cc -shared -fPIC -O2 -I "$root/crates/plugin/include" -o "$tmp/plugins/$lib" "$ex/native-demo/demo_native.c" ;;
  *) echo "decoder-examples: the native example is checked on Linux and macOS only"; exit 0 ;;
esac
"$cli" plugins --plugins "$tmp/plugins" --native-plugin "$lib" | tee "$tmp/plugins.txt"
grep -q 'loaded' "$tmp/plugins.txt"
"$cli" info "$samples/bench.demo" --plugins "$tmp/plugins" --native-plugin "$lib" | tee "$tmp/info.txt"
grep -q 'demo-native (plugin)' "$tmp/info.txt"
echo "decoder-examples: every tier built, tested and decoded its sample"
