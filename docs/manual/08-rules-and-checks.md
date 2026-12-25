# Rules and checks

A *check* says what should be true in a recording and gets a verdict for each file: `motor_rpm < 5000` while the flight mode is Mission, `battery_v > 21` while armed, `max(esc_temp_1) < 80`. A *rule* is the same condition turned around: wherever it holds, it marks an event. Both are written in the expression language (chapter 5) and live together in *sets*. The Rules & checks panel shows what ran on the open file, a folder run and the Report tab compare many files, and `tlmbench check` runs the same sets in CI with the same results.

## Checks and rules

| | Check | Rule |
| --- | --- | --- |
| What it does | Passes or fails. | Marks an event wherever its condition holds. |
| Condition | **Expect**: what should hold. | **Mark when**: where to mark. |
| Result | A verdict. Violations (where the condition doesn't hold) become events tagged **Check**. | Events tagged **Rule**. No pass or fail. |
| Own setting | **Severity**: **Fail** or **Warn**. | An event **category**. |

Both can have:

- **When**: only the samples where this holds count, such as `flight_mode == 'Mission'`.
- **Grace**: how long, in seconds, the condition may break before it counts. Shorter blips are ignored. For a rule, how long the condition must hold before it marks. Bad values within 0.25 seconds of one another are one violation. Where values come less often than about five a second, in the whole recording or in the part around them, those that follow one another are one too, even past a single missing value; two missing values in a row, a good value or the end of **When** end it. One bad value on its own lasts as long as the usual time between samples, and a long gap in the recording doesn't change that.
- **Settle**: seconds to wait after **When** starts before looking.
- **Missing values fail** (checks only): off by default, so missing values are no data rather than failures.
- **First only** (rules only): marks just the first stretch where **Mark when** holds (after **Grace**), such as the first takeoff or the first time a battery drops below a level. Off by default, so a rule marks every stretch. In a set's file it is `first_only = true`.

A check's result is one of **Pass**, **Fail**, **Warn**, **Not applicable** (its **When** never held), **Can't run** (a channel it needs is missing), **Error** or **Off**. A check with a channel missing says "can't run" rather than failing.

**Summary checks** compare one number over the file with a limit: `max(esc_temp_1) < 80`, `p95(esc_temp_1) < 70`, `pct(gps_sats >= 10) >= 95`, `duration(failsafe) < 5`, `occurrences(brownout) == 0`. Its row shows the value ("max 16.2 (limit 20)").

## The expression language for checks

Checks use the same language as derived channels (chapter 5), plus these helpers that suit conditions:

- `pct(cond)`: percentage of samples where the condition is true.
- `duration(cond)`: seconds it was true, adding up sample intervals (a hole in the data isn't counted as time; use the dropout functions for that).
- `occurrences(cond)`: how many times it became true.
- `since(cond)`: seconds since it last held.
- `first_time(cond)` and `last_time(cond)`: when it first and last held, in seconds from the start: `first_time(armed) < 30` (armed within 30 s), `last_time(present(gps_alt)) - first_time(present(gps_alt)) > 600` (GPS altitude spans 10 min).
- `longest_gap(x)`, `gaps(x, seconds)` and `pct_present(x)`: dropouts, in every file format: the longest time between samples with a value, how many gaps are longer than that, and the percentage of samples present (chapter 5, Dropouts). For example `longest_gap(gps_alt) < 0.5`; with a **When**, only dropouts inside it count.
- `past_warn(channel)` and `past_alarm(channel)`: 1 where the channel is at or beyond its warn or alarm limits (chapter 5, Warn and alarm limits). A check or rule that uses them runs again when you change the limits.
- `max(x)`, `min(x)`, `mean(x)`, `median(x)`, percentiles such as `p95(x)`, and the other one-number functions.

Combine conditions with `&&`, `||` and `!`. Value labels go in single quotes: `flight_mode == 'Mission'`. Channels at different rates are lined up by holding the last value.

## Sets

A set is a named list of checks and rules, each in a group. A group takes its worst result: Fail beats Warn, which beats Error and Can't run, which beat Pass. **Not applicable** doesn't count. A set takes the worst of its groups. Groups marked **info only** show their results but never fail the set.

A set refers to channels by name, so one set works on any file that has them.

### Make a set

1. Open the **Rules & checks** panel (the rail) and press **New set**.
2. Name the set. Choose where it runs (below).
3. Press **Check** or **Rule** to add a row. Give it a name and a group (a new group name starts a group), then a severity or an event category.
4. Fill in **Expect** (or **Mark when**), and optionally **When**, **Grace** and **Settle**.

For one rule, the panel's **Rule** button is quicker: it opens your **Event rules** set (a set that runs on any file with its channels) with a new rule ready to fill in.
5. Read the grey line at the end of the row: it previews the result on the open file, for example "fails · 3× · 6.58 min · worst 7995 rpm · first at 00:25:47".
6. Press **Save**.

From a table, **Check this…** on a number of its summary opens this editor with the check filled in (chapter 4, Tables).

![The set editor: a check in Lists mode, a check in ƒ mode (its toggle reads Lists), and a rule.](../images/manual/check-editor.png)

**Lists or ƒ.** **Expect** and **When** can each be written two ways, and both save the same expression:

- **Lists**: choose "every sample of", "the max of", "the min of", "the mean of", "the median of", "the 95th percentile of", "the 99th percentile of", "the standard deviation of" or "the magnitude of", then a channel, a comparison and a value. A channel with value labels offers **is** and **is not** with a list of its labels; **outside** takes two numbers; **past its warn limits** and **past its alarm limits** follow the channel's limits.
- **ƒ**: type an expression. Suggestions complete channel names, functions and value labels, and a mistake is flagged as you type. **Lists** comes back when the expression is simple enough.

Other controls in the editor:

- The switch at the start of a row turns it on or off.
- ▲ ▼ move a row; the trash button deletes it.
- **+ From limits** adds a check for each channel's limits: a Fail check for its alarm limits and a Warn check for its
  warn limits.
- **Set as limit**, on a simple check such as `battery_v > 12` or `temp < 50`, does the reverse: the check's number
  becomes the channel's alarm limit (a Fail check) or warn limit (a Warn check). The channel's other limits stay.
- **Event categories** (at the bottom) edits colour and name of categories, and **+ Category** adds one.
- **Light export keeps raw data around its violations** takes sizes such as `3x,30s,10min`; it affects Light HTML exports.
- **Delete set** removes the set.

A quick start: right-click a channel and choose **Add check…** or **Mark when…**. The row is prefilled from the channel's limits, and **Mark when…** adds it to the set **Event rules**.

### Where a set runs

In the editor choose any of:

- **Run on every file with these channels.** Files where nothing can run don't show its results: the set is under **Not running on this file**, as **Not for this file**. Where only some groups can run, those run and the rest are folded into "N checks can't run here".
- **This file**. A new set made while a file is open starts with this ticked, so it runs on that file once saved; untick it to save the set without attaching it.
- **Whenever the layout … is in front**.

**Only files named** limits a set to some files of a folder, wherever it would run: patterns separated by commas, such as `flight-*.csv, bench-?.tlm` (`*` is any characters, `?` one; case is ignored). A pattern with a `/` matches the end of the file's path: `rig/*.csv` is the CSV files in a folder named `rig`. Leave it empty for every file. In the set's file it is `files = ["flight-*.csv"]`. A file a set isn't for doesn't count: the set doesn't run there, and the panel lists it under **Not running on this file** as **For other files**.

An import profile can also name sets, so every file with that CSV header (or HDF5 or MAT arrays) runs them (in the import dialog: **Rules and checks that run on them**). In the panel, a set that isn't running on the open file is listed under **Not running on this file**, with **Run here**; for a set you attached to the file, **Stop** takes it off.

## The Rules & checks panel

The panel shows the sets that run on the open file: set, then groups, then rows. A badge on the title shows the file's count: ✗ failed, ! warned or ✓ passed. A row shows a symbol for its result (✓ pass, ✗ fail, ! warn, – can't run, ⚑ a rule with its event count), its name and a line such as "Fail · 3× · 6.58 min · worst 7995 at 00:25:47".

- Click a row to select it and go to its first violation; click it again to go back there. **▲** and **▼** step through the others when there is more than one. Esc or a click on empty space deselects. A check that gives one number (a summary) has one place to go when it fails: where a `max` or `min` is reached, the longest gap of `longest_gap`, or the moment of `first_time` and `last_time`; its result says when ("max 9.2 (limit 5) at 00:15.000"). A summary with no one place, such as `mean`, has nowhere to go.
- The chart button on a row opens the channels it reads in a new chart, in the selected pane, or in a new table.
- Double-click a row, or press the pencil on a set, to edit it. Right-click a row for **Edit this check**, **Select** and the channel actions.
- In a tab with several files each file has its own folding row with its slot number and a badge.

Results appear in other places too: a count badge on the file's Explorer row and its tab (it flashes when a check starts failing while live; a click brings that file's tab to the front and opens this panel on it), a red dot on channels a failing check reads, each violation as an event in the charts, the overview and the Events panel, and a gauge card that says "✗ check" while the time it reads falls inside a violation. A **Checks** pane view shows the same summary as a pane, so a layout can carry it; with channels in the pane it shows only the checks that read them; with none, it also lists the sets not running on this file, each with **Run here**. Click a set's or a group's heading (or its ▸) to fold it to one line with its counts; right-click the pane for **Collapse all** and **Expand all**.

Results are cached by the file's contents and the set's version. On a read-only folder nothing is written next to the recordings.

In a browser tab (browser-only mode) everything in this chapter works but `tlmbench check`, **Light export keeps raw data around its violations** and running a set with a layout. Your sets are kept in the browser, go in and out as files, and results are worked out again when a file opens: see [Browser-only mode](18-browser-only.md).

## Live checks

When a live tab is following a source, its rules and checks run again every couple of seconds on what has been recorded, and once more when the source ends. A check that starts failing flashes the tab's badge. See chapter 10.

## Run a set on a folder

1. With a folder open in Explorer, press **Run on folder…** in the Rules & checks panel. It opens a **Report** tab in the strip.
2. Choose the **Set**, or several in the **Sets** menu (as `tlmbench check --set a --set b` does).
3. Press **Run**. It runs on every recording in the folder, three at a time. Each file is opened by the core by itself, so your other tabs are untouched. A file none of the sets is for is listed without being opened. **Stop** starts no more files: the files done keep their results, the rest say **not run**, and the line beside **Run again** says where it stopped.

A folder of mixed recordings doesn't fill the grid with "can't run": a set runs only on the files it is for (**Only files named**), and a set that runs on every file with its channels leaves out the files where none of its checks can run. Those cells say **not for this file** (`tlmbench check` lists them under each file the same way), and the pass rates count only the files each set ran on.

The **Grid** tab shows files down and each set's groups across, with a verdict in each cell; a wide grid scrolls sideways with the file names in place. Click a cell to open that file at its first violation in that group, or double-click a file's row to open it. **Run again** repeats the run; the report is kept with the set and reopens as it was. **Results as CSV…** saves the grid (in a browser tab, as a download).

### A report to print or share

**Save report…** in the Report tab writes the run as one file. For the file in front (or every file of its tab), use **Save report…** in the ⋯ menu of the Rules & checks panel. The choices are remembered:

- **Save as**: **PDF**, to print, sign and file, or **HTML**, one page that opens in any browser, light or dark, with nothing to install.
- **Charts of**: **Checks that failed or warned** (the default), **Every check** or **None**.
- **Page** (PDF): **Letter** or **A4**.

![The Report tab with Save report… open: PDF or HTML, what to chart, and the page.](../images/manual/report-menu.png)

Both hold the same things:

- **The result**: Passed, Passed with warnings, Failed, or Not complete when a check couldn't run or a file couldn't be read, with the counts. Groups marked **info only** don't count. The report of a run you stopped says how many files weren't checked, and is **Not complete** unless a check failed. It says so too when a set was renamed or deleted after the run, since its checks can't be run again.
- **The files**: a row per file with each group's verdict (click a file's name to go to its part), a line for a name, signature and date (in the HTML, when it is printed), and what each check expects. Files no set is for are named under the rows.
- **Each file**: its time span, size and BLAKE3 fingerprint (which names the exact file the results are for), and every check with its result.
- **Charts**: the value a check compares over the whole recording, with its limit and every violation marked, a close-up around the worst one, and the other channels the check reads (three strips at most; the rest are named). A check on a recipe or an expression charts that value, computed as a derived channel is. In the HTML, hold the pointer over a violation to read its times.

![A report of one file: the result, its checks, a line to sign, and a chart of each check that didn't pass.](../images/manual/check-report.png)

The rows are the checks of your sets, in their order, so to leave one out turn it off in the set. Every recording the run read is in the report: Explorer's filter doesn't change that, a set's **Only files named** does.

Files are named by their path from the open folder (`rig-a/flight.csv`), so files of one name in different folders stay apart. The path above that folder isn't in the report, since you may send it to others; a file that couldn't be read says why without it. Dates and times are UTC. The PDF looks the same on every machine (its fonts are in the file) and prints sharp at any size; characters outside Latin, Greek and Cyrillic print as a box in it, and show as they are in the HTML. In a recording without times, results count samples (`first at sample 101`), as the charts do. A file that goes away while the report is written keeps its results, and its part says why it has no charts. A live tab has no report: open its recording.

## The Report tab: pass rates and trends

The **Pass rates and trends** tab lists each check with:

- **Pass rate**: how many files passed of those it ran on ("7 of 9 files").
- **Trend (oldest first)**: a small chart with a point per file in date order, red for fail, yellow for warn, green for pass. Up is the check's value when it has one (a summary check's number, else its worst value). Click a point to open that file. The range of values is shown beside it.

Click a result in the grid to open that file at its first violation in that group. A set the file doesn't run yet starts running on it (as **Run here** does; the note's **Undo** takes it back), so Rules & checks shows the Report's result.

Sort by **Check**, **Group** or **Pass rate**, and filter by **Group**. The dates the files span show beside the filter.

![The Report tab on Pass rates and trends: several checks with pass rates and sparklines.](../images/manual/report-tab.png)

## Save a table filter as a rule

In a table pane, a filter you've set on columns can become an event rule: press **Save as rule** on the filter bar. A new rule opens in the editor in the set **Event rules**, named from the filter, with its tests as the expression (`changed` becomes `delta(x) != 0`); it runs on every file with those channels, and its matches become events. A filter that only tests blank or not blank can't be saved.

## Run checks in CI: `tlmbench check`

`tlmbench check` runs sets on recordings with the same engine and cache as the app, and writes reports. It exits with a code you can use to fail a build.

```
tlmbench check recordings/ --set "Flight acceptance" --report junit,html --out reports
```

Paths can be recordings or folders (the files in a folder, in name order). Sets are found by name in the nearest `.tlmbench/checks/` above the first path, or in `--sets-from`, or in the app's own sets. As in the app, a set runs only on the files it is for (its `files` patterns), and a set marked `runs_on_any_file` is left out of a file where none of its checks can run, so neither counts as "can't run".

| Option | What it does |
| --- | --- |
| `--set NAME` | The set to run (repeat for several). |
| `--sets-from PATH` | A folder of set files (TOML), or one (repeat). |
| `--sets-from-profile` | Also run the sets each file's import profile (CSV, HDF5 or MAT) names, so CI and the app agree. |
| `--report junit,csv,json,html,pdf` | The reports to write into `--out`. |
| `--pdf FILE`, `--html FILE` | Write the [report](#a-report-to-print-or-share) to this file. `--charts failing\|all\|none` sets which checks it charts, and `--paper letter\|a4` the PDF's page. |
| `--out DIR` | Where reports go (created if missing). |
| `--views` | With `--report html`: also write an HTML export of each file with a failing check, with the violations marked, and link the failing cells to it. |
| `--jobs N` | Files checked at once (default 1). |
| `--fail-on warn` | Count a warning as a failure. |
| `--allow-cant-run` | A check that can't run (a channel is missing) doesn't fail the build. |
| `--watch` | Watch the folders: check each new recording once its size has held still for `--settle` seconds (default 2), writing reports to `<out>/<file name>/`. Runs until stopped, or `--stop-after` seconds. |
| `--config DIR`, `--descriptor FILE`, `--profile FILE`, `--type PART`, `--recipes PATH`, `--derived`, `--expr NAME=EXPR`, `--plugins DIR`, `--native-plugin FILE`, `--cache DIR` | Shared with the other commands (chapter 16): the configuration, descriptors, import profiles, packet type, derived channels, plugins and cache to read the files with. |

**Exit codes.** The highest that applies is returned.

| Code | Meaning |
| --- | --- |
| `0` | Everything passed. |
| `1` | A check failed (a warning too with `--fail-on warn`). |
| `2` | A file couldn't be read, or a check couldn't run (a channel is missing). `--allow-cant-run` leaves the second out. |
| `3` | A configuration error: a set that isn't found, a mistake in an expression, or a bad argument. |

`tlmbench validate` lints a `.tlmbench/` folder: it names every file that doesn't read and every recipe or check whose expression doesn't parse, and exits `0` when clean, `3` on problems. With `--sample <file>` it also runs every set on that recording and names any check that can't run on it. Run it in CI before `tlmbench check`.
