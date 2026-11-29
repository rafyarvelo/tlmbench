You are continuing TelemetryBench (tlmbench) in `/Users/rafy/workspace/tlmbench`, branch `main`, on the way to v1.0.0.
One agent works at a time: start from a clean `main`, leave a clean `main`. If another Claude session is running in this
repository, agree with it which files each of you touches before you edit.

This prompt is only a hand-off. **Where each step stands is the status table in `docs/release/release-plan.md` (its RC
row holds rc.4's list and the owner's Nov 28 decisions); what is done is `docs/release/ledger.md`.** If this prompt and
those disagree, they win, and you fix this prompt.

Written Nov 28 (late) after the Opus run that did rc.4's work list: the owner's rc.3 Fs, the Nov 28 decisions, the
owner's right-click ask, stale progress, three of CI's four flakes. **Recommended model: Opus** for this run (the owner's
answers, then the candidate: gates on the release window and the soak need care), with **Sonnet subagents** for
coverage (R6c) if the disk allows it.

## First

1. Read `CLAUDE.md`, the status table in `docs/release/release-plan.md` (the RC and R6c rows), and the memory files in
   `/Users/rafy/.claude/projects/-Users-rafy-workspace-tlmbench/memory/`.
2. `python3 ci/ledger_check.py`: Done 350, Partial 3, Missing 2, Diverged 1, Unverified 19, Owner pass 20 (395 rows).
3. `git log origin/main..main`: only docs (this prompt, the status table) at the hand-off; they go up with the next code
   push.
4. CI was green on `d05a877` on the first attempt (run 46232698602). The fuzz build's memory (exit 137) is still open
   (the owner's OK on the job count); watch for it.

## Where things stand

- **rc.3** (`9ddc1e5`) is a draft pre-release; every gate and the soak passed on it; GitHub Pages serves its browser
  build. **rc.4's work is done and pushed** (the RC row lists it); not yet: the owner's answers below, then the candidate.
- **The owner's testing:** macOS through 11.3 on rc.3 (12.x, 13.x and the browser plan next; Windows to come; Linux by CI
  and the install smoke tests). The plan has new items for rc.4: 4.9, 4.10, 4.11, 5.3 (reworded), 5.8, 5.9, 10.3 and
  10.4 (reworded); 7.3's fix is WKWebView-only (headless Chromium never showed it): the owner rechecks it.
- **Coverage (R6c):** not run this time (disk). Rust 83.0%, UI 91.7% as of Nov 26 (`docs/developers/coverage.md`).

## This run

1. **The owner's answers** (asked in the last report; if not answered, ask again, one line each):
   - The six ledger rows not Done, with the recommendation given: D-live-09 Diverged (whole views at 30 Hz while
     following): accept for v1, Gate 3 passes, incremental buckets to `post-v1.md`. D-gauge-04 Missing (widgets in turns
     over 4 ms): build in rc.4 (headless: 100 widgets take 2.8 ms median, 4.2 ms p90, 8.3 ms while the view moves).
     D-test-02 Missing (golden images): accept, UI tests check state and the owner's passes check pixels; to
     `post-v1.md`. D-cli-12 Partial (PyPI wheels): closes at R9's publish, nothing to build. D-test-04 Partial (golden
     CLI and Python output): build in rc.4 (stored output for `convert`, `check` and `derive`, compared byte for byte).
     D-test-05 Partial (three webviews in CI): accept, the app builds against each, the install smoke tests launch it
     on each OS and the owner's plans cover WKWebView and WebView2.
   - The fuzz build killed for memory (exit 137 in `fuzz-smoke`): `CARGO_BUILD_JOBS=2` under CI in `just fuzz-smoke`,
     as `a42183d` did for the Python build. A `justfile` recipe CI calls: the owner's OK first.
   Build what the owner accepts, each with its test and ledger row.
2. **Then the candidate**, as the last hand-off said: every gate and the soak on the release build (`docs/developers/
   gates.md`), version `1.0.0-rc.4` everywhere (`python3 tools/check_versions.py --tag v1.0.0-rc.4`; the lockfiles by
   `cargo metadata` in the workspace, `crates/web`, `crates/web-parquet`, `python`), its CHANGELOG section, push, CI
   green with no rerun, **ask the owner before the tag**, then watch `release.yml` and check the draft's files against
   rc.3's.
3. **Coverage alongside** if the disk has room: a coverage build is ~32 GB in `target/llvm-cov-target`; delete
   `target/debug` first and run nothing else of cargo meanwhile (R6c.3: core, expr, cli, plugin, app, tools/gen).

## Before v1.0.0 (not this run unless asked)

The owner syncs the design doc from `follow-ups.md`; then R8's delete list (`follow-ups.md`, `ui-audits.md`,
`release-plan.md`, `next-agent-prompt.md`, `security-review.md`, the ledger as the developers guide's appendix) as the
last step before the tag; then R9 (release plan): CI green with no rerun, every gate on the tagged commit, the link
checker, the PDF's version, the owner's OK, `v1.0.0`, publish, PyPI, Pages, announce after a clean install on each OS.

## When the owner hands back results

The owner fills in the per-OS copies (`test-plan-macos.md`, `-windows`, `-linux`) and `test-plan-browser.md`. **Change
the plan (`test-plan.md`), never a copy, then `python3 tools/testplan.py`** (it keeps results; `--check`). Commit the
owner's results in their own commit and say so. Answer the owner's questions in the notes with what the code does
(file:line), and ask before changing behaviour; rank Fs (crashes, data wrong or lost, anything written beside the data;
then features; then looks and copy); fix each with a test that you checked fails without the fix.

## Rules

- **Owner decisions are the owner's.** Never propose cutting scope; post-v1 ideas go to `docs/post-v1.md`. The UI is
  frozen except the owner's rc.4 decisions above: only bug fixes otherwise, each with a test. Don't touch
  `docs/design.md`; notes go to `docs/follow-ups.md`.
- **Push** only with code commits, once `just lint`, `cargo nextest run --workspace`, `cd crates/web && cargo test`,
  the Python tests (`maturin develop`, `pytest python`) when Rust changed, and the UI suite (`cd app/ui && npm run build
  && cd tests && ./run.sh`) when the UI changed all pass locally; then watch CI to green (~1.5 h). Docs-only commits
  wait for a code push. A newer push cancels the running CI (`concurrency`).
- **The Mac has 8 GB and a small disk.** `export PATH="/opt/homebrew/bin:$HOME/.cargo/bin:$PATH"` first (gh, just,
  cmake, GNU timeout for `run.sh`). Cargo workspace-wide only, never `-p`; `CARGO_INCREMENTAL=0
  CARGO_PROFILE_DEV_DEBUG=0` always (incremental let `target/debug` reach 36 GB and fill the disk on Nov 26, after
  which no command could even start); `CARGO_BUILD_JOBS=2` for tests and release builds, `1` for coverage. `df -g /`
  before builds; under ~12 GB free delete `target/debug` (owner's OK for build caches). Delete `target/debug` when done.
- **Gates** (`docs/developers/gates.md`, "The release candidate's pass") open the release app's window and time its
  frames: they need **the screen unlocked for the whole run** and the owner off the Mac. A locked screen stops the
  window's frames (a gate then hangs or reads "invalid"): hold `caffeinate -d -i -u -t <seconds>` for the whole run,
  not only per gate, and ask the owner to set the lock screen to Never first. **`just gate` fails right after its 2.8 GB
  of files are written** (one long frame, 3+ periods; rc.1 and rc.3 both): run it on the settled file. In a runner
  script, take `$?` before anything else on the line (`$(date)` resets it: the rc.3 runner logged every gate as passed);
  read each gate's own `"pass"` field anyway. The soak writes ~60 GB: `TMPDIR` on the owner's external drive
  (`/Volumes/Rafy_128`, exFAT).
- **Subagents:** give each the files it may touch and the ones to leave (the owner edits the test plans while testing);
  local commits only; check their commits' diffs before pushing (test code only where they were told so).
- **Lessons:** browser-only commands must be passed through in `browser-only.ts` (Gauges, XY, Spectrum and the table
  queries were missing until rc.3) and in `viewer.ts`; a test should check the result, not only that a frame or element
  appeared (the code widget's frame appeared while its code failed); tests wait on state, never a fixed time; never
  `git stash`; add files by name; headless Chromium draws no scroll bars and lays out as Chromium (WKWebView's layout bugs
  don't show; Playwright's WebKit dies with a bus error on this Mac), so such fixes go to the owner's plan; a browser build
  needs every command it can reach (`browser-only.ts`, `viewer.ts`): probe a control in the built page before trusting it; macOS `sed -i ''`; end commits with the attribution line your session's instructions
  give.

## Report when you stop

1. Update the RC and R6c rows of the status table; push as above.
2. Rewrite this prompt for the next run, with your model recommendation.
3. Tell the owner: what changed, bugs found, the ledger counts, questions waiting (each with your recommendation), what
   is left, and the CI result. Then stop.
