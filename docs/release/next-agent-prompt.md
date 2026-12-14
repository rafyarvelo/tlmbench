You are continuing TelemetryBench (tlmbench) in `/Users/rafy/workspace/tlmbench`, branch `main`, on the way to v1.0.0.
One agent works at a time: start from a clean `main`, leave a clean `main`. If another Claude session is running in this
repository, agree with it which files each of you touches before you edit.

This prompt is only a hand-off. **Where each step stands is the status table in `docs/release/release-plan.md` (the RC
row holds rc.6's story); what is done is `docs/release/ledger.md`.** If this prompt and those disagree, they win, and you
fix this prompt.

Rewritten Dec 13, late evening, by the Opus run after rc.8 (perf rows, the owner's first rc.8 notes from testing on
macOS, the gates' soak). The owner is testing rc.8 on Windows and asleep: work through the list below without asking,
except where it says to. **Recommended model: Opus** (the merged check pass needs care and a release-build
measurement); Sonnet subagents for the small UI item, one at a time.

## Where things stand (Dec 13 night)

- **Pushed since the rc.8 tag** (CHANGELOG "Unreleased" lists them): D-live-10 fixed and Done (`509b3eb`: gate 3 app
  p95 42 ms both shapes); Play never steps back (`7d3eda7`) and the table band (`c1dd1d4`), both from Linux CI races;
  checks run rows together, fetch blocks ahead, and decode each block once for every channel (`3c8fe28`..`049909e`:
  cold 10 GB three rows 192 s → 18.8 s, one rule 10.8–13.5 s, plain read 3.8 s: D-cli-04/D-perf-03 still Partial);
  resample in parallel stretches; pane heights kept in shared and saved layouts (`4cb226a`); the rc.8 gates' soak,
  15 min on the internal disk by the owner's call (no drive for the hour's 120 GB), pass (`gates.md`).
- **Committed tonight, NOT pushed yet** (the owner's notes from testing rc.8 on macOS, each with a test
  that fails without it; manual, CHANGELOG and `follow-ups.md` updated): shared views, Open with layout and Open each
  with layout open in one tab (`e5d9c99`, `openLaidOut` in `app.ts`); the checks badge on another tab brings that tab
  forward first (`72c8b26`); One pane each in Explorer's selection bar with Settings › Files › One pane each (grid,
  row, stacked; grid default) and Remove as an icon so the bar keeps one row (`0ca35e9`, owner's choice). Their UI
  tests pass one by one; the full UI suite hasn't run on them. **Uncommitted:** `crates/store/src/checks.rs`, step one
  of the merged check pass (see 2 below): compiles and is `cargo fmt`ed, its tests haven't run. First thing: run
  `cargo nextest run -p tlmbench-store`, commit it if it passes (fix it if not), run `just app-test` (the whole UI
  suite), then push (rules below) and watch CI.
- **The owner has a macOS build of `8b5e93f`** (`target/owner-test/TelemetryBench-8b5e93f_aarch64.dmg`) and tests
  rc.8 on Windows. Their results go in the test plans as before.
- **CI:** `049909e`'s run failed on Linux only, in the UI suite: `t_resetreal` ("the first open asks how to import —
  got undefined", then a 30 s wait for `#impGo`), the test that drives the real core. macOS and Windows passed. That
  commit changed only how checks read (`crates/store/src/derived.rs`, `crates/core/src/recording.rs`), so a link is
  unlikely but not ruled out. Your first push starts a new run.
- **Don't build a git worktree into this checkout's `target/`** (Dec 13: it left stale artifacts and build-script
  paths: a perf run measured an old CLI and the export embedded empty viewer packs). If it happens: `touch` the changed
  sources and delete `target/release/build/<crate>-*` and `.fingerprint/<crate>-*` for every crate whose `output`
  names the worktree. The local `target/release/tlmbench-app` is stale; build it before trusting `t_livecsv` and
  `t_browser` locally.

## Open, in this order

1. **Push and CI first** (see "Uncommitted" above). Read the run for your push. If `t_resetreal` fails on Linux again, find the cause (it passed on
   `6832ce3`; `just ci-linux` runs CI's Linux image in Docker here) and fix it with a test; a flake gets its cause
   found, not a retry.
2. **The merged check pass (owner, Dec 13: approved, with tests that prove the same verdicts; drop it if it's under
   about 25% faster).** A whole-file check runs the live path (`LiveCheck`, `crates/store/src/checks.rs`) over the file
   in `tlmbench_expr::CHUNK` steps, so When, the expectation and the worst value read each block once while it is
   decoded. Step one is committed: `LiveCheck::step` no longer copies When's scope each step (spans go straight on and
   are taken back when a step stops short) and `Masked` starts at the first span that matters (`partition_point`).
   Still owed for step one: a test with a When that flips every few samples over a long recording, checking live
   outcomes match `run_set` and that a step's time doesn't grow with the scope. Step two: `run_check` through
   `LiveCheck` over a prefix env (like the tests' `Grow`: `samples()` = n, reads clipped to n), falling back to
   `run_check` when the plan is `whole` or a step returns `Ok(false)`/`Err`; used in `run_set_workers` (the only caller
   in the product is `run_set_together` at `checks.rs` ~1266); keep `run_set` as the reference. Tests: the sweep
   against `run_set` for every row shape in `a_live_check_follows_a_growing_recording…` and
   `coverage_checks.rs`'s `live_rows_of_every_shape…`, at step sizes that split warm-ups and violations (a
   `#[doc(hidden)]` step argument). Then the 10 GB before/after: `target/release/tlmbench-gen --size 10G --channels 20
   --format tlm --out <dir> --name p10g` (internal disk: 41 GB free after cleanup; delete it after), `python3
   ci/evict.py` before each run, `tlmbench check <file> --sets-from <dir> --set Perf --cache <fresh dir>` with three rows
   (a check `signal_0 < 0.99`; a check `signal_2 > -2` with When `signal_1 > 0`; a rule `abs(signal_3) > 0.999`; all
   `grace = 0`, `settle = 0`) and one rule alone; `cmp` the outputs of the two builds, twice each. Update the ledger rows
   and CHANGELOG with the numbers.
3. **Recent folders on the start page (owner, Dec 13: in v1).** Beside recent recordings: the last few folders opened
   (keep them in settings like `recent`), each opening the folder in Explorer with its saved session (`settings.sessions`
   is keyed by folder); one that is gone says so and can be removed. A test in the start page's test, the manual
   (`docs/manual/01-getting-started.md` and chapter 02's start page), CHANGELOG, a `follow-ups.md` note for the design's
   start page. Sonnet can build it.
4. **The other perf rows (owner, Dec 12: before v1), each measured on the release app:** S5.4-12 (Gauges: 17 fps with
   25 cards; `python3 ci/perf_app.py gauges`), S4.2-17 (wide tables in WebKit; `python3 ci/perf_app.py table --zoom
   all`).
5. The owner's rc.8 results as they come, in `docs/release/test-plan-*.md` (section 15 first): commit them as theirs
   (`--author`), fix each F with a test that fails without the fix; notes are decisions, record them. Then R8 and R9.
- **Ask the owner first (Dec 13): should any browser-only "after v1" items move into v1?** The list is in
  `docs/manual/18-browser-only.md` ("What the browser builds don't do"), the build notes in `docs/post-v1.md`. They were
  placed after v1 by the owner's scope calls (Nov 15, Dec 7), not because they're blocked. Rough cost: the import dialog
  and a folder's `channels.toml` are small (the WASM core already has `csv::inspect`/`arrays::inspect` and
  `config_core`); derived channels and scale/offset/missing values small to medium (`adjust_apply` into WASM); events,
  rules and checks, saved layouts medium each; several files in one tab medium (big if every alignment method must
  run); the phone layout medium. Recommend the two small ones. Ask in your report (the owner is asleep).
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

The "Open, in this order" list above. Also:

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
