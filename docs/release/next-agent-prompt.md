You are continuing TelemetryBench (tlmbench) in `/Users/rafy/workspace/tlmbench`, branch `main`, on the way to v1.0.0.
One agent works at a time: start from a clean `main`, leave a clean `main`. If another Claude session is running in this
repository, agree with it which files each of you touches before you edit.

This prompt is only a hand-off. **Where each step stands is the status table in `docs/release/release-plan.md` (the RC
row holds rc.6's story); what is done is `docs/release/ledger.md`.** If this prompt and those disagree, they win, and you
fix this prompt.

Rewritten Dec 14, afternoon, by the Opus run after the Dec 13 hand-off (merged check pass, recent folders, the Linux
CI race, the first perf work on S5.4-12 and S4.2-17). The owner is testing rc.8 on Windows: work through the list below
without asking, except where it says to. **Recommended model: Opus** (S5.4-12 needs a rework of how Gauges cards update,
measured on the release app); Sonnet subagents for small UI items, one at a time.

## Where things stand (Dec 14)

- **Pushed and CI green on all three OSes for `c95a35b`** (49281445672): the owner's rc.8 macOS notes (one tab for laid-out
  files, the checks badge, One pane each in the selection bar), a shortcut pressed while the window starts is held and
  run once the app is in (`6d8e21b`: the cause of Linux CI's `t_resetreal` and of `t_exportreal`'s retries; `t_startkeys`
  fails without it), arrows on a focused grip only resize (`402479f`, owner's 15.2), recent folders on the start page
  (`867dcf4`), and the merged check pass (`c95a35b`).
- **Pushed after that** (`71f643f`..`5e50e22`, run 49339207555: Windows and Linux green; the macOS job never got a hosted
  runner, so re-run it): Derive… in the selection bar is the ƒ of Explorer's header (owner, Dec 14); plugin tests load a
  copy of their plugin of their own (a dlopen "no such file" race between nextest's processes); check results read back
  from the cache exactly (serde_json `float_roundtrip`: a When's 12497.300000000001 s came back 12497.3 s); ledger numbers.
- **The merged check pass is kept and done** (owner's 25% bar): 10 GB on the internal SSD, evicted, fresh cache, against
  the same build with the sweep off: three rows 7.2 s (19.3 to 20.0 s), one rule 6.3 s (11.2 s); reports byte for byte
  the same. Rows that read across chunks (rolling windows, filters) still run whole: the live path's warm-up changes the
  last digits of rolling sums, so only stateless rows are swept. It also fixed a quadratic When (a When that flips every
  few samples took minutes, whole run and live). D-cli-04/D-perf-03 stay Partial: three rows are about two plain reads.
- **Committed now, not pushed until the UI suite passes** (see the RC row): Gauges script per card cut (`valueMap` no
  longer finds the channel by name; `patch` compares fields instead of JSON; cards contained; the gate reports the pane's
  pass and the build), with a `t_gauges` test.
- **Disk:** `target/debug` on Rafy_128 hit 94 GB and filled the card mid-build (Dec 14); it was deleted and rebuilt (~45 min
  on the card for a full test build). `CARGO_PROFILE_DEV_DEBUG=0` keeps it near 30 GB.

## Open, in this order

1. **Push and CI** if the RC row says the Gauges commit isn't pushed; re-run run 49339207555's macOS job if nothing newer ran.
2. **S5.4-12 (Gauges, owner: before v1).** Release app, Dec 14 (`python3 ci/perf_app.py gauges [--zoom Z]`): zoom 1, 25 cards,
   59 fps, 0.9 ms a frame; zoom 0.5, 60 cards, 48 to 50 fps, 2.6 ms (build 0.64, patch 0.62, the widgets' Svelte and DOM
   ~1.4); all 100 on screen needs zoom 0.2, where WebKit's drawing of the shrunken page holds the frame at 86 to 90 ms
   with 3 ms of script. Budget: 2 ms for 100 (20 µs a card; now ~44 µs in WebKit). Next: a lighter path for what changes
   every frame (needle angle, value text, arc end): e.g. each Widget registers a small updater that writes those
   attributes directly from the plain card, skipping the reactive proxy for them; keep Svelte for structure. Profile
   headless with CDP (`Profiler.start` around `t_perf_gauges`' moving-time phase, an unminified `npx vite build --minify
   false --sourcemap`); Playwright's WebKit crashes on this macOS, so WebKit numbers come from the release app only.
   Whether the 100-on-screen case should be judged at zoom 0.2 is a question for the owner (see report).
3. **S4.2-17 (wide tables, owner: before v1).** Release app, Dec 14: 20 channels 59 fps at 1, 10 and 60 rows a frame;
   773 channels × 100,000 rows (`tlmbench-gen --samples 100000 --channels 773`, `--file`, `--zoom all`): 1 and 10 rows
   59 fps, 60 rows 59 fps median but 17% of frames missed (p95 49 ms), rows read p95 35 ms to render. Columns are already
   windowed (only those in view drawn and read). Next: find what a read's render costs with 773 channels (the reply
   carries only drawn columns?), try `contain` on `.trw` (sticky pinned cells: check they still pin), measure.
4. The owner's rc.8 results as they come, in `docs/release/test-plan-*.md`: commit them as theirs (`--author`), fix each
   F with a test that fails without the fix; notes are decisions, record them. Then R8 and R9.
- **Owner, Dec 14:** four browser-only gaps moved into v1 and are built (`612dd11`, `3db5682`): the import dialog
  (D-brow-12), a folder's `channels.toml` (D-brow-13, already worked), derived channels (D-brow-14) and scale, offset and
  missing values (D-brow-15), in the page's core (`crates/web/src/derive.rs`; recipes kept in localStorage); tests
  `t_browserderive`, `t_browseronly`, `t_browserfolder`. Still after v1 in a tab: the manual's chapter 18 list (several
  files, events, rules and checks, saved layouts, a folder's recipes and sets, a phone layout). S5.4-12 is good enough
  as it is (Done by the owner's call): step 2 above is optional polish, not a v1 blocker.
- **Measuring coverage:** delete `target/llvm-cov-target` first (leftover binaries count a file twice). Timing tests can
  fail under its load.
- **Machine:** 8 GB Mac; `export PATH="/opt/homebrew/bin:$HOME/.cargo/bin:$PATH" CARGO_INCREMENTAL=0
  CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2`. The local `target/release/tlmbench-app` is current as of the Gauges
  commit (a release app rebuild after a UI change: `cd app/src-tauri && cargo tauri build --no-bundle`, ~6 min; after a
  Cargo feature change, ~15 min). `run.sh` needs Homebrew's PATH (GNU timeout).
- **Scope is frozen (owner, Dec 1)** with the owner's later additions; new ideas go to `docs/post-v1.md`.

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
