You are continuing TelemetryBench (tlmbench) in `/Users/rafy/workspace/tlmbench`, branch `main`, on the way to v1.0.0.
One agent works at a time: start from a clean `main`, leave a clean `main`. If another Claude session is running in this
repository, agree with it which files each of you touches before you edit.

This prompt is only a hand-off. **Where each step stands is the status table in `docs/release/release-plan.md` (the RC
row holds rc.6's story); what is done is `docs/release/ledger.md`.** If this prompt and those disagree, they win, and you
fix this prompt.

Rewritten Dec 16 (evening) by the Opus run that built the owner's 1.0.0 findings. **rc.9 is out** (a pre-release:
https://github.com/rafyarvelo/tlmbench/releases/tag/v1.0.0-rc.9). **The goal now is v1.0.0, through an rc.10:** the
findings change what checks compute and which files they run on, so they are risky by item 3 below. Bigger ideas still
go to `docs/post-v1.md`. **Recommended model: Opus** (release work and gates); Sonnet subagents for small UI items, one
at a time.

## Where things stand (Dec 16 evening)

- **`main` is `418bf3d`**, pushed, CI green on all three OSes and the wheels. Since rc.9, all in CHANGELOG's Unreleased:
  layouts for agents (`6fcd894`), the folder export's Size limit (`a03f2f2`), the `changed` table filter (`4475d1f`),
  First only for rules, `longest_gap`/`gaps`/`pct_present` and `first_time`/`last_time` (`4109999`), set file patterns
  as globs (`d052487`), docs (`14f3743`), wide tables (`038b943`), the one-read comparison (`418bf3d`).
- **S4.2-17** (`038b943`, `contain: layout style` on table rows): 773 channels × 100,000 rows at 60 rows a frame misses
  3 to 5 of ~355 frames (bar: 1%), p95 18 to 21 ms, passing in 2 of 4 runs; it was 24 of 311, p95 49 ms. 10 rows a frame
  still has one frame of ~160 ms at ~1.4 s (rc.9 too; cause unknown) and jumps cost one ~85 ms frame. Tried and worse
  in WebKit: rows reused by slot (keyed `(lo+k) % slots`); no change: per-column CSS. Playwright's WebKit crashes on
  this Mac, so `ci/perf_app.py table` on the release app is the only measure.
- **D-cli-04/D-perf-03** (`418bf3d`): `run_check` streams a comparison's left side once when the right side is a
  number, comparing in place and keeping the worst values in the same pass. 10 GB cold (internal SSD, `ci/evict.py`
  first): plain read 3.7 s; three rows 6.0 to 6.25 s (were 11.4 to 12.1); the summary row 4.9 s (was 10.1). The bar is
  about one read; the rest is the element-wise sweep's expression cost.
- **Gates on this Mac:** the owner's settings and cache are used, so back up
  `~/Library/Application Support/io.github.rafyarvelo.tlmbench/settings.json` and restore it after. The soak writes
  ~2 GB a minute (15 min: ~30 GB free at the start); delete `~/Library/Caches/tlmbench/live/{live-*,raw-*}` after. Let
  Spotlight settle before a timed gate; the first `just gate` right after `just gen-gate` can miss one long frame (run it
  again on the settled file). Run the UI suite under `caffeinate -d -i`.
- **Perf data left to delete** (the owner's call; a safety check stops the agent removing a folder at a drive's top
  level): `~/tlmperf` (10 GB) and `/Volumes/Rafy_128/perfdata` (309 MB).

## Open, in this order

1. **The owner's answers** (asked in chat Dec 16): whether S4.2-17 and D-cli-04/D-perf-03 get more work before rc.10 or
   are signed off as they stand (recommendation: sign off both; the remaining costs are one long frame on a jump and
   the expression sweep), and 15.18 (recommendation: keep the shared gutter). Then the owner's rc.9 test results as
   they come (`docs/release/test-plan-macos.md`, the quick sheet, the Windows copy): copy each in by item number,
   committed as the owner's (`--author "Rafy <…>"`, the address in `git log`); fix every F, most serious first.
2. **rc.10** as rc.9 was (`docs/developers/releasing.md` steps 1 to 3; the agent tags and publishes it, owner Dec 14):
   CHANGELOG's Unreleased becomes `## 1.0.0-rc.10`, `just versions`, CI green with no rerun, every gate on its release
   build (reports read, every run recorded in `gates.md`), the draft checked. A failing gate or release job stops it:
   find the cause, fix it on a new commit, never weaken a gate or re-tag. Then the owner tries rc.10.
3. **v1.0.0 is the owner's tag** (it publishes to PyPI). Prepare it: the CHANGELOG's `## 1.0.0`, the version, the ledger
   with no Partial the owner hasn't signed off, R8 (the owner syncs `docs/design.md` from `follow-ups.md`) and R9; the
   gates as above; then hand it to the owner with what to read in the draft (releasing.md step 7) before they publish.
- **Still after v1 in a browser tab** (the manual's chapter 18 list): several files, events, rules and checks, saved
  layouts, a folder's recipes and sets, a phone layout.
- **Measuring coverage:** delete `target/llvm-cov-target` first (leftover binaries count a file twice). Timing tests can
  fail under its load.
- **Machine:** 8 GB Mac; `export PATH="/opt/homebrew/bin:$HOME/.cargo/bin:$PATH" CARGO_INCREMENTAL=0
  CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2`. The local `target/release/tlmbench-app` and the bundle are current as of
  `038b943` (rebuild for rc.10) (a release app rebuild after a UI change: `cd app/src-tauri && cargo tauri build --no-bundle`, ~6 min; after a
  Cargo feature change, ~15 min). `run.sh` needs Homebrew's PATH (GNU timeout).
- **Scope is frozen (owner, Dec 1)** with the owner's later additions (the Dec 15–16 findings above are in v1); new ideas go to `docs/post-v1.md`.

## Next

The "Open, in this order" list above. Also:

- If the owner's pass of rc.10 finds Fs: fix them; a risky fix means another rc.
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
