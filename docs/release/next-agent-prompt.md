You are continuing TelemetryBench (tlmbench) in `/Users/rafy/workspace/tlmbench`, branch `main`, on the way to v1.0.0.
One agent works at a time: start from a clean `main`, leave a clean `main`. If another Claude session is running in this
repository, agree with it which files each of you touches before you edit.

This prompt is only a hand-off. **Where each step stands is the status table in `docs/release/release-plan.md` (the RC
row holds rc.6's story); what is done is `docs/release/ledger.md`.** If this prompt and those disagree, they win, and you
fix this prompt.

Rewritten Dec 13 after the Opus run that built rc.8 (the owner's rc.7 pass, the Dec 11 findings, the four v1 additions)
and tagged it. **Recommended model: Opus** for the perf fixes below (each needs a release-build measurement) and any F
from the owner's rc.8 pass; **Sonnet** for small UI notes; **Sonnet subagents** for routine work, one at a time.

## Where things stand

- **rc.8** (see the RC row for the tag, CI and the gates): everything from the Dec 12 hand-off is done: `t_browser`'s
  settings race (`f40c253`, reproduced first in `t_settingsrace`), the CLI's MAT skipped list, the six Dec 11 UI
  findings, the apple-design audit, the link checker (`just linkcheck`), the four v1 additions (Stats pane, stat tiles,
  check tiles with a snapshot in HTML exports, Open each with layout), test plan 15 in line with the app.
- **The owner's rc.7 pass, 14.3 to 14.19** (`081dc05`), fixed with tests: alignment rule in Compare and in pairs opened
  together before the rule (the default alignment is no longer kept as a time map); Share's Apply; Share and three more
  dialogs scroll in a short window (owner: MAJOR); Import settings… on a `.mat` (the core reused the old settings'
  pyramid: `1588781`; and a read format that fails never offers the descriptor form); Share… no longer offers a copy of
  a subfolder's descriptor to a folder above; HDF5/MAT exports in seconds by default (owner's choice); requests built
  (no cursor on a table row's click, no "where it reads" line in Values/Gauges, One pane each ▸ on a file, the
  similar-file offer names the columns, "open a file first", Share in the Export menu, cache size refresh). Test plan
  15.21-15.26 checks them on rc.8.
- **Open from the rc.7 pass, not reproduced:** 14.18's second note: an export into `flights/` didn't show in Explorer
  with the top folder open (expanded, no filter, Refresh didn't help), but did with `flights` opened directly. The
  watcher is recursive and `list_tree` reads 8 levels; Explorer's "only open files" note would have said so. Ask the
  owner to retest on rc.8 (15.24); `TLMBENCH_DEBUG_WATCH=1` prints the watcher's events.
- **First, every run: the owner's rc.8 results** in `docs/release/test-plan-macos.md` (section 15 first, then the rest).
  Commit them as theirs (`--author`), then fix each F (cause first, a test that fails without the fix). Notes are
  decisions: record them. `tools/testplan.py` now keeps results that run over several paragraphs.
- **Ask the owner first (Dec 13): should any browser-only "after v1" items move into v1?** The list is in
  `docs/manual/18-browser-only.md` ("What the browser builds don't do"), the build notes in `docs/post-v1.md`. They were
  placed after v1 by the owner's scope calls (Nov 15, Dec 7), not because they're blocked. Rough cost: the import dialog
  and a folder's `channels.toml` are small (the WASM core already has `csv::inspect`/`arrays::inspect` and
  `config_core`); derived channels and scale/offset/missing values small to medium (`adjust_apply` into WASM);
  events, rules and checks, saved layouts medium each (browser-side storage and wiring); several files in one tab
  medium (the viewer already wires groups), big if every alignment method must run (`align_estimate` is in the store
  crate, not WASM); the phone layout medium. Recommend the two small ones. Ask with AskUserQuestion (multi-select)
  before starting the perf rows, and move what the owner picks into the ledger and the release plan.
- **Open, for the next run (in this order):**
  1. **The perf rows the owner wants fixed before v1 (Dec 12), each measured on the release build before Done:**
     S4.2-17 (wide tables in WebKit), S5.4-12 (Gauges card update: 17 fps with 25 cards), D-cli-04 with D-perf-03
     (Dec 13: rows run together, blocks fetched ahead, resample in parallel stretches: 10 GB cold check 192 s → 24 s,
     still Partial; owner, Dec 13: decoding each block once for every channel in use is OK; collapsing a check's
     When/expectation/worst passes only if tests show the same verdicts). D-live-10 Done Dec 13 (gate 3 app p95
     42 ms). D-cli-12 is Done when R9 publishes the wheels (signed off).
  2. The owner's rc.8 results as they come.
  3. Then R8 (the owner syncs `docs/design.md` from `follow-ups.md`) and R9.
- **Measuring coverage:** delete `target/llvm-cov-target` first (leftover binaries count a file twice: Dec 12, `hdf.rs`
  read as 1,025 lines). Measured with one build job it takes hours on this Mac; a full instrumented run of the tests
  alone is ~7 min once built. Timing tests can fail under it from load: three did (the writer counts records after the
  disk), all fixed to time the source itself. The plugin estimator's 2 s start budget (wall clock) ran out once under
  that load (10 s for a test that takes 0.5–1.2 s alone); it was not changed (a limit is the owner's).
- **Machine:** 8 GB Mac; `export PATH="/opt/homebrew/bin:$HOME/.cargo/bin:$PATH" CARGO_INCREMENTAL=0
  CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2`. `target/debug` was deleted Dec 11 (77 GB of stale test binaries filled
  Rafy_128): the next plain build is a full one (about an hour). `crates/web-parquet/target` and `python/target` point
  at Rafy_128 folders that were recreated empty. The local `target/release/tlmbench-app` is from Dec 7: tests that
  drive the real app (`t_livecsv`, `t_browser`) use it and `t_livecsv` fails against it; build the app before trusting
  them locally. `run.sh` needs Homebrew's PATH (GNU timeout).
- **Scope is frozen (owner, Dec 1) with the owner's rc.6 additions (Dec 3 and Dec 6).** rc.6 is meant to be the last
  pre-release: if the owner's pass finds nothing critical, its build becomes v1.0.0. New ideas go to `docs/post-v1.md`.
- **On `main` for rc.6** (see the RC row and the CHANGELOG's "Unreleased (1.0.0-rc.6)"): the CSV and descriptor time as a
  channel, HDF5 and MAT reading with an import step, `channels.toml` and `alignment.toml` shared through the folder,
  Save image of the whole layout, One pane each in a row or grid with width grips, Gauges and Values height grips, the
  table band, Open together's import dialog, derived channels in several-file tabs, Connect with nothing listening, the
  descriptor-changed warning, Help › Third-party licences, File › Exit on Windows and Linux.
- **Dec 8: `v1.0.0-rc.7` tagged on `dd5659e` (owner: away until Friday at the earliest, no testing on rc.6; "RC7…
  up to you").** CI green there (48150481808); gate 3 core (TCP shapes on a rerun: the first 32-channel run was
  invalid, the sender late) and gate 4 pass on its release build; release run 48166547035 green first time (smoke on
  every OS, the manual checked); draft pre-release with 18 assets for the owner to publish; Pages from `main`. rc.6's
  draft stays unpublished (the owner may delete it). The owner tests rc.7 from Friday. The licence audit was done (`596e30c`: IBM Plex and
  the Svelte runtime in the notices and the SBOM, OFL.txt carried).
- **Dec 7–8: `v1.0.0-rc.6` moved to `995b9e8` (owner's OK: nothing had been published under the first); release run
  47873824502 green on every OS (its macOS app job re-run: no hosted runner), so the draft pre-release (18 assets)
  waits for the owner to publish.** The first tag's release failed only in `tools/smoke.mjs` (channel 0 is now the
  time column); macOS CI then found a live recorder race (fixed in `9af4ff1`, gate 3 rerun on it: every record
  verified) and CI's fuzz build ran out of memory (no sanitizer in CI since `995b9e8`). GitHub Pages runs from
  `main` (the github-pages environment allows only `main`: every release-triggered Pages run has failed; owner to
  decide whether to allow `v*` tags or drop that trigger).
- **On `main` after rc.6 (for v1.0.0), CI green on `9e4e926` (48000150617):** the manual, user docs and developers
  guide audited against the code (`docs/release/docs-findings.md`, "Manual against the code"); the owner's Dec 7
  decisions (memory: owner-decisions-dec7): Derive's import-profile scope for HDF5/MAT, a `mat5` fuzz target (it found
  an overflow in the MAT reader, fixed), the release smoke checks the manual, CI builds the app before the UI tests
  and sets STRICT_SKIP. That exposed six UI tests CI had been skipping, and through them **a bug in rc.6's build:
  File playback of a CSV whose time column is named `time` failed** ("field time appears twice"), fixed with a
  test. The CHANGELOG's Unreleased section lists what v1.0.0 adds over rc.6.
- **`v1.0.0-rc.6` tagged on `abc1d04` (Dec 6, at risk, owner: "build the release at risk using only automated
  results"; "You can RC6 at your discretion once CI is green").** CI green there (47728771080); release run 47736688647.
  No owner pass came before the gates this time. Gates on the release build (`gates.md`, "1.0.0-rc.6"): all pass but
  gate 3 app's display latency (D-live-10, never passed: p95 62 ms for 4 × 1 MHz, 50.5 ms for 32 × 125 kHz) and the
  soak, which stopped at 14 min with the disk full, clean until then. A live tab now writes twice (the raw recording and
  the decoded scratch in the app cache), about 33 MB/s: the hour needs ~120 GB on a fast drive, which this Mac doesn't
  have (the USB drive writes 12.7 MB/s).
- **Owner decisions Dec 6:** HDF5/MAT reading and the import step in rc.6; descriptor time channel on by default; Save
  image saves the whole layout; Python `read()` and named exports keep the time column as well as the time (as is).

## Next

The "Open, for the next run" list above, in its order. Also:

- The owner's results on rc.8 as they come: commit them as theirs; fix Fs with tests that fail without the fix.
- Owner pass rows close with the owner's sign-off; then R8 (the owner syncs `docs/design.md` from `follow-ups.md`)
  and R9.
- Still owed from rc.6 (no owner request since): One pane each on `wide/wide-58M.bin` timed on a release build; the
  soak's hour needs a USB 3 SSD (memory owner-decisions-dec6).
- **Watch:** Explorer isn't virtualised (8,000 files ~0.7 s); fix only if reported.

## Rules

- **Owner decisions are the owner's.** Never propose cutting scope; post-v1 ideas go to `docs/post-v1.md`. Never weaken a
  check (a gate, a release step, a test's limit) to get past it without the owner's OK: the permission check refuses it
  anyway. Don't touch `docs/design.md`; notes go to `docs/follow-ups.md`.
- **Push** only with code commits, once `just lint`, `cargo nextest run --workspace`, `cd crates/web && cargo test`, the
  Python tests when Rust changed, and the UI suite when the UI changed all pass locally; then watch CI. Every push cancels
  the running CI. CI must pass with no rerun on the commit that gets a tag; a new push isn't a rerun.
- **The Mac** has 8 GB and a small disk: `export PATH="/opt/homebrew/bin:$HOME/.cargo/bin:$PATH"` in every command that
  runs cargo, just, gh or git push (cmake is Homebrew's). Push with gh's token, as the Keychain prompt hangs: `GIT_TERMINAL_PROMPT=0 git -c credential.helper= -c 'credential.helper=!/opt/homebrew/bin/gh auth git-credential' push origin main`. Cargo workspace-wide only;
  `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`; `CARGO_BUILD_JOBS=2` (1 for coverage). `df -g /` before builds (debug and release build into `/Volumes/Rafy_128` through `target/` symlinks; never build the whole workspace on the internal disk: it filled it Dec 2); delete
  `target/debug`, `target/release` or `target/llvm-cov-target` when needed (owner's OK for build caches); a local app
  bundle picks up `plugins/*/target` (900 MB): delete those first.
- **Gates** (`gates.md`): the screen unlocked for the whole run and nothing else on the Mac (no UI tests while a timed gate
  runs); `caffeinate -d -i -u` for the run; the soak's `TMPDIR` on `/Volumes/Rafy_128`. Read each gate's own report, not
  only its exit code. Gate 3 now reports the page's join, upload and draw times and needs the full frame rate.
- **Subagents:** give each the files it may touch, the build rules (only through `cargo llvm-cov` while a coverage build
  exists), and these: tests run on macOS, Linux and Windows, so never assert an OS's error words or `/` in a displayed path
  (assert our message, `(os error 2)`, or `NotFound`); `cargo fmt --all` and clippy clean; tests check behaviour, not only
  lines. Check their commits' diffs; run `just lint` after them (clippy found patterns they missed).
- **Lessons from this run:** a performance feature needs a measurement on the release build before it's done (the live
  tail halved a frame rate behind passing tests); never run a JS formatter (prettier rewrote all of `app.ts` once); a
  `bash -e` + `pipefail` CI step dies silently on a failing `find` or `Wait-Process`: the release smoke has an ERR trap;
  a flake gets its cause found, not a retry; never `git stash`; add files by name; macOS `sed -i ''`; end commits with
  the attribution line your session's instructions give.

## Report when you stop

1. Update the RC row of the status table (and R6c if coverage moved); push as above.
2. Rewrite this prompt for the next run, with your model recommendation.
3. Tell the owner: what changed, bugs found, the ledger counts, questions waiting (each with your recommendation), what
   is left, and the CI result. Then stop.
