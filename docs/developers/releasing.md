# Releasing

`.github/workflows/release.yml` runs on a tag `v<version>` (a final release) or `v<version>-rc.N` (a dry run of it, a
pre-release), and by hand (Actions › Release › Run workflow), which builds and tests everything and publishes nothing.

- **version**: `tools/check_versions.py` (also `just versions`): the workspace version in `Cargo.toml` is the one
  version; `tauri.conf.json`, `python/pyproject.toml`, `python/Cargo.toml` and the WASM crates must say the same, and
  the tag must name it.
- **app** (macOS universal `.dmg`; Windows NSIS and MSI installers and a portable zip; Linux AppImage and `.deb`):
  `just viewer`, `just manual` (the bundle carries the PDF), the CLI built for the target and put in
  `app/src-tauri/binaries/tlmbench-<target>` (the bundle ships it beside the app), then `cargo tauri build` with
  `tauri.release.conf.json` merged over `tauri.conf.json`: bundles on, the CLI, the plugin templates, the example
  `.tlmbench/`, the manual and the licence files as resources, `.tlm` registered (CSV, TSV, Parquet, HDF5 and MAT
  offered in Open With), the hardened runtime with
  `entitlements.plist` (the WASM runtime's JIT, native plugins). The base config keeps bundling off, so a development
  build and CI need none of this. `just bundle-mac` builds the same `.app` and `.dmg` on a Mac. On Linux the job then
  lists what the AppImage took from the machine ("The AppImage's own list", below), and fails on a file it can't place.
- **smoke**: each installer installed on a clean runner of its OS, then `tools/smoke.mjs` (also `just smoke`) from the
  installed files: `tlmbench --version`, a recording opened in a read-only folder through the app's daemon and read
  back, nothing written next to it. Then it is uninstalled.
- **cli** (macOS arm64 and x86_64, Windows, Linux x86_64 and arm64): an archive each, with `LICENSE-MIT`,
  `LICENSE-APACHE` and `THIRD_PARTY_LICENSES.md`; **docker**: the Linux binaries as
  `ghcr.io/<owner>/tlmbench` (`cli/Dockerfile`); **site**: browser-only mode as a zip; both with the same three files;
  **wheels**: `python.yml` (each wheel carries the same three licence files, copied into `python/`, the viewer and
  `sbom.cdx.json`), built after every other job has passed;
  **pypi**: for a final tag, uploads them to PyPI.
- **release** (tags only): every file, the software bill of materials (`sbom.cdx.json`, which must name the version) beside the
  AppImage's own, `SHA256SUMS`, a build-provenance attestation for each, and a draft GitHub
  Release with the CHANGELOG's entry. The owner reads it and publishes it.

Signing (nothing is paid for in v1): macOS builds are ad-hoc signed (`signingIdentity: "-"` in
`tauri.release.conf.json`) and not notarised, so a user opens the app once through System Settings › Privacy & Security
› Open Anyway; Windows is unsigned (SignPath Foundation's free program turned the project down in Dec 2026 for too little recognition;
reapplying after v1 is in `docs/post-v1.md`). The secrets
below stay supported for a paid identity later: `APPLE_CERTIFICATE` (a base64 Developer ID Application `.p12`),
`APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD` (an app-specific password) and
`APPLE_TEAM_ID` (tauri signs and notarises), and `WINDOWS_CERTIFICATE` (a base64 `.pfx`) with
`WINDOWS_CERTIFICATE_PASSWORD`. Without them the build is unsigned and the smoke tests still run (the macOS one reports
Gatekeeper's verdict). PyPI's trusted publisher for the project must name `release.yml` (the workflow the
tag starts, whose own job uploads: PyPI refuses an upload from a workflow it calls) and the `pypi` environment. A second
one naming `python.yml` serves a `py-v<version>` tag, which publishes the wheels alone.

## The runbook

1. `main` is green on all three CI jobs and the version in `Cargo.toml` is the one you mean to release
   (`just versions` checks that every manifest agrees).
2. `CHANGELOG.md` has the entry for the version, by user-facing area. `THIRD_PARTY_LICENSES.md`, `sbom.cdx.json` and
   their copies in `python/` are current (`python3 tools/third_party.py` writes them; `just lint` checks them), and
   `sbom.cdx.json` names the version. A devDependency whose code lands in the bundles, or a file vendored into the
   repository, is listed by hand in that tool (`BUNDLED_DEV`, `VENDORED`): the Svelte runtime, Vite's preload helper, the
   IBM Plex fonts, whose licence (`OFL.txt`) `fonts.css` references so every build carries it. So is what a crate brings
   that isn't Rust (`native`), and what the AppImage takes from Ubuntu (`APPIMAGE`, in words): the release build drops the
   TIFF picture loader there, since it brings the one library under the GPL alone, and stops if that is back.
   The versions of those packages are in no file here: run the Release workflow by hand, then the Advisories workflow by hand
   with that run's id (`release_run`), and read its summary for what Ubuntu has fixed since.
3. Run the release candidate's gates ([Gates](gates.md#the-release-candidates-pass)) on a build of this commit.
4. Tag `v<version>-rc.N` and push it: the workflow builds, smoke-tests and drafts a pre-release. Download every
   installer on each OS and follow the owner's test plan (`docs/release/test-plan.md`). Its per-OS copies are kept
   blank between releases: to clear one, delete it and run `python3 tools/testplan.py`.
5. Fix what fails, tag the next `rc`. When a candidate passes, tag `v<version>`: the workflow publishes the wheels to PyPI
   once every other job has passed (a version on PyPI can't be uploaded again), then drafts the release.
6. Run the Pages workflow on `main` ("The web copy", below), so the web copy, its manual and browser-only mode match the release.
7. Read the draft: every installer, the CLI archives, `SHA256SUMS`, attestations, `LICENSE-MIT`, `LICENSE-APACHE` and
   `THIRD_PARTY_LICENSES.md`, the manual inside the app. Publish it.

A tag is outward-facing and can't be taken back: the owner pushes it.

## The AppImage's own list

The bundler copies files of about 125 Ubuntu packages from the build machine into the AppImage, and only that machine
knows their versions. The job installs Ubuntu's updates first, since the runner's image can be weeks
behind them. Right after the bundler, `tools/appimage_sbom.py` writes
`TelemetryBench-<version>-linux-appimage-sbom.cdx.json` there (CycloneDX 1.6): each package with its version, source package,
the licences its copyright file names and the files it brought, then the parts the bundler adds (the AppImage runtime, AppRun,
the GTK start-up script) with their checksums. The `release` job publishes it with the other files, in `SHA256SUMS` and attested.

Every file in the AppImage must be somebody's, or the build fails and names it. A library is matched to the installed file
of its name by the build ID in it, which stays when the bundler strips it; any other file by its bytes. When it fails:

- a library or file that came from the machine but not from a package: find what put it there, and keep it out or package it;
- a new file of TelemetryBench's or the bundler's: add it to `OURS`, `OUR_PROGRAMS`, `WRITTEN` or `BUNDLER` in that script.

`just appimage-advisories LIST` reads such a list with Grype (in Docker, pinned by its digest in the justfile) and sorts the
findings into those Ubuntu has fixed, which the next build takes, and those with no fix yet. The Advisories workflow does it
every Monday for the latest release.

## The web copy

`just pages OUT` builds the web copy into `OUT`: a landing page (`docs/web/index.html`), the manual as HTML at `manual/`
(`tools/manual/build.mjs --web`), browser-only mode at `app/` and a sample export of the example flight at `sample/`
(`tools/pages.py`). Every address is relative, so it works under any path on a static host. The app's Help › Online
manual opens `https://rafyarvelo.github.io/tlmbench/manual/`.

`.github/workflows/pages.yml` builds it and publishes it to GitHub Pages. It runs by hand only, on `main` (Actions › Pages
› Run workflow, or `gh workflow run pages.yml --ref main`), never on a push or a release: the github-pages environment
deploys from `main` alone, so a run on a tag can't deploy. Run it once the release's commit is on `main` and its CI is
green (owner, Dec 8). Turning Pages on is a repository setting, and it is the owner's:
Settings › Pages › Source: GitHub Actions. Until then the workflow's deploy step fails and nothing else is affected.
