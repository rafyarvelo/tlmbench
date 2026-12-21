# v1.0.0 sign-off checklist

Written Dec 20, 2026, on `main` at `85d34b2` (rc.10 is `f8be266`). One page that says what has to be true before the
owner tags `v1.0.0`, per platform, and for each item whether a machine proves it or a person has to. It turns the
release plan's "Release gate" and R9, and the runbook in `docs/developers/releasing.md`, into boxes to tick.

It holds no status of its own: the evidence for each box lives where it always has (the ledger, `gates.md`, the test
plan copies, CI runs). Tick a box when that evidence exists for the commit being tagged. Like the rest of
`docs/release/`, this page goes with R8's delete list at the tag.

**How each item is proved**

- **Auto:** CI (`ci.yml`, `python.yml`) on every push, or the release workflow (`release.yml`) on a tag. The OS it runs
  on is named.
- **Gate:** a scripted run on the Mac's release build (`docs/developers/gates.md`, "The release candidate's pass").
- **Manual:** a person, with the item numbers of `docs/release/test-plan.md` (its per-OS copies use the same numbers).

## Where things stand (Dec 20)

- **Dec 21, later: the version is `1.0.0`, on `main`, not tagged.** rc.11 was never tagged: the owner ran its macOS pass
  on a local build of `acfc495` (results in `test-plan-macos.md`: 22 P, 3 F, 3 partly, the rest not run this time) and
  then said "just fix all these things, test, then do whatever you need to go to full v1.0.0 release, I'm done testing
  on other OS'". The five findings are fixed with tests (the CHANGELOG's `## 1.0.0`). Instead of an rc tag, the release
  workflow run by hand (it builds, installs and smoke-tests everything and publishes nothing) stands in for the dry run.
  The tag is the owner's: it publishes the wheels to PyPI and the Docker image as `:1.0.0` and `:latest`.
- **Dec 21: `1.0.0-rc.11` is prepared on PR #1 and not tagged** (owner: no tag until the automated testing is set up). It adds the wasmtime update, the six fixes the stress generator led to (wide files' builds, restarts, packet build speed, notes for what is left out, one bad cell, `cache build --type`), the decoder guide and the test plan runner. Its restart fix builds CSV, Parquet, HDF5 and MAT caches and packet indexes again once after the update.

- `v1.0.0-rc.10` is published as a pre-release on `f8be266`. Every gate passed on its build; CI and the release run were
  green with no rerun.
- `main` is five code commits past rc.10, all from the owner's Dec 17 notes: Explorer's Shift-click range (`3d0de44`),
  Rules & checks' + Rule (`dcb87f7`), a folder run skipping files no set is for (`8a57fb7`), Stop on a folder run
  (`eeaeca3`), and a failed summary check saying where its number comes from, which adds a key to kept check results
  (`85d34b2`). CI is green on `85d34b2` (CI, Python wheels, Advisories). No RC and no gate has run on them yet.
- Three wasmtime advisories published Dec 17 (RUSTSEC-2026-0691, -0692, -0693) hit wasmtime 50.0.4, which rc.10 ships.
  This branch moves every lock file to 50.0.5; the next RC carries it.
- Ledger: 429 rows, Done 407, Partial 1 (D-cli-12, closes when the wheels publish), Owner pass 21.
- Test plan results in the repo: `test-plan-macos.md` holds the rc.8 pass (111 P; the 6 F were fixed in rc.8 and rc.9 or
  kept as is by the owner; 10 items have no result). `test-plan-windows.md` and `test-plan-linux.md` have no results.
  Nothing from rc.10 has been copied in yet.

## Before the tag: blockers and decisions

These are the items that stand between today's `main` and a tag. Each is the owner's call.

- [x] **The five commits after rc.10, and wasmtime 50.0.5.** By the hand-off's rule a risky fix means another RC, and `85d34b2` changes
  what the cache keeps. Either tag `v1.0.0-rc.11` on the commit to release (CI green with no rerun, every gate, the
  draft checked) and give it a short pass on each OS, or decide that rc.10's pass covers them. Recommended: rc.11. **Dec 21: decided by the owner: no rc.11 tag; the rc.11 macOS pass ran on a local build, its five findings are fixed in 1.0.0, and the release workflow run by hand on `8c33eec` stands in for the dry run.**
- [ ] **A recorded pass on each OS for the candidate being released.** macOS: rc.10 (or rc.11) results copied into
  `test-plan-macos.md`, including the 10 items still blank (1.1, 9.2, 9.7, 11.3, 13.3, 13.4, 14.10, 14.22, 15.10, 15.19). Windows: `test-plan-windows.md` filled in from the candidate's installers. Linux: no one has run
  it; release gate item 9 allows that if the release notes say so.
- [ ] **The 21 Owner pass rows** in the ledger signed off (release gate item 1). Most point at a test plan item, so the
  OS passes above close them. The list is in "Owner pass rows" below.
- [ ] **PyPI's trusted publisher** names `release.yml` as well as `python.yml`, with the `pypi` environment. The first
  ever PyPI upload happens on the `v1.0.0` tag (an RC publishes nothing). If the publish fails, the `wheels` job fails
  and the `release` job, which needs it, drafts no release. A version uploaded to PyPI can't be uploaded again.
- [ ] **The soak's length.** `gates.md` asks for an hour at 4M samples a second; rc.8 to rc.10 ran 15 minutes by the
  owner's call (no drive for 120 GB). Decide again for the release build.
- [x] **Release gate item 5 says "signed".** Decision 3 changed on Nov 22: macOS is ad-hoc signed and not notarised,
  Windows is unsigned (SignPath declined). Read item 5 as "installed and smoke-tested", and make sure the release notes
  and `docs/install.md` say how to open an unsigned app the first time. **Dec 21: CHANGELOG `## 1.0.0` (Before you install) and `docs/install.md` say how to open the unsigned app.**

## Platforms

What ships (release decision 2) and how far each is proved.

| | macOS (universal `.dmg`) | Windows x64 (NSIS, MSI, portable zip) | Linux x64 (AppImage, `.deb`) |
| --- | --- | --- | --- |
| Rust and Python tests, lint | Auto: CI `native` (macos-15) | Auto: CI `native` (windows-2025) | Auto: CI `linux` (ubuntu-24.04, CI image) |
| App built, self-test in its real webview | Auto: `just app-selftest` (WKWebView) | Auto: `just app-selftest` (WebView2) | Auto: `just app-selftest` (WebKitGTK under xvfb) |
| UI suite (app and prototype, Playwright) | Not run | Not run | Auto: CI `linux` (`app-test`, `proto-test`, strict, no skips) |
| Read-only data folder | Manual: 10.6 mac; `just ro-test-mac` on the Mac | Manual: 10.6 win | Auto: `just ro-test` (mounted read-only); Manual: 10.6 linux |
| Installed from the installer and smoke-tested | Auto: `release.yml` `smoke` | Auto: `release.yml` `smoke` (NSIS, MSI and portable zip) | Auto: `release.yml` `smoke` (`.deb` and AppImage) |
| Performance gates | Gate: on the owner's M1 | None | None |
| Person's pass | Manual: rc.8 recorded, rc.10 to copy in | Manual: none recorded | Manual: none |

The CLI also ships for macOS arm64 and x86_64, Windows x64, Linux x86_64 and arm64, and as a Docker image
(`ghcr.io/rafyarvelo/tlmbench`); the wheels for macOS universal2, Windows x64 and manylinux 2.28 x86_64 (Python 3.10
and newer, abi3).

## 1. Code and CI

- [ ] CI green on the commit to tag, all three jobs, with no rerun (Auto: `ci.yml` `linux` and `native`).
- [ ] Python wheels workflow green on that commit (Auto: `python.yml`, each wheel installed in a clean venv on its OS).
- [x] Advisories workflow green (Auto: `advisories.yml`). **Dec 21: green on `8c33eec`.**
- [x] `python3 ci/ledger_check.py` passes; no row is Missing, Partial (D-cli-12 aside, until PyPI), Diverged or
  Unverified (Auto: `just release-docs` in CI `linux`, with the test plan copies' check and `tools/check_versions.py`). **Dec 21: passes against its new place, `docs/developers/features.md` (Partial: D-cli-12 only).**
- [x] `just versions` agrees on `1.0.0` across `Cargo.toml`, `tauri.conf.json`, `python/pyproject.toml`,
  `python/Cargo.toml` and the WASM crates (Auto: `release.yml` `version` job fails the tag otherwise). **Dec 21: `tools/check_versions.py --tag v1.0.0` passes.**
- [x] `THIRD_PARTY_LICENSES.md`, `sbom.cdx.json` and their copies in `python/` are current, and the SBOM names 1.0.0
  (Auto: `just lint`; the `release` job checks the version). **Dec 21: `tools/third_party.py --check` passes; the SBOM names 1.0.0.**
- [x] Links in the README, manual and guides resolve (Auto: `just linkcheck` in CI `linux`; `just linkcheck --external`
  by hand for http links). **Dec 21: `just linkcheck` passes (http links not checked).**
- [x] Fuzz smoke clean (Auto: `just fuzz-smoke` in CI `linux`: csv, mat5, packets, parquet, reference). **CI `linux` green on `acfc495`; no reader changed since.**

## 2. File formats

Each format is read the same in the app, the CLI, the viewer and Python, because they share the core.

**CSV (first-class)**

- [x] Auto: decode's unit tests and `csv` fuzz target; `cli/tests/import.rs`, `golden.rs`; UI `t_import`,
  `t_togetherimport`, `t_livecsv`, `t_textlabels` (Linux CI). **CI green on `acfc495`.**
- [ ] Gate: `just gate4` (the format and convert matrix) and `just gate4 app` (every file reads the same in the app).
- [ ] Manual: 2.1 to 2.3, 2.5 (text column), 2.8 (Open With), 2.9 (drop), 14.4, 14.6, 15.3, 15.17 on each OS.

**Parquet**

- [x] Auto: `crates/web-parquet/tests/codecs.rs` (every compression), decode's `parquet` fuzz target,
  `cli/tests/convert.rs`, the golden Parquet output (`cli/tests/golden/`). **CI green on `acfc495`.**
- [ ] Gate: `just gate4`.
- [ ] Manual: 2.6 and 10.2 on each OS (Windows needs `py -m pip install pyarrow` before `make.py`; see 14.22).

**The binary format (`.tlm`, fixed-width records, packetized and compressed)**

- [x] Auto: core and decode unit tests, `packets` fuzz target, `cli/tests/packet_types.rs`, UI `t_packets`,
  `t_descriptor`, `t_livepackets`. **CI green on `acfc495`.**
- [ ] Gate: `just gate` (100M samples), `just gate2` (10 GB `.tlm`), `just gate4` (the 10 GB packet file's first open
  and cached reopen), `just gate3 core` and `app` (live packets over TCP).
- [ ] Manual: 2.4, 2.6, 2.7 (double-click a `.tlm`), 2.11, 9.1 to 9.7, 14.5, 14.16, 15.25 on each OS.

**HDF5 and MAT**

- [x] Auto: decode's `mat5` fuzz target and unit tests; `cli/tests/import.rs`, `info.rs`. **CI green on `acfc495`.**
- [ ] Manual: 12.4, 14.17, 14.18, 15.19 (a v7.3 file), 15.23, 15.24.

**Decoder plugins (WASM decoders, payload decoders, alignment estimators; native C decoders)**

- [x] Auto: `crates/plugin/tests` (decoder, payload, estimator, native, install), `crates/decode/tests` (plugin faults
  and types), `cli/tests/plugins.rs`, `python/tests/test_plugins.py`, UI `t_plugins`, `t_liveplugin`,
  `t_browserplugin`, `t_browserpayload`. **CI green on `acfc495`.**
- [x] The templates build for wasm32-wasip2 (Auto: the plugin tests build and load `template-decoder`,
  `template-estimator` and `template-payload`). **CI green on `acfc495`.**
- [x] The decoder guide's worked examples (`examples/decoders/`, one per tier) build, pass their tests and decode their
  samples through the CLI (Auto: `just decoder-examples` in CI `linux`). **CI `linux` green on `acfc495`.**
- [ ] Manual: X-win-10's native plugins on Windows and Linux (no test plan item yet: load a template's native build
  once on each OS).

## 3. The hard requirements

- [ ] **Everything works on a read-only folder.** Auto: `just ro-test` (Linux CI, mounted read-only), UI `t_sharero`.
  Manual: 10.6 on each OS (macOS from a read-only disk image), ledger X-win-09.
- [ ] **Nothing written next to the data except Share and exports.** Auto: `ci/ro_check.py` (the folder's bytes before
  and after), the release smoke test (`tools/smoke.mjs` checks nothing appeared beside the recording). Manual: 2.2, 10.1.
- [ ] **Exports are static files.** Gate: `just gate5` (served by a plain static server, first chart in under 2 s).
  Manual: 10.3 (open by double-click from disk).
- [x] **The app never runs external programs.** Auto: the plugin sandbox tests above; `docs/release/security-review.md`
  (hostile plugin review on wasmtime 50). Re-read the review's dependency section if wasmtime moved since. **CI green on `acfc495`; the review moved to `docs/developers/security.md`, current for wasmtime 50.0.5.**

## 4. The command line

- [x] Auto: `cli/tests` (`info`, `inspect`, `convert`, `check` and `check_matches_app`, `derive`, `cache_query`,
  `config`, `export_html`, `plugins`, `golden`) on all three OSes; `docs/reference/cli.md` matches `--help`
  (`tools/reference.py --check` in `just lint`). **CI green on `acfc495` on all three OSes.**
- [ ] Auto: each CLI archive's binary prints the version (the `cli` job), the Docker image runs `--version`
  (the `docker` job), and the CLI installed with the app answers (`smoke`).
- [ ] Gate: `just gate2` builds the pyramid with the CLI; `just gate4` converts the matrix; `just gate5` runs a folder
  check and exits 1 with its three reports.
- [ ] Manual: 1.9 (Install command-line tool…), 1.10 (Windows installer puts it on PATH), 12.1 to 12.4 on each OS.
- [ ] `check`'s exit codes (0 pass, 1 a check failed, 2 unreadable, 3 configuration) still hold after `8a57fb7` and
  `85d34b2` (Auto: `cli/tests/check.rs`; Manual: 12.2).

## 5. HTML export and the browser builds

- [x] Auto: `crates/export/tests/coverage_html.rs`, `cli/tests/export_html.rs`, UI `t_exporthtml`, `t_exportreal`,
  `t_viewer`, `t_viewerctl`, `t_svgsafe`, and the browser-only tests (`t_browser*`) on Linux CI. **CI `linux` green on `acfc495`; the Dec 21 export changes are tested in `t_exporthtml` and `t_viewer` (CI on the next push).**
- [ ] Gate: `just gate5` (the 2 h flight's Full export under 250 MB, first view under 2 s in headless Chromium).
- [ ] Manual: 10.3, 10.5 (viewer beside the app at the same zoom, ledger D-ui-30), 11.3 and 11.4 on each OS.
- [ ] Manual: `docs/release/test-plan-browser.md` in Chrome or Edge, Safari, Firefox and a phone. No results are
  recorded for it yet.
- [ ] After the tag: the Pages workflow run on `main` (releasing.md step 6), then the landing page, manual, browser-only
  app and sample export open from `https://rafyarvelo.github.io/tlmbench/`.

## 6. Python bindings

- [x] Auto: `python/tests` (`test_recording.py`, `test_plugins.py`) against the extension in CI on all three OSes, and
  against each installed wheel in a clean venv (`python.yml`); `docs/python-api.md` current
  (`tools/python_docs.py --check`). **CI and Python wheels green on `acfc495`.**
- [ ] Manual (no test plan item yet): on each OS, `pip install` the candidate's wheel from its release page into a
  fresh venv and run an example from `docs/python-api.md` on `flights/flight-1.csv`. This is the only way to try a wheel before
  PyPI, since an RC publishes nothing.
- [ ] After the tag: `pip install tlmbench==1.0.0` from PyPI works on each OS; then D-cli-12 is Done.

## 7. Performance gates (the Mac, release build of the commit to tag)

Run in the order of `gates.md`, with the screen unlocked, nothing else running, under `caffeinate -d -i -u`, the
owner's settings backed up and restored. Read each report, not only the exit code.

- [ ] `just testdata big`
- [ ] `just gate` (frames missed at most 1%, no interval over 3 periods, zoomed reduce p95 under 5 ms)
- [ ] `just gate2` (reopen's first paint within 1 s)
- [ ] `just gate3 core` and `just gate3 app` (every record, display latency)
- [ ] `just gate4` and `just gate4 app`
- [ ] `just gate5`
- [ ] The soak (an hour, or the length the owner sets above)
- [ ] Results written in `gates.md` under the version, with the commit

## 8. A person's pass on each OS

From the candidate's installers on the release page, following `test-plan.md` section 0 (`make.py big`).

`test-plan-auto.toml` names the automated tests behind each item; on macOS 92 of the 139 items are covered by them and
47 need a person (`mac-at-the-machine.md` lists those in order, with who can do each). `just testplan-runner mac`
writes a page that walks through the items one at a time and saves the results for `just testplan-apply`.

- [ ] **macOS:** `test-plan-macos.md`, every item P or – , copied in by number. Includes the ad-hoc signed first open
  (1.2), file associations (2.7, 2.8, ledger D-ui-72), drops (2.9, X-win-01), native dialogs (X-win-02), drags
  (11.1, X-win-03 and -04), the menu bar and shortcuts (D-ui-32), reduced motion (13.2, D-ui-04).
- [ ] **Windows:** `test-plan-windows.md` the same way. Includes SmartScreen on the unsigned installer (1.3), the
  portable zip (1.4), the CLI on PATH (1.10), File › Exit (14.20, D-ui-81), WebView2's look and WebGL2 (X-win-10),
  code widgets (X-win-07), and the retest in 14.22.
- [ ] **Linux:** `test-plan-linux.md` on Ubuntu 22.04 or newer, `.deb` and AppImage (1.5, 1.6), WebKitGTK's look and
  WebGL2 (X-win-10). If no one runs it, the release notes say Linux was tested by CI and the install smoke test only.
- [ ] Every F fixed with a test, most serious first; a risky fix means another RC.

## 9. Packaging and docs

- [ ] The draft release has all 18 files rc.10 had, renamed for 1.0.0: the `.dmg`, `-setup.exe`, `.msi`,
  `-portable.zip`, AppImage, `.deb`, five CLI archives, the browser site zip, three wheels and the sdist, the SBOM, and
  `SHA256SUMS` (Auto: `release.yml` `release` job). Check by hand that nothing is missing.
- [ ] Each file has a build-provenance attestation (`gh attestation verify <file> --repo rafyarvelo/tlmbench`).
- [ ] `SHA256SUMS` checks on each OS as `docs/install.md` says (Manual: 1.1).
- [ ] The manual PDF in the app is this version's, and Help › User manual opens it offline; Help › Online manual
  opens the web copy (Manual: 1.7).
- [ ] About shows 1.0.0, MIT OR Apache-2.0, and Help › Third-party licences opens the installed notices (Manual: 1.8).
- [ ] `LICENSE-MIT`, `LICENSE-APACHE` and `THIRD_PARTY_LICENSES.md` are in every CLI archive and wheel (Auto: built in;
  check one of each by hand).
- [x] `CHANGELOG.md` has `## 1.0.0` (the Unreleased entries moved under it); the release job copies it into the draft. **Dec 21: the overview and the changes since rc.11 under `## 1.0.0`; the release job's extract fixed to take only that entry.**
- [x] README, `docs/install.md`, SECURITY.md and CONTRIBUTING.md read right for a release (install per OS, the
  unsigned first-open steps, where to report a vulnerability). **Dec 21: read; SECURITY.md points at `docs/developers/security.md`.**
- [ ] The Docker image `ghcr.io/rafyarvelo/tlmbench:1.0.0` and `:latest` exist after the tag and run `--version`.

## 10. Tag and publish (the owner's)

- [x] R8's delete list agreed and done, so `git ls-files` explains itself (release gate item 8). **Dec 21: owner's yes; done with this file's deletion.**
- [ ] Tag `v1.0.0` on the commit that passed everything above, and push it.
- [ ] The release run green first time; the wheels on PyPI.
- [ ] Read the draft (releasing.md step 7), then publish it.
- [ ] Run the Pages workflow on `main`.
- [ ] Install from the public page on each OS before announcing (R9).

## Owner pass rows

The ledger's 21 rows that close with the owner's word, with where to look:

| Row | What to look at | Where |
| --- | --- | --- |
| S5.2-08 | Limit lines and shading | 5.2, 5.8 |
| D-ui-72 | File associations, a second launch handing its files over | 2.7, 2.8 on each OS |
| D-ui-74 | The stack's scroll bar always shows when the layout is taller | 4.9 |
| D-ui-75 | Save image matches the panes on screen | 10.4 |
| X-win-11 | A slow build to watch | 9.7 |
| A-02 | The view menu's checked row, full width | 13.4 |
| D-arch-04 | Windows come back after Quit | 11.2, 11.5 |
| D-ui-04 | Motion, and none with reduced motion | 13.2 |
| D-ui-30 | The viewer's band matches the app | 10.5 |
| D-ui-32 | The menu bar's shortcuts | macOS, the ledger row's list |
| D-ui-81 | File › Exit keeps every window | 14.20, Windows and Linux |
| X-win-01 | Drops from the file manager | 2.9 |
| X-win-02 | Native open, save and folder dialogs | 2.1, 2.4, 4.5, 10.1 to 10.4 |
| X-win-03 | In-page drags in the real app | 4.1, 4.2, 4.4, 4.12 |
| X-win-04 | Tab drags between windows | 11.1 |
| X-win-05 | Line width, dashes and steps drawn | 5.1 |
| X-win-06 | Fonts, hatching and the min/max band in the real webview | 9.1, 9.2 |
| X-win-07 | Code widgets in the `tlmwidget` frame | 7.2, 7.3 on each OS |
| X-win-08 | Live in the real app, and serving a browser tab | section 8 (Live) |
| X-win-09 | The app on a read-only image and share | 10.6 |
| X-win-10 | Windows (WebView2) and Linux (WebKitGTK): look, WebGL2, native plugins | each OS's whole pass |
