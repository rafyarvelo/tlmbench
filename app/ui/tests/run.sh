#!/bin/bash
# The app's UI tests: every t_*.js and t_*.mjs here against the built UI (dist/) with the fake core, 3 at a time.
# Prints each test's result and any failed checks, then a summary; exits 1 if anything failed.
# Usage: ./run.sh [t_name ...]   (build first: npm run build, or `just app-test`, which does)
# A test that needs something not built here (the CLI, the viewer, the release window) prints SKIP and passes. With
# STRICT_SKIP=1 (the release gate) a skip is a failure: a gate that skipped what it gates proves nothing.
# TLM_JS_COVERAGE=<folder> leaves each page's JavaScript coverage there (jscov.mjs, docs/developers/coverage.md).
cd "$(dirname "$0")"
TIMEOUT=$(command -v timeout || command -v gtimeout) || { echo "run.sh needs GNU timeout (brew install coreutils)"; exit 2; }
export TIMEOUT STRICT_SKIP TLM_JS_COVERAGE
tests=${@:-$(ls t_*.js t_*.mjs 2>/dev/null | sed -E 's/\.m?js$//')}
mkdir -p out
run1() { t=$1; limit=120; case $t in t_perf_gauges|t_loading) limit=300 ;; t_browserplugin|t_browserfolder|t_browserchecks|t_browsertogether) limit=300 ;; t_viewerctl) limit=600 ;; esac; f=$t.js; [ -f $f ] || f=$t.mjs; s=$(date +%s); [ $f = $t.mjs ] && [ -n "$TLM_JS_COVERAGE" ] && export NODE_V8_COVERAGE="$TLM_JS_COVERAGE/node"; "$TIMEOUT" $limit node ${TLM_JS_COVERAGE:+--import ./jscov.mjs} $f > out/$t.txt 2>&1; c=$?; d=$(( $(date +%s) - s ));
  if [ $c -eq 0 ] && [ -n "$STRICT_SKIP" ] && grep -qE "^SKIP |\(skipped\)" out/$t.txt; then echo "FAIL $t (${d}s) skipped, and STRICT_SKIP is set"; grep -E "^SKIP " out/$t.txt | sed 's/^/     /';
  elif [ $c -eq 0 ]; then echo "PASS $t (${d}s) $(tail -1 out/$t.txt | sed 's/.*: //')"; else echo "FAIL $t (${d}s)"; grep -E "^  FAIL" out/$t.txt | sed 's/^/     /' || true;
    # one that stopped partway (a click that never came, a time limit) says where in its last lines
    grep -qE "^FAIL " out/$t.txt || { echo "     stopped before its end:"; grep -v "^  ok" out/$t.txt | tail -40 | cut -c1-300 | sed 's/^/     /'; grep "^  ok" out/$t.txt | tail -1 | sed 's/^/     after: /'; }; fi; }
export -f run1
printf '%s\n' $tests | grep . | xargs -P 3 -I{} bash -c 'run1 {}' | tee out/summary.txt
n=$(grep -c "^PASS" out/summary.txt); f=$(grep -c "^FAIL" out/summary.txt)
echo "== $n passed, $f failed"
[ $f -eq 0 ]
