# TelemetryBench developers guide

For people who build, change or extend TelemetryBench: the code, the tests, the file formats, plugins and the release.
Using the app is in the [User Manual](../manual/README.md). What the product promises, and why, is in the
[design doc](../design.md); what is true today, requirement by requirement, is the [appendix](features.md).

1. [Architecture](architecture.md): the core, the store and pyramid, the app, the viewer and browser-only mode, the daemon.
2. [The repository](repository.md): where everything is.
3. [Building and testing](building-and-testing.md): setup, the `just` recipes, pinned versions, CI, the read-only rule.
4. [The test suites](tests.md): Rust, Python, the UI tests and the fake core, the prototype's, fuzzing, screenshots.
5. [Gates and measurements](gates.md): the performance and correctness gates and how each is judged.
   [Test coverage](coverage.md): how to measure it (Rust and the UI), where it stands, and what stays uncovered on purpose.
6. [File formats](formats.md): `.tlm`, the cache, descriptors, `.tlmbench/`, exports, the wire protocol.
   [What an HTML export holds](viewer-store.md): the manifest, pyramid levels, raw windows and which data each view reads.
7. [Plugins](plugins.md): decoders, payload decoders and alignment estimators (WASM), native decoders (C).
   [Writing a decoder](decoder-plugins.md): a guide through the four tiers (descriptor, payload plugin, decoder plugin,
   native decoder), with a worked example of each in [`examples/decoders/`](../../examples/decoders).
8. [Changing the UI](ui-conventions.md): the conventions a new control follows.
9. [Releasing](releasing.md): the release workflow as a runbook.
   [Security](security.md): where each guard lives, and the risks accepted for v1.
10. [Reference pages](../reference/): the CLI's help, the expression functions, the settings keys, the menu shortcuts and
    every `.tlmbench/` file's keys ([config](../reference/config.md)), generated from the source (`just reference`).
11. [Working with an agent](agents.md): what an agent works from, and prompts to copy for checks, channels, recipes,
    import profiles, descriptors, plugins, CI and Python.

Appendix: [every v1 requirement and where it is tested](features.md) (the release's ledger; `ci/ledger_check.py`
checks its evidence).

## Hard requirements

Every change keeps these. They are why the design looks the way it does.

- **Full capability from the app cache alone.** Everything works on a read-only folder.
- **Nothing is written next to the data** except by a user action: Share (to the folder's `.tlmbench/`) and exports.
- **Exports are static files.** An HTML export opens from any static host or file share, with no install.
- **The app never runs Python or other external programs.** Custom code is a WASM plugin (sandboxed) or a native
  plugin; Python users work through the bindings, outside the app. The one program it starts is itself: a second copy
  reads each HDF5 file, so a damaged one can't take the app down ([Security](security.md#the-guards)).
- **Everything in the design is v1.** Ideas that come later go to [`docs/post-v1.md`](../post-v1.md).

## Contribution rules

[CONTRIBUTING.md](../../CONTRIBUTING.md) is the short version: report bugs with what you did, the version and your OS;
every behaviour change comes with a test; `just lint test` and `just app-test` pass before a pull request; small commits,
one topic each; contributions are MIT OR Apache-2.0. The design is the source of truth: a decision marked Accepted or Modified
is a requirement, and a change to behaviour is written into the design doc (the living doc, then `docs/design.md`; see
[`docs/README.md`](../README.md)) and, when it adds or changes a requirement, into the [appendix](features.md).
