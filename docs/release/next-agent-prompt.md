You are continuing TelemetryBench (tlmbench) in `/Users/rafy/workspace/tlmbench`, branch `main`, on the way to v1.0.0.
One agent works at a time: start from a clean `main`, leave a clean `main`. If another Claude session is running in this
repository, agree with it which files each of you touches before you edit.

This prompt is only a hand-off. **Where each step stands is the status table in `docs/release/release-plan.md` (its RC
row holds rc.4's list and the owner's Nov 28 decisions); what is done is `docs/release/ledger.md`.** If this prompt and
those disagree, they win, and you fix this prompt.

Written Nov 28 after the Opus run that tagged `v1.0.0-rc.2` and `v1.0.0-rc.3`, ran every gate and the soak on rc.3, and
took the owner's rc.3 macOS results through 11.3. **Recommended model: Opus** for this run (rc.4: bug fixes the owner
found in a real window, three small UI features, CI reliability, the ledger proposals), with **Sonnet subagents** for
coverage (R6c) alongside, tests only, crate by crate.

## First

1. Read `CLAUDE.md`, the status table in `docs/release/release-plan.md` (the RC and R6c rows), and the memory files in
   `/Users/rafy/.claude/projects/-Users-rafy-workspace-tlmbench/memory/`.
2. `python3 ci/ledger_check.py`: Done 346, Partial 3, Missing 2, Diverged 1, Unverified 19, Owner pass 18 (389 rows).
3. `git log origin/main..main`: unpushed at the hand-off are one code commit, `280e6ad` (code widgets: a `widget.js`
   written as a module runs; UI tests passed locally, Rust untouched but the host page is embedded in the app crate),
   and docs commits (the rc.4 list, the owner's decisions, the owner's results, this prompt). They go up with your first
   code push.
4. CI was green on `2746c10` (run 46070475645, Linux on its fourth attempt: see "CI that passes without a rerun").

## Where things stand

- **rc.3** (`9ddc1e5`) is a draft pre-release (release run 46013699851, every job green, 17 files). Every gate and the
  hour's soak pass on its release build (`docs/developers/gates.md`, "1.0.0-rc.3"). **GitHub Pages** serves rc.3's
  browser build (deployed by hand from `9ddc1e5`, owner's OK; `pages.yml` otherwise runs only when a release is
  published). Settings now ends with the version (`TelemetryBench 1.0.0-rc.3`).
- **The owner's rc.3 testing:** macOS through 11.3 (`docs/release/test-plan-macos.md`); 12.x and 13.x and the browser
  plan (`docs/release/test-plan-browser.md`: served locally, HTML exports, Pages) are next; Windows to come (`py
  make.py big` for its data); Linux is covered by CI and the install smoke tests (owner, Nov 28).
- **Fixed after rc.3, in rc.4:** a stuck "Reading 0%" on a file read before the core's reply (`67db7ea`, 6.2) and the
  code widget (`280e6ad`, 7.2).
- **Coverage (R6c):** Rust 83.0% (decode 97.3%, live 99.3%, store 98.8%, export 97.2%, core 95.1%, expr 96.1%, plugin
  81.4%, cli 79.9%, app 27.6%, tools/gen 0%); the UI 91.7% of lines (Nov 24). Bugs coverage found, all fixed with tests:
  `644df60`, `868883c`, `1136ae2` (a recipe with another file's channel computed on the longer operand's grid).

## This run: rc.4 (Opus)

The RC row lists it; in order of weight:

1. **The owner's rc.3 Fs and notes** (`test-plan-macos.md`; read them in the file, they're the owner's words):
   - **10.4 F:** Save image (PNG) leaves out Gauges panes and ignores the layout; it should look like the app.
   - **10.3 F:** in an exported single-file HTML, **+ Marker at A** and **+ Range A–B** show and can be clicked but do
     nothing (the viewer edits nothing: hide them there, as other editing controls are, unless the design says otherwise).
   - **11.3:** in the browser build, "Drop here for a new pane" stays visible after dragging a channel from a table; the
     desktop app hides it.
   - **6.2's note:** a channel in a pane header's "+N" overflow can't be removed (no × in the overflow list, no Remove
     on right-click).
   - **7.3:** the widget editor's preview spills off its dialog.
   - **7.1's note:** Range… asks for "min, max" with a comma; the automatic range reads with a dash. Make them agree.
2. **The owner's decisions (Nov 28):** the pane stack's scrollbar always shown when the layout is taller than the
   window (chart gestures unchanged); **Set as limit** on a simple check (one channel against a number) writing that
   channel's limit; the Report showing several sets' results at once (today a dropdown of one; the CLI takes
   `--set a --set b`); a recipe saved for an import profile or for any file with its channels computed for every open
   tab it applies to (5.3); the manual's browser chapter as the one complete list of what the browser builds don't do
   (move `docs/post-v1.md`'s browser items into it, item by item, marked after v1, and link it from the browser test plan).
   Each behaviour change: a test, its ledger row, a `follow-ups.md` note (the Nov 27–28 notes are there already), a
   test-plan item when only a real window shows it.
3. **Stale progress** (found with `67db7ea`, in the RC row): progress before a new group's `group_set` reply is dropped
   (`groupApply`); a tab's first file's own progress is ignored once the tab is a group; `Opened::build` and the wait loop
   in `pyr.rs` return without a final progress when another process built the file.
4. **CI that passes without a rerun** (v1.0.0's final check): the flaky UI tests `t_browserfolder` (the double-click
   after trust opens nothing, no tab and no note: what's left after ruling out a hung worker, the open dedup and
   re-keyed rows is the row being unopenable for a moment after the refresh; confirm, don't guess), `t_descriptor` and
   `t_zones` (under the suite's parallel load); the table's ▲ after ▼ finding its place reset (`t_browseronly`: a query
   rerun after ▼ moved the view? check whether a person can hit it); the fuzz build killed for memory in CI (exit 137
   building `tlmbench-decode` for `fuzz-smoke`: fewer jobs there, as `a42183d` did for the Python build). **CI changes
   need the owner's OK** (`ci/`, the workflows, the image); `justfile` recipes that CI calls count too: ask first.
5. **The six ledger rows not Done** (D-live-09 Diverged; D-gauge-04, D-test-02 Missing; D-cli-12, D-test-04, D-test-05
   Partial): a one-line recommendation each (build in rc.4, or accept for v1 with the reason), then **ask the owner**.
6. **Then the candidate:** gates on the release build (all of them, and the soak, as for rc.3: see Gates below), bump
   to `1.0.0-rc.4` (every manifest; `python3 tools/check_versions.py --tag v1.0.0-rc.4`; the lockfiles by `cargo
   metadata` in the workspace, `crates/web`, `crates/web-parquet` and `python`), its CHANGELOG section, push, CI green,
   **ask the owner before the tag**, then watch `release.yml` and check the draft's files against rc.3's.

**Coverage alongside (Sonnet subagents, tests only):** R6c.3 core, expr, cli, plugin, app/src-tauri, tools/gen;
`docs/developers/coverage.md` has the method and what each crate left. R6c.4 (the UI) after; R6c.5 (the CI job) needs
the owner's OK on its first version. A subagent commits locally and never pushes; you check its commits (tests only, or
a bug fixed with its test), run what it didn't, and push. A coverage build is ~32 GB in `target/llvm-cov-target` and
~50 minutes with one job: tell the subagent to watch the disk and delete it when done.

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
  `git stash`; add files by name; macOS `sed -i ''`; end commits with the attribution line your session's instructions
  give.

## Report when you stop

1. Update the RC and R6c rows of the status table; push as above.
2. Rewrite this prompt for the next run, with your model recommendation.
3. Tell the owner: what changed, bugs found, the ledger counts, questions waiting (each with your recommendation), what
   is left, and the CI result. Then stop.
