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
| `app/ui/src/shell/DeriveDialog.svelte:100` | **Files with this import profile** is offered only for `.csv`, `.tsv` and `.txt`, though HDF5 and MAT files have import profiles since rc.6. | Left; the manual says "CSV files only", as the app does. Owner to decide (a one-line regex). |
| `app/ui/src/shell/RecipesDialog.svelte:37` | The Import profiles tab's hint says a profile is "what you decided for a CSV header". | Left: wording, owner to decide. |
| `app/ui/src/shell/Settings.svelte:356` | Settings › Import profiles, empty: "A CSV's import settings are kept by its columns the first time it opens." | Left: wording, owner to decide. |
| `cli/src/check.rs:36,43` | `check --set` said sets are "Looked for in --sets" (the option is `--sets-from`); `--sets-from-profile` said "each CSV file's". | Fixed (help text); `just reference` regenerated. |
| `app/ui/src/browser-only.ts:492` | Browser-only mode doesn't read a folder's `channels.toml`, and has no import dialog (a file opens with the automatic choices). | The manual's browser chapter lists both under "After v1"; owner to confirm the classification. |
| `CHANGELOG.md` | rc.6's One pane each (row, grid), the width grip, the table band and small numbers were missing. | Added under 1.0.0-rc.6 (the draft release's notes were made from the tag's copy: paste them in when publishing). |
