You are continuing TelemetryBench (tlmbench) in `/Users/rafy/workspace/tlmbench`, branch `main`, on the way to v1.0.0.
One agent works at a time: start from a clean `main`, leave a clean `main`. If another Claude session is running in this
repository, agree with it which files each of you touches before you edit.

This prompt is only a hand-off. **Where each step stands is the status table in `docs/release/release-plan.md` (the RC
row holds rc.6's story); what is done is `docs/release/ledger.md`.** If this prompt and those disagree, they win, and you
fix this prompt.

Rewritten Dec 14, night, by the Opus run that built the browser-only gaps. **The goal now is rc.9:** the owner is testing
a local release build of `main` on macOS (and rc.8 on Windows) and will send comments; work them into rc.9 and get
`main` ready for the owner to tag it. **Recommended model: Opus**; Sonnet subagents for small UI items, one at a time.

## Where things stand (Dec 14, night)

- **CI green on all three OSes for `612dd11`** (run 49403994560; macOS on a rerun, as GitHub's hosted macOS runners
  were short and cancelled the first try): the browser-only import dialog (D-brow-12), derived channels (D-brow-14) and
  scale, offset and missing values (D-brow-15) in the page's core (`crates/web/src/derive.rs`; recipes kept in
  localStorage), with `t_browserderive`; a folder's `channels.toml` (D-brow-13) already worked. Ledger: Done 397,
  Partial 4, Missing 0 (422 rows).
- **Committed, not pushed** (docs only; they go with the next code push): this hand-off and the RC row, the macOS quick
  sheet, and a post-v1 note on a PDF report (owner, Dec 14: from the app and the CLI, so the core writes it).
- **The owner's build:** `target/release/bundle/macos/TelemetryBench.app`, made Dec 14 night from `612dd11` with
  `tauri.release.conf.json` (the CLI and a fresh manual PDF inside; it still says 1.0.0-rc.8). Installed over rc.8 with
  `ditto`. Rebuild it the same way after fixes if the owner wants to retest: `just manual`, `cargo build --release
  --locked -p tlmbench`, copy it to `app/src-tauri/binaries/tlmbench-<host>`, then `cd app/src-tauri && cargo tauri
  build --bundles app --config tauri.release.conf.json` (delete `plugins/*/target` first: they get bundled).
- **The owner's checklist:** `docs/release/test-plan-macos-quick.md`, the 70 open items of `test-plan-macos.md` in
  sessions, one line each, with the item numbers. Test files are made in `~/tlmbench-testdata` (`many/`,
  `flights/flight-w.csv`, `extras/channels.toml`, `ro.dmg`, `check-cli.sh`, which runs 12.1 to 12.4 and writes
  `other/flight-1.mat`, a MAT v7.3 file for 15.19). The agent ran `check-cli.sh` on this build: 12.1 to 12.4 pass (the
  owner may still run it on the installed copy).

## Open, in this order

1. **The owner's comments, as they come** (the quick sheet, chat, or `test-plan-windows.md` for rc.8 on Windows):
   - Copy each result into `test-plan-macos.md` (or the Windows copy) by item number, committed as the owner's
     (`--author "Rafy <…>"`, the address in `git log`), with the quick sheet's own lines as they wrote them.
   - Fix every F, most serious first, each with a test that fails without the fix (a UI test in `app/ui/tests`, a Rust
     test, or both); add the test to `app/ui/tests/README.md`. A note that is a decision gets recorded
     (`docs/follow-ups.md` for the design doc, a memory file); a new idea goes to `docs/post-v1.md`, not into rc.9.
   - Where a comment is a design question, give a short recommendation and ask; don't decide for the owner.
   - Rebuild the local app (above) when the owner wants to retest a fix.
2. **rc.9 ready to tag** (`docs/developers/releasing.md`, steps 1 to 3): `main` green on all three CI jobs with no
   rerun on the commit to tag (a macOS job GitHub cancels for capacity is re-run, then a new push makes the clean
   run); `CHANGELOG.md`'s Unreleased becomes `## 1.0.0-rc.9`; the version moves to `1.0.0-rc.9` everywhere (`just
   versions` checks; `python3 tools/third_party.py` for the SBOM and licence copies; `just lint`); the release
   candidate's gates (`docs/developers/gates.md`) on a release build of that commit, reports read, not just exit codes.
   **When the gates pass, the agent tags and publishes rc.9 itself** (owner, Dec 14): push `v1.0.0-rc.9` with the
   gh helper, watch `release.yml` to the end (build, smoke tests, the drafted pre-release), check the draft as
   releasing.md step 7 says (every installer, the CLI archives, `SHA256SUMS`, attestations, the licences, the manual in
   the app), then publish it as a pre-release and tell the owner the link. A gate or a release job that fails stops
   it: fix it and start again from a new commit; never weaken a gate or re-tag a commit. The same holds for a later rc
   (rc.10…). **v1.0.0 stays the owner's tag** (it publishes to PyPI) unless the owner says otherwise.
3. Between comments, the two Partials the owner wants before v1 (not rc.9 blockers unless the owner says so):
   **S4.2-17** (wide tables: 773 channels × 100,000 rows at 60 rows a frame misses 17% of frames, p95 49 ms; columns are
   already windowed; next: what a read's render costs, `contain` on `.trw`, measure on the release app with
   `python3 ci/perf_app.py table --file … --zoom all`) and **D-cli-04 / D-perf-03** (three check rows over 10 GB are
   about two plain reads, the bar is one). S5.4-12 (Gauges) is Done by the owner's call; further work there is polish.
- **Still after v1 in a browser tab** (the manual's chapter 18 list): several files, events, rules and checks, saved
  layouts, a folder's recipes and sets, a phone layout.
- **Measuring coverage:** delete `target/llvm-cov-target` first (leftover binaries count a file twice). Timing tests can
  fail under its load.
- **Machine:** 8 GB Mac; `export PATH="/opt/homebrew/bin:$HOME/.cargo/bin:$PATH" CARGO_INCREMENTAL=0
  CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2`. The local `target/release/tlmbench-app` and the bundle are current as of
  `612dd11` (a release app rebuild after a UI change: `cd app/src-tauri && cargo tauri build --no-bundle`, ~6 min; after a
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
