#!/usr/bin/env bash
# Test coverage (docs/developers/coverage.md): `just coverage rust` and `just coverage ui`, on the Mac and in the weekly
# run (.github/workflows/coverage.yml). Usage: ci/coverage.sh rust|ui [folder for the report, target/coverage without one]
# A report, not a gate: tests that fail are named in it, and only a report that can't be made fails the command.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD
part=${1:-}
out=${2:-target/coverage}
mkdir -p "$out"
out=$(cd "$out" && pwd)

# Pinned here and not in ci/versions.env, whose every change builds the CI image again; nothing else uses them, and
# none is a dependency of the repository (the report's packages go to a folder that is deleted after)
LLVM_COV_VERSION=0.9.4
MONOCART_VERSION=3.3.2
V8_COVERAGE_VERSION=1.0.2

rust() {
  [[ "$(cargo llvm-cov --version 2>/dev/null)" == "cargo-llvm-cov $LLVM_COV_VERSION" ]] ||
    cargo binstall --no-confirm --locked "cargo-llvm-cov@$LLVM_COV_VERSION"
  rustup component add llvm-tools
  # from an empty folder: a test binary left from an earlier build counts its files twice
  local built=target/llvm-cov-target failed=0
  rm -rf "$built"
  # no debug info and no symbols: coverage reads neither, and with them the test binaries fill a CI machine's disk (34 GB)
  export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_STRIP=symbols
  cargo llvm-cov nextest --workspace --no-report --no-fail-fast 2>&1 | tee "$out/rust-tests.txt" || failed=1
  du -sh "$built" && df -h .
  # a program that a test keeps from writing past a size (a full disk) leaves its own profile cut short: it is left out
  cargo llvm-cov report --failure-mode all --json --output-path "$out/rust.json"
  rm -rf "$built"
  { python3 ci/coverage_report.py "$out/rust.json"
    [[ $failed == 0 ]] || { echo; echo "Tests failed in this run, so the figures may be low:"; echo; grep -aE '^ +(FAIL|TIMEOUT|SIG[A-Z]+) ' "$out/rust-tests.txt" | sort -u | sed 's/^ */    /' || true; }
  } > "$out/rust.md"
  cat "$out/rust.md"
}

# The tests that need more than the UI (the viewer, the CLI, the app) skip without it, and their files have no figure
ui() {
  local tool t failed=()
  tool=$(mktemp -d)
  rm -rf "$out/ui-raw" "$out/ui"
  (cd app/ui && for c in vite.config.ts vite.viewer.config.ts vite.browser.config.ts; do npx vite build --config $c --sourcemap inline; done)
  TLM_JS_COVERAGE="$out/ui-raw" app/ui/tests/run.sh | tee "$out/ui-tests.txt" || true
  # measuring slows the pages: a test that failed gets a second try alone. Not t_viewerctl, which loads the viewer
  # hundreds of times: measured, it runs out of time alone too (4 minutes unmeasured in CI)
  for t in $(sed -n 's/^FAIL \(t_[A-Za-z0-9_]*\).*/\1/p' "$out/ui-tests.txt"); do
    [[ $t != t_viewerctl ]] && TLM_JS_COVERAGE="$out/ui-raw" app/ui/tests/run.sh "$t" || failed+=("$t")
  done
  (cd "$tool" && npm init -y > /dev/null &&
    npm install --no-audit --no-fund --ignore-scripts "monocart-coverage-reports@$MONOCART_VERSION" "@bcoe/v8-coverage@$V8_COVERAGE_VERSION" > /dev/null &&
    node "$ROOT/app/ui/tests/jscov-report.mjs" "$out/ui-raw" "$out/ui") > "$out/ui.txt"
  rm -rf "$tool" "$out/ui-raw"
  # the normal builds again (the viewer without its source maps is what the CLI and the app embed)
  (cd app/ui && for c in vite.config.ts vite.viewer.config.ts vite.browser.config.ts; do npx vite build --config $c > /dev/null; done)
  { echo "UI coverage: lines and branches"; echo; sed 's/^/    /' "$out/ui.txt"
    grep -h '^SKIP ' app/ui/tests/out/*.txt | sed 's/^/    /' || true
    if [[ ${#failed[@]} -gt 0 ]]; then
      echo; echo "Tests failed in this run, so the figures may be low:"; echo
      for t in "${failed[@]}"; do
        echo "    $t"
        { grep -E '^  FAIL' "app/ui/tests/out/$t.txt" || tail -5 "app/ui/tests/out/$t.txt"; } | cut -c1-300 | sed 's/^ */        /'
      done
    fi
    grep -H '(no coverage of a page' app/ui/tests/out/*.txt | grep -v '/t_jscov.txt' | sed 's/.*\/out\//    /' || true
  } > "$out/ui.md"
  cat "$out/ui.md"
}

case $part in
  rust) rust ;;
  ui) ui ;;
  *) echo "usage: ci/coverage.sh rust|ui [folder]" >&2; exit 2 ;;
esac
