# Security: what guards what, and the risks that stand

[`SECURITY.md`](../../SECURITY.md) says how to report a problem and what TelemetryBench defends against. This page is
for whoever changes the code: where each guard lives, the tests that hold it, and the risks accepted for v1 with the
reason. It keeps what the release's security reviews (Nov 22, Nov 23 and Dec 11, 2026, and the wasmtime update of
Dec 20) found; the reviews themselves are in git history (`git log -- docs/release/security-review.md`).

## The guards

- **User SVG** (a folder's `widgets/` and `icons/`, which reach exported HTML with no content policy): two sanitisers,
  the page's `sanitizeSvg` (`app/ui/src/widgets.ts`) and the export's `sanitize_svg` (`crates/export/src/widgets.rs`).
  Both read attribute values as a browser does (character references decoded, spaces and control characters dropped),
  drop animations of a link, a handler or a style, and treat any `url()` other than a fragment, `data:` and `@import`
  as reaching outside. Tests: `t_svgsafe`, `crates/export` `what_hides_from_a_plain_substring_check_goes_too`.
- **Text from files and people in HTML.** Svelte escapes text; every `{@html}` is a built-in icon or sanitised SVG; the
  panels built as strings (overview picker, category and gap dialogs, the event tooltip, Measure) escape with `esc`. A
  custom widget's `{{value}}` is escaped before its SVG is sanitised. Test: `t_hostilefile`.
- **The app's CSP** (`tauri.conf.json`): `default-src 'self'`, inline styles only, images from itself and `data:`, IPC
  only, frames only from the widget scheme. **Code widgets** run in `tlmwidget://` frames with `default-src 'none'`
  and `sandbox="allow-scripts"`; the pane acts only on its own frame's messages. Shared code widgets wait for trust.
- **The daemon** (`daemon.rs`): loopback only, a session token from the OS's random source (it refuses to start
  without one), a local or absent Origin; `--ui DIR` serves only that folder (`..`, `\` and `:` refused). Its
  answers carry the window's content policy, plus no framing by other pages, so nothing in a recording's names or a
  folder's files can run in the page or call out. Tests: `daemon` `the_page_is_served_from_its_folder_only`,
  `the_page_is_served_from_its_folder_and_nothing_else`.
- **Python's `show()`** (`python/tlmbench/_show.py`): 127.0.0.1 only, on a port the system picks; answers GET for the
  files its export wrote, looked up in a list (no path is ever built from a request), under 128 random bits a view, so a
  web page can't find a recording; nothing is cached by the browser. On Linux `webbrowser` puts the address in the
  browser's arguments, which every user can read, so there a connection must also be from the same user: its owner is
  looked up in `/proc/net/tcp` and `tcp6` (Dec 24 review; a redirect file, Jupyter's way, fails with Ubuntu's snap
  browsers, which open neither `/tmp` nor `~/.cache`). Not checked in WSL, whose Windows browser comes through root's
  relay, nor on a system without those lists. macOS hands the address over privately, unless `BROWSER` names a program. A page held in a notebook's output
  runs in a frame with `sandbox="allow-scripts allow-downloads"`, out of the notebook's reach. Test: `test_show.py`
  `test_only_the_exports_files_answer`, `test_another_user_who_learns_the_address_gets_nothing`.
- **WASM plugins** (`crates/plugin/src/wasm.rs`, wasmtime; browser-only mode: `browser-plugin-worker.ts`, jco): a CPU
  deadline per call, a memory cap, no files but the recording lent through `source` and the ones it asked for through
  `files`, no network, environment or arguments,
  standing clocks. Every chunk, payload batch and field is checked against its schema before a byte reaches the cache
  (`decode/src/plugin.rs`, `decode/src/payload.rs`, `live/src/packets.rs`). A folder's shared plugins are listed, not
  compiled, until the folder is trusted. Native plugins are ordinary code: only from the person's own folder, each
  turned on by name.
- **Companion files** (`crates/decode/src/companion.rs`): a folder's descriptor or plugin can name a file, so the name is
  a plain file name (no separators, `:`, control characters or leading dot), looked for only in the recording's folder,
  the descriptor's, the folder's `.tlmbench/decoders/` and the person's own; a link leading out of a shared folder isn't
  followed, only regular files are read, at most 64 MB and once for an open (a descriptor's fields and types share the
  copy, so many fields don't use up the memory), and the plugin gets bytes and a name, never a path. A folder's
  plugin never gets the settings or files chosen for the person's own plugin of the same name, and a `settings.toml` in
  a folder is ignored. The plugin has no way out of the sandbox for what it reads but the channels it returns. Tests:
  `companion.rs`, `crates/plugin/tests/asking.rs`.
- **A folder's plugin settings** (`crates/decode/src/plugin_settings.rs`, `companion.rs`): values only, checked against
  the kinds the plugin declares, so they ask for no trust; they reach a sandboxed plugin and nothing else, and the
  recording's notes say what came from the folder. A setting its plugin calls personal (a name, a path) is never
  written by Share and never taken from a folder; a chosen file's path is never written either. A link leading out of
  the folder isn't followed, and at most 1 MB of a file is read. Settings aren't for secrets: they are plain text in
  `settings.toml`, and the guide tells plugin authors so. Share shows the values before it writes them. Tests: `companion.rs`, `asking.rs`, `t_plugins`, `t_companion`.
- **A folder's configuration**: colours must be `#rrggbb` or a palette slot 1 to 8 (anything else makes the file a
  problem); `alignment.toml`'s method is one of six names; profiles and value labels reach the page only as escaped
  text.
- **HDF5 files are read in a process of their own** (`crates/decode/src/reader.rs`; MAT v7.3 is HDF5 too): the HDF5 C
  library (2.3.0) has a history of memory safety bugs. The app and the command line start their own executable again as
  the reader, for each file they list for the import dialog or decode; it fills one cache entry and exits. A crash, an
  endless loop or running out of memory fails that file, with a message, and nothing else. Before it opens the file the
  reader gives up what it doesn't need (`confine.rs` has the table by system): on Linux and macOS the network, starting
  programs, having the system open an app or a document for it, and writing anywhere but its cache entry; on Linux reading anywhere but the file's folder (HDF5 files link to
  each other there), on macOS reading elsewhere under `/Users` and `/Volumes` (`/etc`, `/tmp` and `/Library` stay
  readable); on every system its processor time is bounded. The library takes a file it may not open for a missing one
  and fills in zeros, or takes another of the same name beside the recording, so `sources.rs` tries every file that an
  array or a link names first, and takes the first place that has a file in it, or none. On Windows it can start no
  program, and the network and the person's files stay in reach. Its answer is checked against the files it wrote
  before the entry is kept. Filter plugins that HDF5 would load from a system folder are off. Tests:
  `cli/tests/hdf5_reader.rs`, `crates/decode` `an_answer_that_doesnt_match_the_files_is_refused`.
- **Decoders and readers** are fuzzed (`crates/decode/fuzz`, `just fuzz-smoke` in CI), the MAT v5 reader and the HDF5
  path included (in CI that one only reads its seeds: `just fuzz decode hdf5` looks for more).
- **Dependencies**: `.github/workflows/advisories.yml` runs `just advisories` (`cargo audit` on every lock file, the
  plugin templates' too since the app ships them, `npm audit --omit=dev`, and `npm audit` of the build tools for critical
  ones) on each push and weekly; a vulnerability fails it.
- **The libraries in the Linux AppImage** are Ubuntu 22.04's, as new as the build. Each release lists them
  ([Releasing](releasing.md#the-appimages-own-list)), and the same workflow reads the latest release's list against Ubuntu's
  security notices every Monday (Grype). It warns and doesn't fail: a published AppImage can't be changed, and the answer
  to a fix that matters is a new release. Tests: `tools/tests`.
- **The build**: workflows get a read-only token unless a job says otherwise, PyPI takes uploads from `release.yml`'s own
  job with no stored token, and every action that isn't GitHub's own is pinned to a commit (the version is the comment
  beside it), since a tag can be moved and these run where the wheels are published and the signing secrets are read. To
  update one, take the commit of its new release and run the workflow by hand before a tag.

## Risks that stand (accepted for v1)

- **The Python package reads HDF5 in the script's own process**, as h5py does: a library shouldn't start processes its
  caller didn't ask for, and `sys.executable` isn't always a Python that has the package. `SECURITY.md` says so.
- **The HDF5 reader's limits are what each system offers**: a Linux kernel without Landlock (before 5.13) leaves files
  readable, and a limit that can't be set is not a reason to refuse a file.
- **A plugin's result can cost the host more memory than the plugin's cap**: wasmtime copies a returned list before the
  checks see it, so a plugin at its 1 GiB cap can make one call cost about 3 GiB once. It ends with the call. Capping it
  needs a lifting limit wasmtime doesn't have; the plugin is one the person installed or trusted.
- **A plugin that never stops returning rows** fills the cache as a very large file would; each call is bounded, the
  decode is not.
- **Compiling a hostile module** happens only for plugins the person installed or trusted; wasmparser's limits bound
  Cranelift's work per function.
- **The sniffer instance is kept between files**, so it could remember the first bytes it is shown; it can't send them
  anywhere, and each file is decoded by a fresh instance.
- **Browser-only mode runs jco's generated JavaScript** in the plugin's Worker (the page's origin). jco writes it from
  the component's validated names; the plugin's own code is WebAssembly.
- **A trusted folder's new plugins load without asking again**: trust is by folder, as designed.
- **The daemon's token is compared plainly**, not in constant time: over loopback the timing is noise, and it is 128
  random bits.

## Advisory warnings that stand

None in this table is a vulnerability; `just advisories` prints each, and they are reviewed when they change.

| Crate | Advisory | Why it stays |
| --- | --- | --- |
| chrono 0.4.45 | RUSTSEC-2026-0543, unmaintained | Through Arrow and Parquet for date types; no unsafe parsing of our inputs. Replace when a maintained fork is the ecosystem's choice. |
| glib 0.18.5 | RUSTSEC-2024-0429, unsound `VariantStrIter` | Linux only, through Tauri's GTK 3 stack; the app never iterates a GLib variant. Goes when Tauri moves to a newer GTK binding. |
| proc-macro-error 1.0.4 | RUSTSEC-2024-0370, unmaintained | Build time only. |
| zbus_names, zvariant, zvariant_derive | RUSTSEC-2026-0370 to -0372, unmaintained | Linux only, through Tauri's D-Bus use; no known flaw. |

One vulnerability is left out of the check by its number (`just advisories`), so that a new one still fails it:

| Crate | Advisory | Why it stays |
| --- | --- | --- |
| zbus 5.19.0 | RUSTSEC-2026-0724 (Dec 26, 2026; medium, 5.5), a message with an unknown header field can cut a program off from D-Bus | Linux only, through `tauri-plugin-opener` and `tauri-plugin-single-instance`. A program already running on the same computer could stop the app's D-Bus use; no data is read or changed. The fix is in zbus 6.9.0, and the newest versions of both plugins (2.7.3 and 2.5.5, and the 3.0 previews) ask for zbus 5 (Dec 27). Take the exception out when they move to zbus 6. |

wasmtime is the sandbox shared plugins run in, so its advisories are urgent: 50.0.3 had fifteen (fixed in 50.0.4, Dec
11), and 50.0.4 three more (RUSTSEC-2026-0691 to -0693, fixed in 50.0.5, Dec 20). Update every lock file (the
workspace, `crates/web`, `crates/web-parquet`, `python`, `crates/decode/fuzz`) and regenerate the licence files.
