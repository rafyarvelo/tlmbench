# Docs

**Release:**

- `release/test-plan.md`: the release test, one pass per OS on a release candidate (P or F per item); its data comes
  from `tools/testdata/make.py`. `tools/testplan.py` writes the per-OS copies (`test-plan-macos.md`, `-windows.md`,
  `-linux.md`, each to be filled in for a pass and blank between releases) and the guided runner; `test-plan-auto.toml` maps each item to the
  automated tests that cover it; `test-plan-browser.md` tests the browser builds. The runbook is
  `developers/releasing.md`.
- `post-v1.md`: what the owner placed after the release.

**Reference:**

- `install.md`: installing on each OS, the first open, checking a download. `code-signing-policy.md`: why v1 isn't
  signed, and what to check instead. `manual/`: the User Manual (`just manual`
  builds its PDF); start with `manual/00-how-it-fits-together.md` for the big picture, with diagrams. `python-api.md`: the Python API, generated.
- `design.md`: the design doc (architecture, data model, UI, checks, CLI, sharing, roadmap), exported from the living doc. Each suggestion carries its decision (Proposed, Accepted, Modified, Rejected).
- `developers/`: the developers guide: architecture, the repository, building and testing, the test suites, test coverage, the gates, file formats, what an HTML export holds (`viewer-store.md`), plugins, UI conventions, security, releasing, and the appendix of every v1 requirement and its test (`features.md`). `reference/`: the CLI help, expression functions, settings keys and shortcuts, generated from the source (`just reference`).
- `web/index.html`: the landing page of the web copy (`just pages`).

**History:** the roadmap (steps 4.1 to 5.10), the feature matrix, the parity audit (Nov 11), the parity classes (R3.0)
and the R1 review were deleted Nov 23; the release plan, its hand-off, the follow-ups, the UI audits, the security
review, the docs findings and the v1.0.0 sign-off list on Dec 21 (R8). Their lasting content moved to the design doc,
`post-v1.md` and the developers guide (its appendix is the ledger, `developers/features.md`); git history keeps them
(`git log --all -- docs/release/release-plan.md`).

The living versions are edited in Claude Docs and exported here at each milestone:

- Design doc: https://claude.ai/artifact/Vt1EH8gVVeFL9977smjvZy
- Pre-development decisions (log): https://claude.ai/artifact/WCHTg5B27DN2Tuef14Mq1W
- Design audit (Apple-style review of the prototype): https://claude.ai/artifact/XGbUcaDzaC74zPmH44MWXK

When a decision changes, update the design doc first, then re-export.
