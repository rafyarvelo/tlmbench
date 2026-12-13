You are continuing TelemetryBench (tlmbench) in `/Users/rafy/workspace/tlmbench`, branch `main`, on the way to v1.0.0.
One agent works at a time: start from a clean `main`, leave a clean `main`. If another Claude session is running in this
repository, agree with it which files each of you touches before you edit.

This prompt is only a hand-off. **Where each step stands is the status table in `docs/release/release-plan.md` (the RC
row holds rc.6's story); what is done is `docs/release/ledger.md`.** If this prompt and those disagree, they win, and you
fix this prompt.

Rewritten Dec 12 after the Opus run that finished the pre-v1 audits (security, coverage, cleanup, the UI findings asked).
**Recommended model: Opus** for the next run (`t_browser`'s race, the width grip and focus trap, the apple-design audit)
and any F from the owner's checkout, **Sonnet** for the simpler UI findings and routine runs of the checklist, with **Sonnet subagents** for routine work, one at a time (Dec 2: agents in parallel ran out the usage limit).

## Where things stand

- **Dec 11–12 (Opus): the pre-v1 audits are done and pushed** (CI on `1c9219c`: see the RC row; if it isn't green,
  that comes first). UI pass (`170aec9`), security delta (`05bac12`, `6290966`), cleanup (`fbeb64a`), coverage refresh
  (`4234ab5`, 87.95%, `coverage.md`). The coverage pass **found a bug in rc.6 and rc.7: the import dialog refused
  MATLAB v7.3 `.mat` files** (it read 136 bytes; the HDF5 signature is at 512), fixed in `7249a19` with its test.
  rc.7 (`dd5659e`) is what the owner tests; everything since is for v1.0.0.
- **Dec 12, the owner's macOS pass of rc.7, first part** (`553ab98`; sections 1-4 and 9.6, all P): their findings
  are done on `main`: starter charts leave the time column out (`26a1eff`), long axis labels widen the shared left
  gutter (`9c8b4dc`), 4.13 was the plan's wording (`4c650da`), Quiet interface stays off by default. The owner goes on
  with sections 5-14 later: commit their results as theirs, as before.
- **First, every run: the owner's rc.7 results.** The owner is filling in `docs/release/test-plan-macos.md` (sections
  5-14 after the first part, `553ab98`). `git diff docs/release/test-plan-*.md`: commit their results as theirs, then
  fix each F (cause first, a test that fails without the fix), ranked, before the list below. Notes (yes/no answers)
  are decisions: record them.
- **Small, with the next Rust build:** `tlmbench info` on a MAT file prints `Skipped  pilot (text), gain (1 values, not
  600) (text)`: `cli/src/main.rs:977` appends "(text)" to the whole list (right for a CSV's text columns, wrong for
  arrays that carry their own reason), and `arrays.rs` 53 and 81 say "1 values" (the app's dialog was fixed Dec 11).
  A test each (`cli/tests`), CHANGELOG.
- **Open, for the next run (in this order):**
  1. **`t_browser` failed once on CI (48924702570; it passed on the next two pushes).** Diagnosis by reading, not yet
     reproduced: a new window's startup saves (`saveSession` → `saveWindow` → `setSetting('windows')`, `app.ts`
     ~2605-2623) write the window's whole shared settings as it loaded them, and its `settings-changed` subscription
     (`followOtherWindows`, `main.ts:23`) isn't awaited. A setting changed in another window between this window's
     `settings_get` and its subscription is missed, then overwritten by the startup save: both of the test's failed
     checks. Likely fix: `followOtherWindows` awaits `listen`, then reads `settings_get` again and applies it, before
     `app.ts` starts (and consider saving only the changed keys). **Write a test that fails without the fix first**
     (the fake core can hold the subscription back); then fix. Opus.
  2. **The owner's six UI findings (Dec 11, all as recommended; `ui-audits.md`, memory owner-decisions-dec11):**
     disabled `input.sel`/`textarea.sel` at 0.6; the width grip by keyboard (Tab, ← →, as the height grips); focus held
     in every open dialog, in one place; the channel editor's title in the unit in force; no selection accent in Save
     image; the second file's Explorer row by the file rows' rule. A test each. Sonnet can do 1, 4, 5, 6; Opus 2 and 3.
  3. **The apple-design audit of the rc.5–rc.6 additions** with motion and reduced motion (release plan, "UI audits
     with the apple-design skill", the Dec 11 row), alongside 2. Opus.
  4. **The v1 additions (owner, Dec 12; `release-plan.md`, "v1 additions, Dec 12")**: the Stats pane, stat tiles (one
     statistic in a Values/Gauges tile), the check tile (settle its HTML export with the owner first), Open each with
     layout. Opus for 1-3, Sonnet can do 4.
  5. **Before v1 (R9 allows only Done or signed-off rows): six Partial ledger rows need the owner's decision**, each
     with its measured figures: S4.2-17 (table at 60 fps), S5.4-12 (100 widgets in 2 ms), D-live-10 (live latency,
     accepted "for now" Dec 6), D-cli-04 (convert at disk speed), D-perf-03 (checks' cost), D-cli-12 (PyPI wheels:
     Done once published at the tag). Ask once, one question each, with a recommendation.
  6. **Test plan section 15 (rc.8, `ff23504`) was written before items 2-4 were built**, from the release plan: as each
     is built, make its items say what the app does (menu names, wording: 15.20's problem text, 15.16's 8-file
     threshold are guesses), then `python3 tools/testplan.py` (keeps results). A link checker for CI (R9): a working
     script was run Dec 12 (all links fine); add one as `ci/linkcheck.py` with a `just` recipe.
  7. Then the UI suite and CI; **rc.8 is the owner's call** (tags stay the owner's), and an owner pass on it.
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

- The owner's results on rc.7 as they come: commit them as theirs; fix Fs with tests that fail without the fix.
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
