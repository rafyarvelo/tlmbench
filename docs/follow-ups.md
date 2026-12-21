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
- **Dec 21, no limits guessed from a channel's name (owner's macOS pass: "fix all these things").** The starting limits
  for common channels (battery and cell voltage, ESC temperature, current, rpm, GPS, roll and pitch) are gone: a 4-cell
  `battery_v` read as an empty 6-cell pack and painted good data red. A channel has limits only when you or its folder
  set them. For the design's Live section (Value board and limits: drop "Sensible starting limits exist…").
- **Dec 21, an HTML export draws as the app did (owner's macOS pass).** The export's manifest carries each exported
  channel's limits, look (alias, colour, line, unit) and decimals, and its value labels, as the app showed them, and the
  viewer takes them as its settings. Before, the viewer had none of yours and painted a channel by the built-in limits.
  For the design's HTML export section.
- **Dec 21, a channel's decimals come from its whole file (owner's macOS pass).** The decimals a channel's values show
  are learned from the whole file's range once it is read (the first view drawn until then), so the same file shows the
  same decimals each time it opens. Before, they came from whichever view or table read drew the channel first (59.99
  one day, 59.990 the next). For the design's Values section.
- **Dec 21, the tank gauge's number is at its right.** The tank sits at the tile's left and its number ends at the
  right, so a long value has room (33.96 lost its first digit); a value over eight characters is drawn smaller. For the
  design's Gauges section.
- **Dec 20, time that goes backwards is placed after, not held (owner: fix what the stress files found).** Where a row
  or record reads earlier than the latest time so far (a restarted logger: an uptime back at 0, a clock at 2000 until
  GPS sets it), it and the rows after it follow the latest time, one usual interval on, keeping their own spacing,
  until the file's own time passes them again. Before, each was held at the latest time, so every boot after the first
  stacked at one instant (98% of a 25M-row file with 500 power cycles). Still flagged, never reordered; the time column
  keeps the numbers as written. CSV, Parquet, HDF5 and MAT caches and packet indexes are built again once. For the
  design's Files section (time going backwards).
- **Dec 20, what was left out is said (stress `damaged`).** A note says how many rows were left out for a time that is
  missing or doesn't parse, how many packets were damaged (and bytes in no packet), and, for a column of numbers with a
  few cells that aren't numbers, how many and the first. Such a column stays numbers when 99% of its sampled cells
  parse (one `#VALUE!` in the first 10,000 rows made it text, and then it was left out). For the design's Files section.
