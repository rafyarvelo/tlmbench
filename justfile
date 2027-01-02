# TelemetryBench tasks. The same recipes run on the Mac, in CI and in the CI image (ci/Dockerfile).
# Pinned tool versions: ci/versions.env. Recipes that need code not written yet say so and skip.

set dotenv-path := "ci/versions.env"
set dotenv-load
set shell := ["bash", "-euo", "pipefail", "-c"]

python := env("TLMBENCH_VENV", ".venv") / if os_family() == "windows" { "Scripts/python.exe" } else { "bin/python" }
# The data folder `ro-test` proves untouched, and whether it must be read-only (CI mounts it read-only)
ro_dir := env("TLMBENCH_RO_DIR", "prototype/tests/fold")
ro_required := env("TLMBENCH_RO_REQUIRED", "")
# Commands run against that folder (ci/ro_cli.sh; its cache goes to a temp folder); each phase adds what it brings
ro_commands := "--cmd 'ci/ro_cli.sh \"" + ro_dir + "\"'"
# Generated recordings (never in the repo; see docs/developers/gates.md, "Large test recordings")
data := env("TLMBENCH_DATA", home_directory() / "tlmbench-data")

default:
    @just --list --unsorted

# Builds the plugin templates for wasm32-wasip2 and checks each keeps the app's copy of the WIT file
plugin-template:
    for d in template-decoder template-estimator template-payload test-hostile; do \
      diff -q crates/plugin/wit/tlmbench.wit plugins/$d/wit/tlmbench.wit; \
      (cd plugins/$d && cargo build --release --target wasm32-wasip2); \
    done
    cd plugins/test-asking && cargo build --release --target wasm32-wasip2

# The viewer an HTML export ships, and browser-only mode: the core compiled to WASM (crates/web) and the UI built for each. The
# viewer is packed into app/viewer/viewer.pack for the CLI and the app to embed (run this before building them); browser-only
# mode is a static site in app/browser/dist.
viewer:
    cd crates/web && cargo build --release --target wasm32-unknown-unknown
    cd crates/web-parquet && cargo build --release --target wasm32-unknown-unknown
    cd app/ui && npx vite build --config vite.viewer.config.ts && npx vite build --config vite.single.config.ts && npx vite build --config vite.browser.config.ts

# The web copy for GitHub Pages in OUT: a landing page, the manual as HTML, browser-only mode and a sample export
# (docs/developers/releasing.md). The Pages workflow runs it; nothing here publishes.
pages out: viewer
    cd tools/manual && npm ci --no-audit --no-fund --silent
    cargo build --release --bin tlmbench
    python3 tools/pages.py "{{out}}"

# Browser-only mode as a static site in app/browser/dist (hosting: docs/manual/18-browser-only.md)
browser-site: viewer
    cp LICENSE-MIT LICENSE-APACHE THIRD_PARTY_LICENSES.md app/browser/dist/
    @echo "app/browser/dist is ready: serve it from any static host"

# The User Manual as one PDF (docs/manual/build/TelemetryBench-manual.pdf, bundled with the app): fails on a broken link
# or a missing image. `just manual --html` keeps the HTML page too.
manual *args:
    cd tools/manual && npm ci --no-audit --no-fund --silent
    node tools/manual/build.mjs {{args}}

# Every file that carries the version says the workspace's (`just versions --tag v1.0.0`). The release's version in one place (R4)
versions *args:
    python3 tools/check_versions.py {{args}}

# `just smoke /Applications/TelemetryBench.app/Contents/MacOS 1.0.0`: the folder holding tlmbench-app and tlmbench.
# The package smoke test (R4) against an installed app
smoke dir version:
    node tools/smoke.mjs --app "{{dir}}/tlmbench-app" --cli "{{dir}}/tlmbench" --version {{version}}

# The CLI beside the app, then the .app and .dmg in target/release/bundle, as the release builds them (unsigned here
# unless the signing variables are set). The macOS bundles, built as the release does
bundle-mac: viewer
    cargo build --release --locked -p tlmbench
    mkdir -p app/src-tauri/binaries && cp target/release/tlmbench "app/src-tauri/binaries/tlmbench-$(rustc -vV | sed -n 's/^host: //p')"
    cd app/src-tauri && cargo tauri build --bundles app,dmg --config tauri.release.conf.json

# Gate 5, the v1 release: a folder check, and an HTML export of a 2 h flight within the 250 MB budget that opens in
# under 2 s from a static host (needs `just viewer` before the build, and Playwright's Chromium)
gate5:
    #!/usr/bin/env bash
    set -euo pipefail
    just viewer
    cargo build -q --release -p tlmbench -p tlmbench-gen
    py="python3"; [ -x .venv/bin/python3 ] && py=".venv/bin/python3"
    $py ci/gate5.py --bin target/release

# Install the pinned toolchain, Playwright's Chromium and the Python venv
setup *steps:
    ci/setup.sh {{steps}}

# The app's web UI, built once (the app crate embeds it, so clippy and tests need it)
[private]
ui:
    [ -d app/ui/dist ] || (cd app/ui && npm run build)

# rustfmt, clippy (warnings are errors), the UI's type check, and THIRD_PARTY_LICENSES.md up to date
lint: ui
    if [ -f Cargo.toml ]; then cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings; \
    else echo "lint: no Cargo workspace yet, skipping"; fi
    cd app/ui && npm run -s typecheck
    python3 tools/third_party.py --check
    cargo build -q --bin tlmbench && python3 tools/reference.py --check --bin target/debug/tlmbench
    # the crates outside the workspace (their own targets): the viewer's core and the Parquet reader for WASM, and the Python extension
    cd crates/web && cargo fmt --check && cargo clippy --target wasm32-unknown-unknown -- -D warnings
    cd crates/web-parquet && cargo fmt --check && cargo clippy --target wasm32-unknown-unknown -- -D warnings
    cd python && cargo fmt --check && cargo clippy -- -D warnings

# Rust unit, property and doc tests, then the Python binding tests and the release scripts'
test: ui
    if [ -f Cargo.toml ]; then cargo nextest run --workspace --no-tests=pass && cargo test --workspace --doc; \
    else echo "test: no Cargo workspace yet, skipping Rust tests"; fi
    # the WASM crates' own tests, run natively (their own targets)
    cd crates/web && cargo test && cd ../web-parquet && cargo test
    if [ -d python ]; then VIRTUAL_ENV="$(dirname "$(dirname "{{python}}")")" "{{python}}" -m maturin develop -m python/Cargo.toml ${CI:+--jobs=2} \
      && { "{{python}}" -m pytest python || { echo "the extension as installed, and the disk (CI 46420952400: not a valid mach-o file once):"; ls -l python/tlmbench/; file python/tlmbench/_core* || true; df -h . || true; exit 1; }; } \
      && "{{python}}" tools/python_docs.py --check; else echo "test: no python/ yet, skipping binding tests"; fi
    # the release build's own scripts
    "{{python}}" -m pytest tools/tests

# The reference pages in docs/reference/ (CLI help, expression functions, settings keys, shortcuts, .tlmbench/ files) from the source; `just reference --check` fails when one is stale
reference *args:
    cargo build -q --bin tlmbench && python3 tools/reference.py --bin target/debug/tlmbench {{args}}

# The Python API reference (docs/python-api.md) from the module's docstrings; `just python-docs --check` fails when it is stale
python-docs *args:
    "{{python}}" tools/python_docs.py {{args}}

# Criterion benchmarks (run on the Mac: CI runners are too noisy for timing); extra args go to cargo bench
bench *args:
    if [ -f Cargo.toml ]; then cargo bench --workspace {{args}}; else echo "bench: no Cargo workspace yet, skipping"; fi

# Save the medians of the last `just bench` with the commit (bench/history.json)
bench-record:
    python3 ci/bench.py record

# Compare the last `just bench` with the last recorded run; fails if anything is over 10% slower
bench-compare:
    python3 ci/bench.py compare

# Run every benchmark once, untimed, so CI knows they still build and run
bench-smoke: ui
    if [ -f Cargo.toml ]; then cargo test --workspace --benches; else echo "bench-smoke: no Cargo workspace yet, skipping"; fi

# Check the prototype's script parses
proto-check:
    node ci/proto_check.mjs

# The prototype's Playwright suite (`just proto-test t_checks t_rules` runs some)
proto-test *tests: proto-check
    cd prototype/tests && ./run.sh {{tests}}

# The app's UI tests: the built UI in headless Chromium against a fake core (`just app-test t_view` runs some)
app-test *tests:
    cd app/ui && npm run -s build
    cd app/ui/tests && ./run.sh {{tests}}

# Test coverage of Rust or the UI, with a table per crate or source file (docs/developers/coverage.md): `just coverage rust`,
# `just coverage ui` (first `just viewer`, `just plugin-template`, `cargo build -p tlmbench`, `just app-build`, for its tests)
coverage part folder="target/coverage": ui
    ci/coverage.sh {{part}} "{{folder}}"

# Compare the app with the prototype scene by scene (menus, dialogs, hover states): app/ui/tests/out/parity/index.html.
# Reports only. Arguments: scene names, --dpr 2, --light
app-parity *args:
    cd app/ui && npm run -s build
    cd app/ui/tests && node parity/parity.mjs {{args}}

# Fuzz each target of every crates/*/fuzz for a few seconds (nightly)
fuzz-smoke secs="30":
    #!/usr/bin/env bash
    set -euo pipefail
    shopt -s nullglob
    # CI's Linux runner killed the fuzz build for memory (exit 137; again on 47822283727 and 47833296986: rustc on
    # tlmbench-decode, one codegen unit with AddressSanitizer, once it took in HDF5 and ndarray). There: one job and no
    # sanitizer (the decoders are safe Rust, where a panic is what a 30 s run finds); `just fuzz` keeps ASan
    san=""
    if [ -n "${CI:-}" ]; then export CARGO_BUILD_JOBS=1; san="--sanitizer=none"; fi
    dirs=(crates/*/fuzz)
    [ ${#dirs[@]} -gt 0 ] || { echo "fuzz-smoke: no fuzz targets yet, skipping"; exit 0; }
    for d in "${dirs[@]}"; do
      for t in $(cd "$d/.." && cargo +"$RUST_NIGHTLY" fuzz list); do
        mkdir -p "$d/corpus/$t" "$d/seeds/$t"   # seeds/<target>: committed starting inputs
        run="-max_total_time={{secs}} -timeout=60"
        # hdf5: only the inputs that are there. Made-up ones find flaws of the C library, which the app survives and which
        # aren't ours to print in a public log; `just fuzz decode hdf5` looks for more
        if [ "$t" = hdf5 ]; then run="-runs=0 -timeout=60"; fi
        (cd "$d/.." && cargo +"$RUST_NIGHTLY" fuzz run $san "$t" "fuzz/corpus/$t" "fuzz/seeds/$t" -- $run)
      done
    done

# Left out: RUSTSEC-2026-0724 (zbus 5, Linux only), until Tauri's plugins take zbus 6 (docs/developers/security.md)
# Security advisories (.github/workflows/advisories.yml runs it on every push and weekly): cargo audit on every lock file in the
# repository, the plugin templates that ship in the app and the example decoders included, and npm audit on the UI's shipped
# dependencies. A vulnerability fails; warnings are printed. The tools that build and test the UI fail it when critical
advisories:
    for lock in $(git ls-files '*Cargo.lock'); do echo "== $lock"; cargo audit --ignore RUSTSEC-2026-0724 -f "$lock" || exit 1; done
    cd app/ui && npm audit --omit=dev --package-lock-only
    for d in app/ui tools/manual prototype/tests; do echo "== $d"; (cd $d && npm audit --package-lock-only --audit-level=critical) || exit 1; done

# What Ubuntu's security notices say of an AppImage's list of libraries (a release's TelemetryBench-<version>-linux-appimage-sbom.cdx.json),
# read by Grype in its container: needs Docker. Reports only; the Advisories workflow runs it weekly on the latest release's
appimage-advisories list:
    #!/usr/bin/env bash
    set -euo pipefail
    # pinned here and not in ci/versions.env, whose every change builds the CI image again; by digest, since a tag can be moved
    grype=anchore/grype:v0.124.0@sha256:4a04a5aa499cf7b31034a7a64adc098d642ab35b76535db878503dfacf8e9a77
    tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
    cp "{{list}}" "$tmp/list.json"
    docker run --rm -v "$tmp/list.json:/list.json:ro" "$grype" -q sbom:/list.json -o json > "$tmp/found.json"
    python3 tools/appimage_scan.py "$tmp/list.json" "$tmp/found.json"

# Unused dependencies and files: cargo machete (a Rust crate's unused dependency), knip in app/ui (unused files, dependencies and
# imports; `npx` fetches it). Run before a release; not part of CI.
unused:
    cargo machete
    cd app/ui && npx --yes knip --include files,dependencies,unlisted,binaries

# Fuzz one target until stopped: just fuzz decode reference. For hdf5, clang builds the HDF5 C library so that the fuzzer
# sees its code too (Linux: `clang` and its sanitizer runtime, `libclang-rt-dev`)
fuzz crate target:
    mkdir -p crates/{{crate}}/fuzz/corpus/{{target}} crates/{{crate}}/fuzz/seeds/{{target}}
    cd crates/{{crate}} && {{ if target == "hdf5" { "CC=clang CXX=clang++ CFLAGS=-fsanitize=fuzzer-no-link " } else { "" } }}cargo +"$RUST_NIGHTLY" fuzz run {{target}} fuzz/corpus/{{target}} fuzz/seeds/{{target}}

# Prove nothing is written next to the data (see ci/ro_check.py)
ro-test:
    cargo build -q -p tlmbench
    python3 ci/ro_check.py "{{ro_dir}}" {{ if ro_required != "" { "--require-ro" } else { "" } }} {{ro_commands}}

# ro-test against a read-only disk image of the folder (macOS)
ro-test-mac:
    #!/usr/bin/env bash
    set -euo pipefail
    tmp="$(mktemp -d)"; img="$tmp/tlmbench-ro.dmg"; mnt="$tmp/mnt"; mkdir "$mnt"
    hdiutil create -quiet -srcfolder "{{ro_dir}}" -format UDRO "$img"   # UDRO: a read-only image
    hdiutil attach -quiet -readonly -nobrowse -mountpoint "$mnt" "$img"
    trap 'hdiutil detach -quiet "$mnt"; rm -rf "$tmp"' EXIT
    TLMBENCH_RO_DIR="$mnt" TLMBENCH_RO_REQUIRED=1 just ro-test

# Run the desktop app with hot reload (Mac: WKWebView, as shipped); extra args go to the app (a file to open)
app-dev *args:
    cd app/src-tauri && cargo tauri dev -- -- {{args}}

# Build the desktop app without bundling (CI builds it against WebKitGTK, WKWebView and WebView2)
app-build:
    cd app/src-tauri && cargo tauri build --debug --no-bundle

# The app's self-test in its real window, on this system's webview (D-test-05; app/ui/src/selftest.ts): the app from
# `just app-build` opens a generated recording, drives the interface with the real core, prints a JSON report and exits
# 0 when every check passed (tools/selftest.py). Linux without a display runs it under xvfb-run. Run it on a profile you
# don't mind: it puts the settings back, but a session may be saved.
app-selftest *app:
    python3 tools/selftest.py {{app}}

# Regenerate the app icons from icons/icon.svg (Mac: sips and iconutil): icon.png 1024 px, icon.ico, icon.icns
app-icons:
    #!/usr/bin/env bash
    set -euo pipefail
    d="$PWD/app/src-tauri/icons"; tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
    (cd prototype/tests && node ../../tools/icons/render.mjs "$d/icon.svg" "$d/icon.png" 1024)
    set="$tmp/icon.iconset"; mkdir "$set"
    for n in 16 32 128 256 512; do
      sips -z $n $n "$d/icon.png" --out "$set/icon_${n}x${n}.png" > /dev/null
      sips -z $((n * 2)) $((n * 2)) "$d/icon.png" --out "$set/icon_${n}x${n}@2x.png" > /dev/null
    done
    iconutil -c icns "$set" -o "$d/icon.icns"
    for n in 24 48 64; do sips -z $n $n "$d/icon.png" --out "$tmp/$n.png" > /dev/null; done
    python3 tools/icons/ico.py "$d/icon.ico" "$set/icon_16x16.png" "$tmp/24.png" "$set/icon_32x32.png" \
      "$tmp/48.png" "$tmp/64.png" "$set/icon_256x256.png"

# Screenshot the release app's window (Mac; needs Screen Recording for the editor): opens a file, waits, captures
app-shot file=(data / "gate/gate-100M.tlm") out="target/app-shot.png" wait="3":
    #!/usr/bin/env bash
    set -euo pipefail
    (cd app/src-tauri && cargo tauri build --no-bundle)
    mkdir -p target && swiftc -O tools/winid/winid.swift -o target/winid
    target/release/tlmbench-app "{{file}}" > /dev/null 2>&1 & pid=$!
    trap 'kill $pid 2> /dev/null || true' EXIT
    id=""; for _ in $(seq 40); do id=$(target/winid tlmbench-app | head -1 | cut -f1); [ -n "$id" ] && break; sleep 0.25; done
    [ -n "$id" ] || { echo "app window not found" >&2; exit 1; }
    sleep {{wait}}
    screencapture -x -o -l "$id" "{{out}}"
    echo "{{out}}"

# The Phase 1 gate: a 30 s scripted sweep in the release app over the gate recording (`just gen-gate` first)
gate file=(data / "gate/gate-100M.tlm"):
    cd app/src-tauri && cargo tauri build --no-bundle
    # caffeinate keeps the display awake: a sleeping display pauses animation frames and invalidates the run
    TLMBENCH_GATE="{{file}}" {{ if os() == "macos" { "caffeinate -d" } else { "" } }} target/release/tlmbench-app

# Builds the pyramid with the CLI into a fresh cache, evicts the file and the cache from memory and times a reopen in
# the release app (gated: first paint < 1 s; then a 30 s sweep of all 20 channels), then clears the cache and times
# a first-ever open (axes and progress, and the build; reported). Keep the window visible. keep=1 keeps the file.
# The Phase 2 gate over the 10 GB recording (`just gen-gate2` first; the file is deleted afterwards)
gate2 file=(data / "gate2/gate2-10G.tlm") keep="":
    #!/usr/bin/env bash
    set -euo pipefail
    [ -f "{{file}}" ] || { echo "no {{file}}: run just gen-gate2 first" >&2; exit 1; }
    (cd app/src-tauri && cargo tauri build --no-bundle)
    cargo build -q --release -p tlmbench
    cache="$(mktemp -d)"; trap 'rm -rf "$cache"' EXIT
    export TLMBENCH_CACHE="$cache"
    target/release/tlmbench cache build "{{file}}"
    python3 ci/evict.py "{{file}}" "$cache"
    status=0
    TLMBENCH_GATE2="{{file}}" TLMBENCH_GATE2_MODE=reopen {{ if os() == "macos" { "caffeinate -d" } else { "" } }} target/release/tlmbench-app || status=$?
    target/release/tlmbench cache clear > /dev/null
    python3 ci/evict.py "{{file}}"
    TLMBENCH_GATE2="{{file}}" TLMBENCH_GATE2_MODE=first {{ if os() == "macos" { "caffeinate -d" } else { "" } }} target/release/tlmbench-app || true
    [ -n "{{keep}}" ] || { rm -f "{{file}}"; echo "removed {{file}} (just gen-gate2 rebuilds it)"; }
    exit $status

# Gate 3 (4M samples/s, no drops): `core` streams 4 × 1 MHz and 32 × 125 kHz to the CLI's recorder for 60 s each
# (TCP gated, UDP and CSV tails reported) and checks every record; `app` streams the same to the release app, whose
# live tab follows each run (at most 1% of frames missed; keep the window visible), and checks the recording
gate3 target="core" seconds="60":
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build -q --release -p tlmbench -p tlmbench-gen
    case "{{target}}" in
      core) python3 ci/gate3.py --bin target/release --seconds {{seconds}} ;;
      app) (cd app/src-tauri && cargo tauri build --no-bundle) && python3 ci/gate3.py --bin target/release --app --seconds {{seconds}} ;;
      *) echo "gate3 {{target}}: core or app" >&2; exit 2 ;;
    esac

# Gate 4 (formats complete), the core's half: one recording in every format opens with the same counts, checksums and
# views, and `convert` from each reads back (matrix); a 10 GB zstd packet file reopens with its index cached and draws
# its whole view in under 1 s (packets; needs ~12 GB free, the file is deleted afterwards). `just gate4 matrix` is quick.
# `just gate4 app` also opens every format of the matrix in the release app (keep its window visible).
gate4 part="" gb="10":
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build -q --release -p tlmbench -p tlmbench-gen
    py="python3"; [ -x .venv/bin/python3 ] && py=".venv/bin/python3"
    case "{{part}}" in
      app) (cd app/src-tauri && cargo tauri build --no-bundle) && $py ci/gate4.py --bin target/release --only matrix --app target/release/tlmbench-app ;;
      "")  $py ci/gate4.py --bin target/release --packet-gb {{gb}} ;;
      *)   $py ci/gate4.py --bin target/release --packet-gb {{gb}} --only {{part}} ;;
    esac

# Step 5.1's budget: derived channels over 100M samples against the pyramid build (needs ~2.5 GB free; cleans up)
derived-bench:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build -q --release -p tlmbench -p tlmbench-gen
    py="python3"; [ -x .venv/bin/python3 ] && py=".venv/bin/python3"
    $py ci/derived_bench.py --bin target/release

# Checks the relative links (and anchors) in the Markdown files; `just linkcheck --external` also checks http(s) links
linkcheck *args:
    python3 ci/linkcheck.py {{args}}

# The release's own records agree with themselves: the ledger's rows and evidence (ci/ledger_check.py), the test plan's
# per-OS copies against the plan (tools/testplan.py --check) and one version in every manifest (tools/check_versions.py)
release-docs:
    python3 ci/ledger_check.py
    python3 tools/testplan.py --check
    python3 tools/check_versions.py

# The release test plan's guided runner for one system (mac, win or linux) in target/testplan/: open the page in a
# browser; it keeps results there until Save results file. `just testplan-apply mac FILE` writes them into the copy
testplan-runner os="mac":
    mkdir -p target/testplan && python3 tools/testplan.py --runner {{os}} target/testplan/runner-{{os}}.html

testplan-apply os file:
    python3 tools/testplan.py --apply {{os}} {{file}}

# The decoder plugin guide's examples build, pass their tests and decode their samples through the CLI
decoder-examples:
    cargo build -q --bin tlmbench
    ci/decoder_examples.sh target/debug/tlmbench

# Everything the Linux CI job runs (inside the CI image)
# viewer before test: the CLI's tests of exports and check reports need the embedded viewer
# app-build before app-test: the tests that run the real app (t_browser, t_watchreal, t_sharero…) need its binary, and
# CI sets STRICT_SKIP so none of them passes by skipping (owner, Dec 7)
ci-linux: lint release-docs linkcheck manual viewer test bench-smoke proto-test app-build app-test ro-test fuzz-smoke app-selftest decoder-examples

# Everything the macOS and Windows CI jobs run
ci-native: lint test app-build app-selftest

# Small test recordings, a shared .tlmbench/ (checks, layout, widgets, events) and a growing-CSV script for the release test
# sheet, into ~/tlmbench-testdata (or the folder given); `just testdata big` adds the 100M-sample .tlm
testdata *args:
    python3 tools/testdata/make.py {{args}}

# Write synthetic recordings: just gen --samples 10M --channels 4 (see tools/gen)
gen *args:
    cargo run -q --release -p tlmbench-gen -- {{args}}

# The Phase 1 gate recording: 100M samples of one channel, as .tlm (~400 MB) and CSV (~2 GB)
gen-gate:
    cargo run -q --release -p tlmbench-gen -- --samples 100M --channels 1 --out "{{data}}/gate" --name gate-100M

# The Gate 2 recording: a 10 GB .tlm of 20 channels × 125M f32 samples (delete it after the run; see `just gate2`)
gen-gate2:
    cargo run -q --release -p tlmbench-gen -- --size 10G --channels 20 --format tlm --out "{{data}}/gate2" --name gate2-10G

# Stress files (tools/gen/STRESS.md): just gen-stress [small|large|huge] [cases]; large is ~22 GB, huge ~10 times that
gen-stress preset="small" cases="all":
    cargo run -q --release -p tlmbench-gen -- --stress {{cases}} --preset {{preset}} --out "{{data}}/stress-{{preset}}"

# Read every stress file with the CLI, timed (`just gen-stress` first)
stress-read preset="small":
    cargo build -q --release -p tlmbench
    tools/gen/stress-read.sh "{{data}}/stress-{{preset}}"

# Remove Rust build output (it grows to 10+ GB over time)
clean:
    cargo clean
