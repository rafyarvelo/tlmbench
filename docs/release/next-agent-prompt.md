You are continuing TelemetryBench (tlmbench) in `/Users/rafy/workspace/tlmbench`, branch `main`, on the way to v1.0.0.
One agent works at a time: start from a clean `main`, leave a clean `main`. If another Claude session is running in this
repository, agree with it which files each of you touches before you edit.

This prompt is only a hand-off. **Where each step stands is the status table in `docs/release/release-plan.md` (the RC
row holds rc.5's story); what is done is `docs/release/ledger.md`.** If this prompt and those disagree, they win, and you
fix this prompt.

Written Dec 3 after the Opus run that tagged and published `v1.0.0-rc.5` (on `9dc0bc2`) and fixed the owner's first rc.5
notes on `main`. **Don't push until the owner OKs it (Dec 3)**: the local commits ahead of `origin/main` wait for that. **Recommended model: Opus**, with **Sonnet subagents** for routine work, run **one at a time** (owner,
Dec 2: agents in parallel ran out the usage limit).

## Where things stand

- **Scope is frozen (owner, Dec 1).** rc.5 is the v1.0.0 candidate: if the owner's test pass finds nothing critical, its
  build becomes v1.0.0. New ideas go to `docs/post-v1.md`; only Fs from testing get fixed (small non-critical ones too;
  ask when unsure). Windows ships unsigned (SignPath declined; reapply after v1).
- **rc.5** is a published pre-release, CI and release run green. **`main` is ahead of it** with the owner's Dec 3 fixes
  (see the RC row); they reach the owner in the next build. CI ran on each push; check the last run is green.
- **The owner's test pass on rc.5 hasn't started.** The plan: `docs/release/test-plan-windows.md` section 14 (new in rc.5)
  first, then on from 6.3. `tools/testdata/make.py` writes `wide/wide-58M.bin` (773 f64 channels, the rc.4 slow file's
  shape) and `make.py wide10g` a 10 GB one.

## Progress of the Dec 5 run (Opus; kept current in case the run stops mid-way)

- Done and committed: item 0 (`bdbc09b`, t_groupreopen), item 2 (`7506690`, t_togetherimport), 7(a) (viewer has no
  Close; t_viewer needs `just viewer` rebuilt to check it), owner F 7.5 (Gauges/Values height grip), HDF5 licence text in
  THIRD_PARTY_LICENSES.md, `just app-shot` stops on a failed build (macOS 13.3 failed on a stale hdf5 CMake cache in
  `target/release/build/hdf5-metno-src-*`, deleted).
- Also committed: item 4 (t_slotcats), item 6 (a)(b)(c) (t_tableband), item 8: arrangements (t_exeach), width grips
  (t_widths), far panes ask no views (t_farpanes; still owed: DOM placeholders for far panes, a release-build timing of
  One pane each on wide-58M.bin).
- In the working tree, committing next: item 1 (CSV time column and descriptor time field as channels, on by default;
  manifest 3), File › Exit (Ctrl+Q) on Windows/Linux (owner F 11.2/14.6), test plan wording (13.2, 14.6, 11.2),
  CHANGELOG "Unreleased (1.0.0-rc.6)".
- Owner, Dec 5 night: cleared to push and watch CI for rc.6 (tags stay the owner's). Watch the 5-hour usage limit.
- Owner asks: bring HDF5/MAT reading into rc.6 (licence was the only concern; it is clear: see the RC row). Waiting
  on the owner's go.

## This run

0. **Owner F (Dec 3), data loss, do first of all:** a tab of 2 files together, with derived channels, exported to HTML;
   the window closed; on reopening the app said something like "layout needs a file" though both files were there, and
   the derived channels were gone. Reproduce: Open together 2 flights, derive a channel in each (this file, and "files
   with this import profile"), export, close the window, reopen. **Update:** the recipes were kept (Recipes and profiles
   listed them); they were "this file" recipes, and the reopened tab of the same two files didn't apply them (with "Any
   file with these channels" they'd have come back). So find (a) why the session's group tab didn't restore (the
   message's path: which file it looked for, a path or member key that changed?), (b) why a member's own-file recipes
   aren't applied when the group reopens (the key a "this file" recipe is kept under vs. the member's key in a group;
   restore and Open together alike). Also (owner): in Recipes and profiles, **Add to this file** did nothing for those
   recipes until the layout was pinned to the top bar, and opening the file alone didn't apply them either: so the
   "this file" key itself may be wrong for a file first opened in a group (check what `fileRecipes` holds after deriving
   in a group, and what the panel's Add to this file needs: a front tab of one file?). Test each: derive in a group,
   reopen alone, reopen together, Add to this file from the panel. And (owner): **Share** of a layout from a tab of
   several files with derived channels loses the recipes: a shared layout must carry (or Share must also write, to
   `recipes/`) every recipe its panes use, so the folder's copy opens with them; check `channels by name` in the
   layout against `name·2` member channels and derived names. Recipes are never lost; a tab that can't restore says which file is missing, by
   name, and offers to open the rest. Tests in t_slots / t_sessions (restore a group with derived channels).
1. **Approved, not built (owner, Dec 3), do first:** a CSV's time column also stays a channel, **on by default**: an
   import setting ("Also keep it as a channel" under Time column in the import dialog, saved with the profile; same
   option for a descriptor's time field). Why: a GPS time column used as the timeline couldn't be picked for Time channel
   alignment, a check or an expression. Today `crates/decode/src/csv.rs` marks it `Kind::Time` and leaves it out of the
   channels (an ISO column needs epoch seconds as its values). Default on changes every CSV's channels: update the Rust
   tests, the CLI and Python golden outputs and the reference pages; caches rebuild. Tests in csv.rs, the import dialog
   (UI), and the browser build (it includes csv.rs).
2. **Owner Fs (Dec 3), Open together with 5 files:** (a) no import dialog for CSVs whose header had no profile (each
   new header should get the dialog, one at a time, before the tab opens, or the files open with detected settings and
   a note offering Import settings…: check the design, ask if unclear); (b) it opened 58 channels in 24 panes,
   bypassing the starter limit (Open together takes at most 8 channels, `d87c865`/`31ff26b`; causes found: `togetherLayout` (app.ts) caps the shared channels at 8
   (`defaultPanes`) but then adds `defaultPanes` for each file's own channels, up to 4 panes each: 5 files gave 4 + 5×4
   = 24 panes; cap the whole layout instead). (a)'s cause: `openTogether` calls `openPath`/`addToTab` directly, not
   `openWithImport`, which is what asks for a CSV whose header has no profile: route new headers through it first.
   Reproduce with make.py's flights/*.csv; tests that fail without the fixes.
3. **For rc.6 (owner, Dec 3; a scope addition the owner made): channel look and limits shared through the folder.**
   One file, `.tlmbench/channels.toml`, an entry per channel name: unit, decimals, value labels, warn/alarm limits,
   colour, line style. Share writes it like the other kinds (one small file is fine; it works from a read-only folder).
   Precedence: for limits, value labels, units and decimals the **folder wins** (they describe the data; two rigs with the
   same names get their own folders); for colour and style **yours win** (a preference; the folder's is the default).
   The channel editor says where each value comes from ("From the folder" with "Use mine instead" where yours can win;
   "Shared in this folder" otherwise). Covers `post-v1.md`'s "Limits in a shared folder" (move it here). Check the
   design doc's shared-object rules and note the precedence in `follow-ups.md`. Tests: store (read, Share, precedence),
   UI (editor shows the source, Share writes it), and a read-only folder. The CLI's `check` and Python read the folder's
   limits too (checks that use limits).
4. **For rc.6 (owner, Dec 3): categories inside each file of a tab of several files.** Each file's row (which now folds
   on its own, `95796fa`) groups its channels by category as a one-file tab does, following Show categories; each
   category folds on its own, kept per file; Collapse all and Expand all, the filter and the category actions (One pane
   each, etc.) reach them. UI test in `t_slots`.
5. **For rc.6 (owner, Dec 3): a shared alignment rule.** Today `timemaps/` shares the alignment of a pair of files only;
   a new pair starts at the default. Add a folder default: `.tlmbench/alignment.toml` naming a method and its channels
   (e.g. Time channel, `gps_time` in the primary and `GPS_TOW` in the others; `6685edf` added per-file channel names) that
   a new pair opened from that folder uses at once, shown in its Alignment section as "From the folder's rule" (a pair's
   own timemap, yours or shared, still wins). Set from the Alignment section ("Use for new files in this folder", then
   Share). Store test (a new pair aligns by the rule), UI test, the manual's chapter 6 and 11.
6. **For rc.6 (owner, Dec 3): the charts' blue band of a table's visible rows.** (a) One band, from one table: the
   selected table pane, else the last one scrolled (two tables drew two unlabelled bands). (b) A small tag ("Pane 3 ·
   rows") shown only while the pointer is over the band (owner: an always-on label may annoy; no setting needed);
   hovering the band outlines its table pane, a click on the tag selects and scrolls to it.
   (c) **Bug:** the owner saw a band with no table open (when is unknown): the band must go with its table (closed,
   scrolled out of the stack's view, tab switched, view changed to chart). Find the stale path (`Table.svelte`'s band
   after `f4e2c23`'s pause-then-follow, the stack's band state), test each way a table can go.
7. **Owner Fs (Dec 3), HTML export, one file (full), of a tab of several files:** (a) the viewer lets you close the tab
   (its file), leaving nothing but Undo: an export's viewer should offer no Close (as it offers no Open; `ui.viewer`
   hides what does nothing there). (b) Undo then brings the panes back with the first pane stuck at "Reading 9%" (a stale
   progress, as rc.4's 6.2: the reopened file's build progress or `group_set` reply dropped in the viewer's core,
   `crates/web`). (c) ~~Include all channels missing for several files~~: the owner retested, it worked after closing and
   reopening the page; the browser showed the old page saved over (no fix; at most, check nothing in the export is
   cached under a fixed name). Tests in t_viewer / t_export / t_exportreal.
   (d) Drag and drop of panes in an HTML export (Chrome) still misplaces drops: the owner thinks the "Move pane here"
   drop boxes render in the wrong place, so the drop position is computed from them wrongly. Compare the drop zones'
   boxes with the panes' in the viewer vs. the app (the export's page scale, scroll offset or a zoom/devicePixelRatio
   difference; earlier fixes: rc.3's 11.3 drop gaps after a table header's drag, rc.4's Chromium drag picture).
   **Only when the panes are tall enough for the stack's scroll bar** (owner): so likely the stack's scroll offset (or
   the scroll bar's width, rc.4's always-shown scroll bar 4.9) left out of the drop zones' or the drop's coordinates.
   Test in t_viewerctl (Chromium) with the stack scrolled, and a screenshot.
8. **For rc.6 (owner, Dec 3): One pane each ▸ Stacked / In a row / In a grid, and draggable widths in a row.** After the
   bug fixes; both touch rows (`MAX_PER_ROW = 4`, `.prow`), build together. Where One pane each is (Explorer's selection
   menu, a table's One each): **Stacked** (today), **In a row** (side by side, at most 4 a row; 5+ wrap evenly: 5 → 3+2,
   6 → 3+3, 7 → 4+3), **In a grid** (about √N across, rounded up, at most 4 and at least ~320 px a pane; channel order
   left to right then down; a short last row stretches; 2/3/4 across as an override, remembered). One undo step; over
   16 panes a note asks first (owner, Dec 3: One pane each on `wide-58M.bin`'s 773 channels made 773 panes in ~5 s;
   confirmed by the owner: the
   same 773 channels in one pane draw much faster, even at 10 GB, so the cost is per pane: panes off screen must not
   draw or ask the core for views until scrolled near (an IntersectionObserver per pane, a placeholder of the pane's
   height; gate 2's layout of many panes as a test), as tables' columns don't). **Widths:** a grip between panes in a row (on hover, like the height grip), widths kept
   with the layout (and Share), double-click to equalise, ~200 px minimum, proportions kept when a pane joins or
   leaves. Tests: each arrangement's rows, a drag, the reload, undo.
9. **Owner F (Dec 3), Connect:** a TCP/serial source with nothing answering hangs on the Connect dialog and ends with
   "connection timed out" instead of opening the tab. With **Reconnect automatically** on, the tab should open at once
   in RECONNECTING and keep trying (connect first, power the rig second); with it off, fail fast in the dialog with the
   reason ("Nothing is listening at host:port"). Check the design's live section; tests in t_reconnect and the live crate.
10. **Approved, not built (owner, Dec 3):** the Format descriptor form warns when the folder's descriptor changed after the
   user saved their own copy of it (theirs wins a name, so a teammate's later change is otherwise invisible): one line,
   e.g. "The folder's bench.toml changed since you saved yours", with **Show the folder's** and **Use the folder's**
   (drops your copy). Keep the folder copy's hash or mtime with the user's copy to tell. UI test in `t_descriptor`.
11. **Watch:** Explorer isn't virtualised; one folder of 8,000 files at the top level drew in ~0.7 s on the Mac and may be
   slow in WebView2. Fix only if the owner reports it (it would be an F).
12. The owner's rc.5 results as they come: commit them as theirs; fix Fs with tests that fail without the fix (rank:
   crashes, data wrong or lost, anything written beside the data; then features; then looks and copy). Then rc.6 for
   the owner (planned: it carries items 3–8 and the fixes above), and v1.0.0 from it if nothing critical.
13. The 20 Owner pass rows close with the owner's sign-off; then R8 (the owner syncs `docs/design.md` from
   `follow-ups.md`; the delete list) and R9.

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
