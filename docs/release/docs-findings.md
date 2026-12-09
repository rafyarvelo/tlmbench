# What the docs passes found in the app

Each documentation pass lists here what it found unclear or broken in the app (file:line), and what was done. The UI is
frozen: only bugs are fixed, each with a test; the rest waits for the owner.

## Screenshots (Nov 24)

| Where | Finding | What was done |
| --- | --- | --- |
| `app/ui/src/shell/WidgetTrust.svelte:24` | The "Run code widgets from this folder?" question read "Level bar (code)by j.kim": Svelte drops the space before an `{#if}`. | Fixed (`{' '}`); `t_widgetshared` checks the sentence. |
| `app/ui/src/shell/Checks.svelte:219` | On a Report tab the Rules & checks panel says "Open a recording to run checks on it.", though a report is open. | Unclear, not broken (no file is in front). Left. |
| `docs/manual/12-exporting.md:70` | The manual described a "Locked pill" in the viewer's header; the app has a lock button (closed when locked) and the file name and date beside it. | The manual now says what the app shows. |

## Manual against the code (Dec 7)

Every chapter checked claim by claim against the source: labels, defaults, limits, shortcuts, menus, CLI options (against
`docs/reference/cli.md`), the expression functions (against `docs/reference/expressions.md`) and the settings (against
`Settings.svelte`). The manual was fixed where it was stale (commits "Manual audit, chapters …"). What is left is in the
app, for the owner:

| Where | Finding | What was done |
| --- | --- | --- |
| `app/ui/src/shell/DeriveDialog.svelte:100` | **Files with this import profile** is offered only for `.csv`, `.tsv` and `.txt`, though HDF5 and MAT files have import profiles since rc.6. | Fixed (owner, Dec 7): offered for HDF5 and MAT too; `t_import` checks it; the manual updated. |
| `app/ui/src/shell/RecipesDialog.svelte:37` | The Import profiles tab's hint says a profile is "what you decided for a CSV header". | Fixed (owner, Dec 7): names HDF5 and MAT arrays too. |
| `app/ui/src/shell/Settings.svelte:356` | Settings › Import profiles, empty: "A CSV's import settings are kept by its columns the first time it opens." | Fixed (owner, Dec 7). |
| `cli/src/check.rs:36,43` | `check --set` said sets are "Looked for in --sets" (the option is `--sets-from`); `--sets-from-profile` said "each CSV file's". | Fixed (help text); `just reference` regenerated. |
| `app/ui/src/browser-only.ts:492` | Browser-only mode doesn't read a folder's `channels.toml`, and has no import dialog (a file opens with the automatic choices). | After v1 (owner, Dec 7): in the manual's browser chapter and `post-v1.md`. |
| `CHANGELOG.md` | rc.6's One pane each (row, grid), the width grip, the table band and small numbers were missing. | Added under 1.0.0-rc.6 (the draft release's notes were made from the tag's copy: paste them in when publishing). |
| `crates/live/src/raw.rs:1`, `crates/decode/src/profile.rs:1`, `crates/store/src/lib.rs:16` | Module docs said a fixed-width live stream keeps a `.tlm`, profiles are CSV-only and kept as JSON, and the cache cap is fixed at 20 GB. | Fixed (doc comments only). |
| `crates/decode/fuzz` | No fuzz target for the pure-Rust MAT v5/v7 reader (`hdf::open_mat5`, `arrays.rs`), which parses untrusted files. | Fixed (owner, Dec 7): `mat5` target with three seeds; fuzz-smoke runs it. |
| `.github/workflows/release.yml:215` | The release smoke runs `tools/smoke.mjs` without `--manual`, so the bundled manual isn't checked, though the script can. | Fixed (owner, Dec 7): every OS's smoke passes `--manual` (Linux finds the PDF under `/usr/lib`). |
| `app/ui/tests/run.sh:6` | CI doesn't set `STRICT_SKIP`, so a UI test that skips in CI passes. | Fixed (owner, Dec 7): CI sets it, and `ci-linux` builds the app before the UI tests (six tests used to skip there). |
| `docs/developers/building-and-testing.md` (daemon) | Says `cargo build -p tlmbench-app`, against the "workspace-wide, not -p" rule in `repository.md`. | Fixed (owner, Dec 7): `cargo build --workspace`. |
| `docs/browser-only.md`, `docs/exports.md` | Old notes now covered by manual chapters 18 and 12. | Deleted (owner, Dec 7); links point to the manual. |
| `docs/viewer-store.md` | A developer design note among user docs. | Moved to `docs/developers/viewer-store.md` (owner, Dec 7). |
| `docs/developers/coverage.md` | Line ranges are as of Nov 29; rc.6's new code (HDF5/MAT, raw recorder, folder config) isn't measured. | Noted in the file; needs a fresh `cargo llvm-cov` run. |

## Licences and the SBOM (Dec 8)

`tools/third_party.py` lists what the dependency trees reach (crates, the UI's npm `dependencies`); what reaches the
builds outside them was checked by hand (owner's OK, Dec 8):

| Where | Finding | What was done |
| --- | --- | --- |
| `app/ui/src/fonts/` | The IBM Plex fonts (SIL OFL 1.1), vendored and bundled into the app, the browser builds and every HTML export, were in neither `THIRD_PARTY_LICENSES.md` nor `sbom.cdx.json`; their `OFL.txt` didn't ship (Vite copies only the `.woff2`, and its minifiers drop comments, CSS and JS alike). The subsets carry the licence's URL (name ID 14) but not its text. | Listed (`VENDORED` in the tool, with the OFL text); `fonts.css` references `OFL.txt`, so Vite ships it beside the fonts and a one-file export inlines it. |
| `app/ui/package.json` | The Svelte runtime (MIT) and what it imports at run time (`clsx`, `esm-env`), and Vite's module-preload helper, are devDependencies compiled into the bundles: the tool skipped them. | Listed (`BUNDLED_DEV`). |
| `.github/workflows/pages.yml` | Its release trigger could never deploy (the github-pages environment allows `main` only). | Removed (owner, Dec 8); deploys run by hand on `main`, in the release runbook. |
