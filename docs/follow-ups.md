# Follow-ups: design-doc notes owed

Everything this file held up to Dec 16 was folded into the design doc's "Final sync (Dec 17, 2026)" section (in Claude
Docs, exported to `docs/design.md`; the older text is in git history: `git show cbcfb06:docs/follow-ups.md`), as the
notes up to Nov 24 went into its "Final sync (Nov 24, 2026)".

New notes go here, with the date, when behaviour differs from the design; they are folded at the next export. This file is
deleted at the release tag (R8).

- **Dec 17, Shift-click in Explorer (owner, on Windows: "it didn't select multiple").** A Shift-click's range of channels
  starts at the channel last clicked or whose box was ticked last; with none (nothing clicked yet, or a category, a
  file or Esc since) it selects the channel clicked. Before, a range started only from a clicked channel, and otherwise
  a Shift-click did nothing. The range (and Ctrl+A) is the channel rows as shown: a filter matching the file's name shows
  every channel, and the range used to count only channels whose own name, unit or category matched, so it picked
  nothing. For the design's Explorer section (selection).
- **Dec 17, Stop on a folder run (owner: before v1).** While Run on folder runs, Stop beside "Running N of M…" starts
  no more files. The files done keep their results, the rest show "not run", the line reads "Run <time>, stopped after
  N of M files", and the partial report is the one kept with the sets. The up to three files the core is reading finish
  there and their results are left out. For the design's Report section.
- **Dec 17, files a set isn't for are never opened (owner: "the checks are still walking files that don't match").** A
  folder run lists a file none of its sets is for as not for this file without asking the core, the core's folder run
  checks the sets' file patterns before opening a file, and `tlmbench check` does the same. Before, each file was opened
  (and its cache built) and then left out. For the design's Rules and checks section (set file patterns).
- **Dec 17, + Rule (owner: "a rule still creates a check").** The Rules & checks panel's + Rule opens Event rules (yours,
  else a new one for any file) with a new rule row last, in focus, as a channel's Mark when… does. Before, it opened an
  empty new set named Event rules, beside yours, and the row added there was whatever its buttons picked. For the design's
  Rules and checks section.
- **Dec 17, a failed summary check says where (owner: yes, in v1).** A summary check that fails keeps the place its
  number comes from (`at`, a span in ns): the earliest sample of a `max` or `min`, the gap of a `longest_gap`, the
  moment of a `first_time` or `last_time`; none for a mean or a percentage, nor for a pass. A click on the row goes there
  (no ▲ ▼: one place), and its result ends "at <time>". Kept check results from before are read again (their key
  changed). For the design's Rules and checks section (summary checks).
