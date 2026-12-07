# Docs

**Plan and status** (`docs/release/release-plan.md`, "One plan, one status", says which file holds what):

- `release/release-plan.md`: the steps from here to v1.0.0 and **the status table**, the only record of where each step stands.
- `release/ledger.md`: every v1 requirement with its verdict and evidence, **the only feature status**; `ci/ledger_check.py` checks it.
- `release/next-agent-prompt.md`: the short hand-off for the next agent.
- `release/test-plan.md`: the owner's release test, one pass per OS on the release candidate (P or F per item); its
  data comes from `tools/testdata/make.py`. `tools/testplan.py` writes the per-OS copies (`test-plan-macos.md`,
  `-windows.md`, `-linux.md`); `test-plan-browser.md` tests the browser builds.
- `release/docs-findings.md`: what each documentation pass found in the app, and what was done.
- `release/security-review.md`: R6's security review, a dated section per pass.
- `release/ui-audits.md`: the apple-design audits, one dated section each.
- `follow-ups.md`: notes owed to the design doc. `post-v1.md`: what the owner placed after the release.

**Reference:**

- `install.md`: installing on each OS, the first open, checking a download. `code-signing-policy.md`: why v1 isn't
  signed, and what to check instead. `manual/`: the User Manual (`just manual`
  builds its PDF); start with `manual/00-how-it-fits-together.md` for the big picture, with diagrams. `python-api.md`: the Python API, generated.
- `design.md`: the design doc (architecture, data model, UI, checks, CLI, sharing, roadmap), exported from the living doc. Each suggestion carries its decision (Proposed, Accepted, Modified, Rejected).
- `developers/`: the developers guide: architecture, the repository, building and testing, the test suites, test coverage, the gates, file formats, plugins, UI conventions, releasing. `reference/`: the CLI help, expression functions, settings keys and shortcuts, generated from the source (`just reference`).
- `exports.md`: HTML exports, a folder or one file; why a folder needs a web server; what a trimmed export shows.
- `viewer-store.md`: what an export holds and which data the viewer's views read.
- `browser-only.md`: the app in a browser tab with no install, and how to host it.
- `web/index.html`: the landing page of the web copy (`just pages`).

**History:** the roadmap (steps 4.1 to 5.10), the feature matrix, the parity audit (Nov 11), the parity classes (R3.0)
and the R1 review were deleted Nov 23 (R8); git history keeps them (`git log --all -- docs/roadmap.md`).

The living versions are edited in Claude Docs and exported here at each milestone:

- Design doc: https://claude.ai/artifact/Vt1EH8gVVeFL9977smjvZy
- Pre-development decisions (log): https://claude.ai/artifact/WCHTg5B27DN2Tuef14Mq1W
- Design audit (Apple-style review of the prototype): https://claude.ai/artifact/XGbUcaDzaC74zPmH44MWXK

When a decision changes, update the design doc first, then re-export.
