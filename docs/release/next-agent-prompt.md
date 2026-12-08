You are continuing TelemetryBench (tlmbench) in `/Users/rafy/workspace/tlmbench`, branch `main`, on the way to v1.0.0.
One agent works at a time: start from a clean `main`, leave a clean `main`. If another Claude session is running in this
repository, agree with it which files each of you touches before you edit.

This prompt is only a hand-off. **Where each step stands is the status table in `docs/release/release-plan.md` (the RC
row holds rc.6's story); what is done is `docs/release/ledger.md`.** If this prompt and those disagree, they win, and you
fix this prompt.

Written Dec 6 after the Opus run that built the whole rc.6 work list on `main` (untagged; tags stay the owner's).
**Recommended model: Opus** for the gates and any F from the owner's checkout, **Sonnet** for routine runs of the
checklist, with **Sonnet subagents** for routine work, one at a time (Dec 2: agents in parallel ran out the usage limit).

## Where things stand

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
  draft stays unpublished (the owner may delete it). The owner tests rc.7 from Friday. Open: the licence audit (IBM
  Plex fonts and the Svelte runtime are bundled but in neither THIRD_PARTY_LICENSES.md nor the SBOM; OFL.txt doesn't
  ship), asked Dec 8.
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

1. If the release run (47736688647) failed, fix it (cause first); if green, the draft pre-release waits for the owner.
2. **Owner's rc.6 checklist** (test plan section 14 is the full list; these need eyes, on the rc.6 installer):
   - Save the view as an image with the layout scrolled halfway: every pane's chart is in the PNG, and the view is
     where it was afterwards.
   - Open `flight.mat` (`tools/testdata/make.py`): the import dialog's look, "600 samples · 4 arrays · MAT file", a
     left-out array greyed with its length.
   - One pane each in a row and in a grid: the width grips; Gauges and Values panes' height grips.
   - The table band; Open together's import dialog; File › Exit on Windows.
   - A folder with `.tlmbench/channels.toml` (`examples/recordings`): its limits and labels show, Use mine instead.
3. Time **One pane each on `wide/wide-58M.bin`** (773 panes) on the release build (not done Dec 6): far panes ask no
   views (`t_farpanes`), but their DOM is still built; add placeholders only if it is slow (over ~1 s).
4. **Owner, Dec 6 night:** D-live-10 accepted for now (stays Partial with the measured figures); the soak's hour is
   to run, but the external drive (Rafy_128) is a microSD card on a USB 2.0 hub, ~14 MB/s even empty: it needs a
   USB 3 SSD with ~120 GB (`TMPDIR` and `TLMBENCH_CACHE` on it). Its rebuildable build folders were cleared.
5. The owner's results as they come: commit them as theirs; fix Fs with tests that fail without the fix.
5. Owner pass rows (21) close with the owner's sign-off; then R8 (the owner syncs `docs/design.md` from
   `follow-ups.md`; the delete list) and R9.
6. **Watch:** Explorer isn't virtualised (8,000 files at the top level ~0.7 s on the Mac); fix only if reported.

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
