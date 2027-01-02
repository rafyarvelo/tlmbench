# The repository

```
Cargo.toml, rust-toolchain.toml   one workspace, one pinned Rust
crates/
  core/         time base, columns, M4, pyramid, wire format          (tlmbench-core)
  decode/       CSV, Parquet, HDF5, MAT, records, packets, import profiles, plugin hook (tlmbench-decode)
  store/        cache, pyramid builds, checks, events, alignment, shared config (tlmbench-store)
  expr/         expression parser and evaluator                       (tlmbench-expr)
  live/         sockets, tailed files, ring buffer, raw recorder      (tlmbench-live)
  export/       CSV, Parquet, Arrow, HDF5, MAT, HTML export, check report (PDF, HTML) (tlmbench-export)
  plugin/       WASM and native plugin host, the WIT package, the C header (tlmbench-plugin)
  web/          the core as WASM for the viewer and browser-only mode (own target, not in the workspace)
  web-parquet/  the Parquet reader for browser-only mode              (own target, not in the workspace)
cli/            the `tlmbench` command line
python/         the `tlmbench` Python package (pyo3, maturin; own target)
app/
  src-tauri/    the desktop app: Tauri shell, menu, daemon, installers' config
  ui/           the web UI (Svelte, TypeScript, Vite) and its tests
  viewer/       the packed viewer an export ships; browser/ the browser-only site (both built by `just viewer`)
plugins/        plugin templates and the plugins the tests use (standalone crates)
tools/          gen (synthetic recordings), testdata (the release test data), manual (PDF/HTML build), icons, smoke.mjs
                (the release smoke test), third_party.py (THIRD_PARTY_LICENSES.md, sbom.cdx.json), appimage_sbom.py
                (the AppImage's Ubuntu packages, in the release build), appimage_scan.py, scripts and their tests
ci/             the CI image and setup, gates, the read-only check, the ledger check, versions
docs/           manual/, developers/ (this guide), reference/ (generated), design, install, release/, images/, web/
examples/       an example `.tlmbench/` folder
prototype/      the single-file UI prototype and its tests (the design reference)
justfile        the same recipes on the Mac and in CI
.github/        workflows: ci, python, release, advisories, coverage (weekly), ui-tests (by hand), pages (the web copy)
```

## Documents

- [`docs/design.md`](../design.md): the design, exported from the living document in Claude Docs (links in
  [`docs/README.md`](../README.md)). Each decision is Proposed, Accepted, Modified or Rejected; treat Accepted and Modified
  as requirements. The living doc is edited first, then exported.
- [`docs/post-v1.md`](../post-v1.md): what comes after the release. New ideas go here, not into v1.
- [`docs/release/`](../release/): the release test plan (`test-plan.md`), its per-OS copies to fill in, the
  browser builds' plan, and which items automated tests cover (`test-plan-auto.toml`). The ledger is
  [`features.md`](features.md); the release's checks are in [Releasing](releasing.md).
- [`CLAUDE.md`](../../CLAUDE.md): notes for the AI agents that work on the repository, which hold the same conventions as
  this guide (and the owner's preferences).

## Conventions

- Rust edition and lints are the workspace's (`cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all`).
- Run cargo workspace-wide (`--workspace`), not `-p`: `-p` builds another feature set and fills the disk.
- Never commit recordings, caches or test output (see `.gitignore`).
- Small commits, one topic each, with a clear message; don't rewrite pushed history.
