You are continuing TelemetryBench (tlmbench) in `/Users/rafy/workspace/tlmbench`, branch `main`, on the way to v1.0.0.
One agent works at a time: start from a clean `main`, leave a clean `main`. If another Claude session is running in this
repository, agree with it which files each of you touches before you edit.

This prompt is only a hand-off. **Where each step stands is the status table in `docs/release/release-plan.md` (the RC
row holds rc.6's story); what is done is `docs/release/ledger.md`.** If this prompt and those disagree, they win, and you
fix this prompt.

Rewritten Dec 17 by the Opus run that tagged rc.10. **rc.10 is out, the last RC** (a pre-release:
https://github.com/rafyarvelo/tlmbench/releases/tag/v1.0.0-rc.10). **The goal now is v1.0.0**, after the owner tries
rc.10. Bigger ideas still go to `docs/post-v1.md`. **Recommended model: Opus** (release work and gates); Sonnet
subagents for small UI items, one at a time.

## Dec 21: 1.0.0 on `main`, not tagged

The owner's rc.11 macOS pass (computer use, Dec 21) found five things; all are fixed on `main` with tests, and the
version is `1.0.0` (CHANGELOG `## 1.0.0`). The owner: "do whatever you need to go to full v1.0.0 release, I'm done
testing on other OS'", and pushing to `main` without a PR is allowed for this. **The `v1.0.0` tag waits for the owner's
word** (it publishes to PyPI and the Docker image's `:latest`). Before it: CI green on `main` with no rerun, the release
workflow run by hand green (the dry run in place of an rc tag), and `v1-signoff.md`'s open items (the gates on the Mac's
release build, PyPI's trusted publisher, R8's delete list after the design doc takes `follow-ups.md`).

## Dec 20: rc.11 prepared on PR #1, not tagged

The owner's asks of Dec 20 went into one PR (#1, branch `claude/release-checklist-v1-rvnadm`): the v1.0.0 sign-off list
(`docs/release/v1-signoff.md`, start there), wasmtime 50.0.5 for three advisories in rc.10's 50.0.4, the decoder plugin
guide, the stress generator and its six fixes, two CI recipes (`release-docs`, `decoder-examples`), and the test plan's
runner (`just testplan-runner mac`, `test-plan-auto.toml`, `mac-at-the-machine.md`). The version is `1.0.0-rc.11`.
**Don't tag rc.11 until the owner says so** (owner: "don't tag until after we setup automated testing"). Left before
the tag: CI green on the PR with no rerun, the PR merged, every gate on the Mac's release build, and the macOS pass of
`mac-at-the-machine.md` (by the owner, or by computer use with them).

## Where things stood (Dec 17)

- **`v1.0.0-rc.10` is `f8be266`** (CI green on all three OSes and the wheels with no rerun; release run 49991342061
  green first time; every gate passed once, none repeated: `docs/developers/gates.md`, "1.0.0-rc.10"). `main` has
  only docs commits after it. Ledger 429 rows: Done 407, Partial 1 (D-cli-12: PyPI at v1.0.0), Owner pass 21.
- **Signed off as is for v1 (owner, Dec 16):** S4.2-17 (773-channel table scroll: 3 to 5 of ~355 frames missed at 60
  rows a frame) and D-cli-04/D-perf-03 (10 GB cold, three rows 6.0 to 6.25 s against a 3.7 s plain read). 15.18 keeps
  the shared gutter; the default line width stays Normal (Thick is opt-in).
- **Gates on this Mac:** the owner's settings and cache are used, so back up
  `~/Library/Application Support/io.github.rafyarvelo.tlmbench/settings.json` and restore it after. The soak writes
  ~2 GB a minute (15 min: ~30 GB free at the start); delete `~/Library/Caches/tlmbench/live/{live-*,raw-*}` after. Let
  Spotlight settle before a timed gate; the first `just gate` right after `just gen-gate` can miss one long frame (run it
  again on the settled file). Run the UI suite under `caffeinate -d -i`.

## Open, in this order

1. **The owner's rc.10 results** as they come (`docs/release/test-plan-macos.md`, the quick sheet, the Windows copy):
   copy each in by item number, committed as the owner's (`--author "Rafy <…>"`, the address in `git log`); fix every
   F, most serious first. A risky fix means another rc (the owner's call; the agent may tag rc.11+ as rc.9 and rc.10
   were: releasing.md steps 1 to 3, CI green with no rerun, every gate, the draft checked).
2. **v1.0.0 is the owner's tag** (it publishes to PyPI). Prepare it: the CHANGELOG's `## 1.0.0`, the version, the ledger
   with no Partial the owner hasn't signed off, R8 (the design doc is synced: "Final sync (Dec 17, 2026)", done by the agent at the owner's word; then the delete list) and R9; the
   gates as above; then hand it to the owner with what to read in the draft (releasing.md step 7) before they publish.
- **Still after v1 in a browser tab** (the manual's chapter 18 list): several files, events, rules and checks, saved
  layouts, a folder's recipes and sets, a phone layout.
- **Measuring coverage:** delete `target/llvm-cov-target` first (leftover binaries count a file twice). Timing tests can
  fail under its load.
- **Machine:** 8 GB Mac; `export PATH="/opt/homebrew/bin:$HOME/.cargo/bin:$PATH" CARGO_INCREMENTAL=0
  CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2`. The local `target/release/tlmbench-app` and the bundle are current as of
  `f8be266` (rc.10) (a release app rebuild after a UI change: `cd app/src-tauri && cargo tauri build --no-bundle`, ~6 min; after a
  Cargo feature change, ~15 min). `run.sh` needs Homebrew's PATH (GNU timeout).
- **Scope is frozen (owner, Dec 1)** with the owner's later additions (the Dec 15–16 findings above are in v1); new ideas go to `docs/post-v1.md`.

## Next

The "Open, in this order" list above. Also:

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
