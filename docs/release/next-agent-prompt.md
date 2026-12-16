You are continuing TelemetryBench (tlmbench) in `/Users/rafy/workspace/tlmbench`, branch `main`, on the way to v1.0.0.
One agent works at a time: start from a clean `main`, leave a clean `main`. If another Claude session is running in this
repository, agree with it which files each of you touches before you edit.

This prompt is only a hand-off. **Where each step stands is the status table in `docs/release/release-plan.md` (the RC
row holds rc.6's story); what is done is `docs/release/ledger.md`.** If this prompt and those disagree, they win, and you
fix this prompt.

Rewritten Dec 15, night, by the Opus run that tagged rc.9. **rc.9 is out** (a pre-release:
https://github.com/rafyarvelo/tlmbench/releases/tag/v1.0.0-rc.9). **The goal now is the owner's pass of rc.9**: work their
comments into the next rc (or v1.0.0 when a candidate passes; the owner tags that). **Recommended model: Opus**; Sonnet
subagents for small UI items, one at a time.

## Where things stand (Dec 15, night)

- **rc.9 tagged on `af13586`** and published, the draft checked (18 files as rc.8, SHA256SUMS, attestations, licences,
  the manual in the app). CI green on all three OSes for `af13586` with no rerun.
- **Every gate passed** on the release build of `af13586`, display latency (D-live-10) and the 15 min soak included
  (`docs/developers/gates.md`, "1.0.0-rc.9", with the soak's seven runs). Two things learnt, both fixed in the gates,
  neither in the app: the owner's settings held a layout saved for gate 2's file, three tables that swept at 20 fps
  (gate 2 now sets it aside); gate 3's sender scheduled on the raw clock, which drifted 1.2 ms a minute from the system
  clock the latency is timed on (it now uses the system clock with a stamp; gate 3 reports latency by minute and the
  page's clock gap).
- **Committed, not pushed** (docs only; they go with the next code push): rc.9's gate results, this hand-off, the RC
  row, rc.9's changelog entries for the reopening note and the sender's clock (already in the published notes), a
  follow-up for the design's Sessions section.
- **The soak needs room:** about 2 GB a minute on the internal disk (15 min: ~30 GB free at the start); delete
  `~/Library/Caches/tlmbench/live/{live-*,raw-*}` after it, and restore the owner's settings if a gate wrote them.
  Spotlight may index the build and the scratch afterwards: let it settle before a timed gate. The first `just gate` run
  right after `just gen-gate` writes its file can miss one long frame; run it again on the settled file.

## Open, in this order

1. **The owner's rc.9 pass, as comments come** (`docs/release/test-plan-macos.md`, the quick sheet, the Windows copy):
   - Copy each result into the test plan by item number, committed as the owner's (`--author "Rafy <…>"`, the address in
     `git log`).
   - Fix every F, most serious first, each with a test that fails without the fix; add it to `app/ui/tests/README.md`.
     A decision gets recorded (`docs/follow-ups.md`, a memory file); a new idea goes to `docs/post-v1.md`.
   - Where a comment is a design question, give a short recommendation and ask.
2. **The next rc** (`docs/developers/releasing.md`, steps 1 to 3) when the owner's Fs are fixed: as for rc.9, the agent
   tags and publishes it once CI is green with no rerun and the gates pass; a failing gate or release job stops it.
   **v1.0.0 stays the owner's tag** (it publishes to PyPI).
3. Between comments, the two Partials the owner wants before v1: **S4.2-17** (wide tables: 773 channels × 100,000 rows
   at 60 rows a frame misses 17% of frames, p95 49 ms; measure with `python3 ci/perf_app.py table --file … --zoom all`)
   and **D-cli-04 / D-perf-03** (three check rows over 10 GB are about two plain reads, the bar is one).
4. Asked by the owner Dec 15, not decided: the folder export's 250 MB budget is fixed in the app's dialog (the CLI's
   `--budget` takes any size); a one-file export's limit has no maximum. If they want the folder budget in the dialog,
   ask whether v1 or post-v1.
- **Still after v1 in a browser tab** (the manual's chapter 18 list): several files, events, rules and checks, saved
  layouts, a folder's recipes and sets, a phone layout.
- **Measuring coverage:** delete `target/llvm-cov-target` first (leftover binaries count a file twice). Timing tests can
  fail under its load.
- **Machine:** 8 GB Mac; `export PATH="/opt/homebrew/bin:$HOME/.cargo/bin:$PATH" CARGO_INCREMENTAL=0
  CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2`. The local `target/release/tlmbench-app` and the bundle are current as of
  `af13586` (a release app rebuild after a UI change: `cd app/src-tauri && cargo tauri build --no-bundle`, ~6 min; after a
  Cargo feature change, ~15 min). `run.sh` needs Homebrew's PATH (GNU timeout).
- **Scope is frozen (owner, Dec 1)** with the owner's later additions; new ideas go to `docs/post-v1.md`.

## Next

The "Open, in this order" list above. Also:

- After rc.9's pass: the next rc for its Fs (the agent may tag and publish it once its gates pass), or v1.0.0 when a
  candidate passes (the owner tags that).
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
