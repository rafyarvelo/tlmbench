You are continuing TelemetryBench (tlmbench) in `/Users/rafy/workspace/tlmbench`, branch `main`, on the way to v1.0.0.
One agent works at a time: start from a clean `main`, leave a clean `main`. If another Claude session is running in this
repository, agree with it which files each of you touches before you edit.

This prompt is only a hand-off. **Where each step stands is the status table in `docs/release/release-plan.md` (the RC
row holds rc.6's story); what is done is `docs/release/ledger.md`.** If this prompt and those disagree, they win, and you
fix this prompt.

Rewritten Dec 16 by the Opus run that tagged rc.9. **rc.9 is out** (a pre-release:
https://github.com/rafyarvelo/tlmbench/releases/tag/v1.0.0-rc.9). **The goal now is v1.0.0:** the owner's small findings
from Dec 15–16 (below, and more to come in chat) go in, then the gates, then the owner tags v1.0.0 (an rc.10 first only
if the changes are risky, as item 3 defines). The owner
placed these findings in v1 (Dec 16: "pick up all these little findings and get them in for a 1.0.0 release"); bigger
ideas still go to `docs/post-v1.md`. **Recommended model: Opus**; Sonnet subagents for small UI items, one at a time.

## Where things stand (Dec 16)

- **rc.9 tagged on `af13586`** and published, the draft checked. Every gate passed on its release build, display
  latency (D-live-10) and the 15 min soak included (`docs/developers/gates.md`, "1.0.0-rc.9").
- **`main` is `f9c95b0`, CI green on all three OSes**, with two owner items done since rc.9 (CHANGELOG's Unreleased):
  a layout's tab leads with the layout's name (the file's is smaller and cut first), and ⋯ › **Every pane as ▸**
  (Chart and values, Values, Gauges, Stats, Spectrum, Checks; not XY) for every pane with channels, with Charts / Tables /
  Both bringing back panes that all share one of those views. Both are in `docs/follow-ups.md` for the design.
- **Gates on this Mac:** the owner's settings and cache are used, so back up
  `~/Library/Application Support/io.github.rafyarvelo.tlmbench/settings.json` and restore it after. The soak writes
  ~2 GB a minute (15 min: ~30 GB free at the start); delete `~/Library/Caches/tlmbench/live/{live-*,raw-*}` after. Let
  Spotlight settle before a timed gate; the first `just gate` right after `just gen-gate` can miss one long frame (run it
  again on the settled file). Run the UI suite under `caffeinate -d -i`: on Dec 16 a sleep mid-run failed five tests
  at ~900 s each.

## Open, in this order

1. **The owner's findings for 1.0.0** (Dec 15–16; each with a test that fails without it, a CHANGELOG Unreleased line,
   the manual where it says how, `docs/follow-ups.md` for the design; ask the owner where a line says "ask"):
   - **Layouts for agents.** The `views/*.tlmview.json` format isn't in `docs/reference/config.md` (it's read by the UI,
     `app/ui/src/workspaces.ts`, so `tools/reference_config.py` doesn't see it): add a section by hand (schema, name, by,
     panes: channels by name, view, beside, heights, column shares, table widths, sort and filters, XY, Gauges, Stats),
     with the examples in `examples/recordings/.tlmbench/views/`; say that `tlmbench validate --sample <file>` notes a
     layout's channels a file lacks. Add a layout prompt to `docs/developers/agents.md`. Check the two can't drift (a
     test that every key `workspaces.ts` reads is in the section, or generate it).
   - **The folder export's budget in the app.** Export to HTML's dialog has a Size limit for One file but none for a
     Folder (250 MB fixed; the CLI's `--budget` takes any size): add one, saved in settings like the one-file limit.
   - **First only for rules.** A rule marks every stretch where its condition holds; the owner wants to mark only the
     first. Today's workaround is `cond && cumsum(cond && !prev(cond)) <= 1` (tested on flight-1: 43 events to 1). Add
     a **First only** option to a rule (editor, TOML key, `tlmbench check`, the reference, the manual's chapter 8).
   - **Dropout quality.** Checks can find gaps with `max(delta(time)) < 0.05` and `occurrences(delta(time) > 0.05)`,
     but only where the file's time column is named `time` (a CSV); confirm whether expressions can read time in every
     format (a fixed-rate `.tlm`, Parquet, HDF5) and, if not, give them a time variable. Then a dropout check preset
     (longest gap, gap count, % present via `count(x) / count(time)`) in the Lists editor or as a function such as
     `longest_gap(x)`; ask the owner which. `duration(cond)` counts sample time, not the hole: say so in the manual.
   - **Duplicates in tables.** The table filter has no "changed" condition; the workaround is a Derive of `delta(x)`
     filtered `!= 0`. Ask the owner which case they meant (held repeats of a slow channel, rows where a value changes, or
     repeated timestamps in the file) before building a `changed` filter condition.
   - **Sets that apply only to some files of a folder.** The owner: running check sets on a folder seems to need every
     set to apply to every file, so a folder of mixed recordings fills the Report grid and `tlmbench check` with "Can't
     run". Today a set's `runs_on_any_file` (the editor's **Run on every file with these channels**) only hides files
     where nothing can run in the app's panel; a folder run, the Report grid and `tlmbench check` still run every set on
     every file. Two parts:
     - A set names the files it is for: a key in its TOML (e.g. `files = ["flight-*.csv", "bench-*"]`, matched on the
       file's name, or its path under the folder), a field in the set editor ("Only files named …"), honoured
       everywhere a set runs: the panel, a folder run, the Report grid and its pass rates, `tlmbench check` (with
       `--allow-cant-run` still for real missing channels), `--watch`, live checks, exports' check tiles. A file that
       doesn't match isn't counted, not "Can't run": the grid shows it empty or as "not for this file", and pass rates
       are over the files the set is for. The config reference, `tlmbench validate` (a pattern that matches no file of
       `--sample`'s folder is worth a note) and the manual's chapter 8.
     - A folder run with **Run on every file with these channels** set skips the files where none of the set's checks can
       run, as the panel already does, instead of a column of "Can't run".
     **Ask the owner first:** globs (`flight-*.csv`, familiar; recommended) or regular expressions (more power, harder
     to write), or globs with an opt-in regex form (`re:^flight-\d+`); and whether matching is on the file name only or
     the path under the folder (recommended: the name, with a `/` in the pattern meaning the path).
   - **The owner's rc.9 test results, as they come** (`docs/release/test-plan-macos.md`, the quick sheet, the Windows
     copy): copy each result in by item number, committed as the owner's (`--author "Rafy <…>"`, the address in
     `git log`); fix every F, most serious first.
   - **More to come:** the owner said they'll have more. Add each to this list as it arrives; ask only where the design
     is open (a short recommendation, then the question).
2. **The two Partials the owner wants before v1:** **S4.2-17** (wide tables: 773 channels × 100,000 rows at 60 rows a
   frame misses 17% of frames, p95 49 ms; measure with `python3 ci/perf_app.py table --file … --zoom all`) and
   **D-cli-04 / D-perf-03** (three check rows over 10 GB are about two plain reads, the bar is one). Still waiting for
   the owner: 15.18, where the recommendation is to keep the shared gutter.
3. **Straight to v1.0.0, unless the changes are risky** (owner, Dec 16: "I don't know if an rc.10 is necessary unless
   the changes are risky, maybe just go straight to v1"). When the list above is done, decide and tell the owner which,
   with the reason:
   - **Risky, so rc.10 first:** a change to what a check, rule or recipe computes, or to which files they run on (the
     per-set file patterns, First only, a time variable in expressions); to how files are read, cached or exported; to
     the release workflow, the installers or the version tooling; or anything a gate measures. Then rc.10 as rc.9 was
     (`docs/developers/releasing.md` steps 1 to 3; the agent tags and publishes it, owner Dec 14), the owner tries it,
     then v1.0.0.
   - **Not risky, so v1.0.0 directly:** the UI, its copy, the docs and the reference, and settings that only remember a
     choice (the folder budget field).
   Either way the commit to tag gets everything an rc does: CHANGELOG's Unreleased becomes the release's section, the
   version moves everywhere (`just versions`), CI green with no rerun, every gate on its release build (reports read,
   every run recorded in `gates.md`). A failing gate or release job stops it: find the cause, fix it on a new commit,
   never weaken a gate or re-tag.
4. **v1.0.0 is the owner's tag** (it publishes to PyPI). Prepare it: the CHANGELOG's `## 1.0.0`, the version, the ledger
   with no Partial the owner hasn't signed off, R8 (the owner syncs `docs/design.md` from `follow-ups.md`) and R9; the
   gates as above; then hand it to the owner with what to read in the draft (releasing.md step 7) before they publish.
- **Still after v1 in a browser tab** (the manual's chapter 18 list): several files, events, rules and checks, saved
  layouts, a folder's recipes and sets, a phone layout.
- **Measuring coverage:** delete `target/llvm-cov-target` first (leftover binaries count a file twice). Timing tests can
  fail under its load.
- **Machine:** 8 GB Mac; `export PATH="/opt/homebrew/bin:$HOME/.cargo/bin:$PATH" CARGO_INCREMENTAL=0
  CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2`. The local `target/release/tlmbench-app` and the bundle are current as of
  `af13586` (not `f9c95b0`) (a release app rebuild after a UI change: `cd app/src-tauri && cargo tauri build --no-bundle`, ~6 min; after a
  Cargo feature change, ~15 min). `run.sh` needs Homebrew's PATH (GNU timeout).
- **Scope is frozen (owner, Dec 1)** with the owner's later additions (the Dec 15–16 findings above are in v1); new ideas go to `docs/post-v1.md`.

## Next

The "Open, in this order" list above. Also:

- If an rc.10 was made and the owner's pass of it finds Fs: fix them and decide again as item 3 says.
- Owner pass rows close with the owner's sign-off.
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
