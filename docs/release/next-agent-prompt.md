You are continuing TelemetryBench (tlmbench) in `/Users/rafy/workspace/tlmbench`, branch `main`, on the way to v1.0.0.
One agent works at a time: start from a clean `main`, leave a clean `main`. If another Claude session is running in this
repository, agree with it which files each of you touches before you edit.

This prompt is only a hand-off. **Where each step stands is the status table in `docs/release/release-plan.md` (the RC
row holds rc.4's story); what is done is `docs/release/ledger.md`.** If this prompt and those disagree, they win, and you
fix this prompt.

Written Nov 30 after the Opus run that built the owner's Nov 29 decisions and tagged `v1.0.0-rc.4` on `b145ff6`.
**Recommended model: Opus** (the owner's test results, the ledger's last rows, then 1.0.0), with **Sonnet subagents** for
measured rows and coverage (brief them with the rules under "Subagents").

## First

1. Read `CLAUDE.md`, the status table's RC and R6c rows, and the memory files in
   `/Users/rafy/.claude/projects/-Users-rafy-workspace-tlmbench/memory/`.
2. `python3 ci/ledger_check.py`: Done 357, Partial 1, Missing 0, Diverged 0, Unverified 19, Owner pass 20 (397 rows).
   `--release` lists the 40 rows 1.0.0 still needs.
3. Check the rc.4 release run (46412135240): the draft pre-release's files against rc.3's, plus
   `TelemetryBench-1.0.0-rc.4-sbom.cdx.json`. If it wasn't checked yet, do it first and say so.
4. `git log origin/main..main`: docs only (the gates' results, the status table, this prompt) go up with the next
   code push.

## Where things stand

- **rc.4** is a draft pre-release: CI green on the first attempt, every gate and the soak on the same app code (`gates.md`,
  "1.0.0-rc.4"). Everything in the design is built; what 1.0.0 needs is evidence and sign-off.
- **The owner's testing of rc.4:** macOS 4.9–7.3 done on a local build (one F left: 7.1, a gauge's ⋯ menu doesn't
  scroll in WKWebView; Chromium scrolls it, so ask what happens: nothing moves, the chart behind moves, or the menu is cut
  off). Browser A1–A2 done (all fixed). The owner started the Windows plan (`test-plan-windows.md` has their edits:
  commit them as theirs). Not yet: macOS 10.3–13.x and the new 2.11, 5.10, 5.11, 7.5, 8.6; the rest of the browser plan.
- **Questions open for the owner:** Windows signing (SignPath Foundation: has the owner applied? offer to draft the
  application); how Windows is tested for 1.0.0 (a borrowed PC or VM for an hour, recommended, or CI's self-test and the
  install smoke as the evidence).

## This run

1. The owner's results as they come: commit them as theirs; fix Fs with tests that fail without the fix (rank: crashes,
   data wrong or lost, anything written beside the data; then features; then looks and copy).
2. **The ledger's 19 Unverified rows** (measure on the release build, or write the missing test): S4.1-11 benchmark
   history, S4.2-13, S4.2-17 table scrolling at 60 fps, S5.3-12, S5.3-18 CLI and app results equal, S5.4-12 100 widgets
   under 2 ms, S5.6-05 sync points, D-live-12, D-arch-08 slow client drops frames, D-load-04, D-live-05, D-live-10 live
   latency under 50 ms, D-filt-02, D-gauge-05, D-cli-04 convert at 100 GB, D-cli-13, D-perf-02 idle RAM, D-perf-03,
   D-test-03 fuzzing. Each Done needs its evidence in the row; a budget that fails is a bug to fix, not a row to soften.
3. **The 20 Owner pass rows** close with the owner's sign-off ("Owner pass (signed off <date>)") from their plans.
4. Then R8 (the owner syncs `docs/design.md` from `follow-ups.md`; the delete list) and R9 (release plan).

## Rules

- **Owner decisions are the owner's.** Never propose cutting scope; post-v1 ideas go to `docs/post-v1.md`. Never weaken a
  check (a gate, a release step, a test's limit) to get past it without the owner's OK: the permission check refuses it
  anyway. Don't touch `docs/design.md`; notes go to `docs/follow-ups.md`.
- **Push** only with code commits, once `just lint`, `cargo nextest run --workspace`, `cd crates/web && cargo test`, the
  Python tests when Rust changed, and the UI suite when the UI changed all pass locally; then watch CI. Every push cancels
  the running CI. CI must pass with no rerun on the commit that gets a tag; a new push isn't a rerun.
- **The Mac** has 8 GB and a small disk: `export PATH="/opt/homebrew/bin:$HOME/.cargo/bin:$PATH"` in every command that
  runs cargo, just, gh or git push (gh is git's credential helper; cmake is Homebrew's). Cargo workspace-wide only;
  `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`; `CARGO_BUILD_JOBS=2` (1 for coverage). `df -g /` before builds; delete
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
