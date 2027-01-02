# Reading data

This chapter is about looking at a recording once it is open: moving around in time, reading exact values, placing cursors and measuring between them, working with tables and XY plots, choosing how times are written, and playing a recording back. It ends with what the "coarse" label and the hatching mean while a file is still being read.

## Moving around

The **mouse mode** in the top bar decides what a drag on a plot does. Switch with the buttons or the keys.

| Mode | Key | A drag on a plot |
| --- | --- | --- |
| **Box zoom** | B | Zooms into the range you drag across |
| **Pan** | P | Moves the view |
| **Cursors** | C | Places cursors A and B |

In every mode, Shift-drag or middle-drag pans, and a drag on a y-axis zooms that axis.

**Box zoom.** Drag across a plot; the view glides to that range. A drag narrower than 4 pixels does nothing and says "Drag wider to zoom".

**Pan.** Drag. The arrow keys ← → pan by 15% of the view.

**Zoom with the wheel.** Scroll over a plot to zoom at the pointer. A sideways scroll pans. Under **Settings › Mouse**, **Scroll wheel zooms the charts** can be turned off (the wheel then pans and Ctrl/⌘ + wheel zooms), and the zoom speed can be changed. **+** and **−** (or ↑ ↓) zoom about the centre.

**Zoom a y-axis.** Shift + scroll zooms the axis under the pointer, or every axis of the pane when the pointer is over the plot. Drag on an axis to zoom it, and double-click an axis to go back to fitting what is in view. **Axis and scale…** in a pane's ⋯ menu sets exact limits, labels, decimals and log scale. Each axis is labelled with its channels' unit in the plot's top corner (a pane with two units has one on the left, the other on the right), unless you give it a label of its own. **Settings › Show units on axes** turns the units off.

**Back and Fit.**
- **Back** (⌥← / Alt+←, or Backspace) returns to the previous view. ⌥→ / Alt+→ goes forward again.
- **Fit** (F) shows the whole recording. A double-click on a plot does the same unless you turned off **Double-click fits the whole recording**.

**The overview.** The strip under the panes shows the whole recording. Drag in it as the mouse mode says (see chapter 2) to jump to any stretch.

**Lock** (L) stops zoom, pan and Fit from changing the time view. See chapter 2.

### End: following a live tab

In a live tab the view follows the newest data. The live strip shows **Following**. Drag its scrubber back through the session, or pan and zoom, and the view stays where you put it. The button then reads **Jump to live**, and so does the **End** key, which brings you back. Live sources have their own chapter.

## Values at the pointer

Point at a plot. A line follows the pointer across every pane, each channel chip in a pane's header shows its value at that time, and the top bar shows the time. The values come from the data, not from the drawing, so they stay exact when the plot is a summary of millions of samples.

![A pointer over three panes with the values in the chips and the time in the top bar.](../images/manual/pointer-values.png)

If **Quiet interface** is on, chip values show only while you point at a plot.

For tiles instead of chips, switch a pane to **Values** or **Chart and values** from its view button. The tiles show the values at the pointer; with the pointer away, at cursor A, or at the end of the view, as the toolbar says. A tile shows a channel's warn and alarm level as a colour and its limits as text ("alarm ≥ 35"), and a click on it opens its limits. A tile without limits says **Click to set limits** only while you point at it in the selected pane.

**A tile can show a statistic instead.** Point at a tile and press its **⋯** (or right-click it). Under **Show**, pick **Min**, **Max**, **Mean**, **Std**, **Count** or **Missing**, and under **Over**, **Whole file**, **In view** or **A–B**; or **At A**, **At B** or **A–B change**. The tile's name says what it shows ("Max · in view"). A min or max tile says where it occurred ("at 00:01:23.5"), and a click on it puts cursor A there. **Value** puts the live value back. The choice is kept with the layout, so a layout of such tiles is a summary you can open on any file.

When samples are far enough apart to see (about 6 pixels), the chart marks each one.

## Cursors A and B and Measure

![Two cursors on three panes with the Measure sidebar showing Cursors and Stats.](../images/manual/cursors-measure.png)

**To place cursors**:

1. Press C (or click **Cursors** in the top bar).
2. Click a plot to place A, and click again to place B. A third click moves whichever is nearer.

Or, in any mode, point at a plot and press A or B. Over a table row, A and B place the cursor at that row's time. You can drag a cursor line to move it, and in the overview in **Cursors** mode a click places one there.

**Clear cursors** (Esc, or the button in the top bar) removes both. Cursors are saved with the session.

Open **Measure** from the rail (⌥⌘B / Ctrl+Alt+B). It has two panels, which you can collapse or move to the other side.

**Cursors panel.** Tiles for **A**, **B**, **Δt** and **1 / Δt** (the frequency of that interval), then a table with each plotted channel's value at A, at B, and the difference **Δ**. With no cursors it says how to place them. A name cut short shows in full when you point at it. Drag a column's right edge to set its width, or the line under the table to set how tall it is. Its rows scroll under the header, so the Stats panel stays in view with many channels. Both are kept; double-click either edge to put it back.

**The Stats pane** gives the same numbers for every channel of a pane at once. Choose **Stats** from a pane's view button: a row per channel with **Count**, **Min**, **Max**, **Mean**, **Std** and **Missing**, exact. The toggle at the top takes them over **Whole file**, **In view** (the default; the numbers follow as you zoom) or **A–B** (once both cursors are placed). The line under the table says the span and how long it is. Point at a min or max for where it occurred; a click puts cursor A there. The toggle is kept with the layout, and the pane works in HTML exports. For the same numbers over every file of a folder, see [chapter 6](06-several-files.md#every-files-statistics-in-one-table).

**Stats panel.** The title says what it covers: **Stats · between cursors** with both cursors, or **Stats · visible range** without. Pick a channel in the drop-down. It shows **Samples**, **Min**, **Max**, **Mean**, **RMS**, **Std dev**, and for a channel with gaps, **Missing** and **Missing for**. The stats are exact over the range, computed in the core; while a file is still being read the panel says so and shows a percentage.

## Tables

Switch a pane to **Table** (or **Chart and table**) from its view button, or use **Charts / Tables / Both** in the top bar for every pane. For the other views, **⋯ › Every pane as ▸** offers Chart and values, Values, Gauges, Stats, Spectrum, Spectrogram and Checks, for every pane with channels. A table lists the samples in the time view, one row per sample of its first channel. **Sample** and **Time** are always columns. Other channels' columns hold their last value between their own samples, dimmed where a cell repeats the one above. The table reads its rows from the file as you scroll, and only the columns on screen: rows not read yet are blank for a moment and then fill in, and a column that just scrolled into view shows … until its values come. If reading takes longer than half a second, "Reading the table…" shows under the top bar. A band on the charts marks the rows on screen; it moves once you stop scrolling. With several tables it is the selected table's (or the one scrolled last), and it goes with its table when panes move. Point at the band to see whose rows it marks; a click selects that table.

![A table with a filter row, the match stepper and Apply to charts ticked.](../images/manual/table-pane.png)

**Select and sort.** By default a click on a column header selects the column (Shift-click for a range, Ctrl/⌘-click to add), and sorting is in the header's ▾ menu: **Sort ascending**, **Sort descending**, **Clear sort**. Turn on **Click a column header to sort** in Settings to sort with a click instead (click again to reverse, once more to clear, Shift-click to add a column). With columns selected, a bar offers **Chart**, **Table** (new panes with just those columns), **One each** (with two or more: a chart for each, in column order; also in the header's right-click menu) and **Hide**. **Columns** lists every column to show or hide, and **Autofit** sizes them.

**Filter.** Under each header is a filter box. Type a condition such as `> 1.5`, a range such as `1..2`, `blank` or `not blank`, and join conditions with `and` / `or`. `changed` keeps only the rows where the value differs from the row before, so a slow channel's repeated values are left out (`not changed` keeps the repeats; on the time column it finds repeated timestamps). A bad condition is explained in the box's tooltip. The row beneath the table's bar then offers:

- **In view** or **Whole file**: filter the rows in the time view, or every row of the file.
- **▲** and **▼**: step through the matches. The text between them says "3 of 120" or how many matches there are. Each step puts cursor A on the match and scrolls the table to it. With **Whole file**, the charts follow too.
- **Save as rule**: keeps the filter as an event rule, whose matches become events in files with these channels.
- **Apply to charts**: leave the rows the filter does not pass out of this tab's charts, autoscale, stats and value tiles. In a tab of several files every file's charts leave out the same stretch of time. The left-out stretches show hatched along the bottom of the charts, and the chart panes show a chip, "Filtered · N rows hidden", with a button to show them again. Untick it to bring them back. Gaps follow the **Gaps in lines** setting. Each tab keeps its own: another tab on the same file, or in another window, shows every row unless its own table applies a filter, and a tab keeps its filter while it is behind another. The filter and the tick are saved with the tab's layout. Derived channels, rules, checks and data exports always read every row; an image export shows the charts as they are, and an HTML export opens with the same filter applied.

**Clear sort and filters** removes them all. Sorting and filtering a large file shows progress.

**Rows and cursors.** Point at a row and press **A** or **B** to put a cursor at its time (a click on a row places nothing, as in other panes). Right-click a row for **Set cursor A here**, **Set cursor B here**, **Clear cursors**, **Copy the rows as CSV** (⌘C / Ctrl+C), and **Centre the charts on this row**. **Go to A** and **Go to B** scroll the table to a cursor. The row a cursor marks is the sample nearest it, the one the Cursors panel reads.

**Summary.** Press **Summary** in the table's bar and tick **Summary under the table** for a line per statistic below the rows, with a number for each column. It stays in view while the rows scroll, and the table grows to make room for it. In a table you made shorter, the rows come first: at least three stay in view, the summary shows the lines that fit, and ▲ ▼ or the wheel steps through the rest. With no room for even one line, the summary hides until the table is taller. In the same menu:

- **In view** or **Whole file** says which rows it covers. While a filter is on, it covers the rows the filter keeps.
- **Show** picks the statistics: **Min**, **Max**, **Mean** and **Std** to begin with, and **Median**, **p95** and **p99** (95 and 99 of every 100 samples are at or below them).

Min, Max, Mean and Std show at once. The median and percentiles, and every number over a filter's rows, need each sample to be read: the cells stay blank and the summary says "Reading… 40%" until they are in. The numbers are exact and use each sample as it was recorded, so missing values don't count. A column of names, such as a flight mode, shows –. The choice is kept with the table in its layout.

Point at a min or max for its time. Click any number for its menu:

- **Check this…** turns the number into a check: a max of 81.23 becomes `max(temp) < 81.24`, a limit just past today's number, so the check passes now and fails when a recording goes beyond it. The set editor opens on it, in the set named for the channel, to change the limit before you save. With a filter on, the filter goes into the check's **When** (a filter on the time or on blanks can't; the app says so). The check covers the whole file, whatever the summary covers.
- **Put cursor A there** (a min or a max) and **Copy the number**.

![A table's summary over the whole file, with the menu of temp's maximum open.](../images/manual/table-summary.png)

A locked view can still sort and filter tables unless you turned that off in Settings.

## XY plots

Switch a pane to **XY plot** to plot one channel against another over the time view, for example a GPS track or current against throttle. With two or more channels in the pane, the header has an **X:** drop-down to choose the horizontal channel; the rest are plotted on the vertical axis. One Y channel is coloured from early to late, with a hollow dot at the start of the view and a filled one at the end.

- **1:1** keeps one unit the same length on both axes. For a longitude and latitude pair, longitude is corrected for latitude, so a track keeps its shape.
- **Fit** returns to automatic ranges (so does a double-click).
- Scroll to zoom at the pointer, and drag as the mouse mode says. Zoom here belongs to the pane and never changes the time view. Alt-drag selects points and sets the time view to the stretch they span.
- Cursors A and B and the pointer are marked on the track.

## Spectrum and Spectrogram

Both show a channel's frequencies, worked out from its samples. Use **Spectrum** for which frequencies are in the time view, and **Spectrogram** for when each one starts, moves or stops: a motor spinning up, a resonance that comes with speed, a fault that buzzes for a second.

Switch a pane to **Spectrogram** from its view button. Time runs along the bottom as on the charts, so the pane lines up with the ones above and below it, and frequency goes up the side in Hz. The stronger a frequency is at that time, the more it stands out from the background.

![A spectrogram of a vibration channel under its chart: one frequency climbs through the recording.](../images/manual/spectrogram-pane.png)

It works like a chart: zoom, pan, box zoom, cursors A and B, **Marker here** and event markers are all there. Point at it to read the frequency and amplitude under the pointer. To look at part of the frequencies:

- Hold **Shift** and scroll over the plot, or drag up or down on the Hz axis.
- Double-click the Hz axis to see all of them again.

A spectrogram shows one channel. With more in the pane, pick it in the drop-down in the pane's header. Under the plot, a line says:

- **The colours**: the amplitudes they run between, in the channel's unit. A pure tone of amplitude 1 reads about 1.
- **The strongest** frequency in view, and when. Click it to put cursor A there.
- **The window**: how many samples each column is worked out from, and how long that is.
- **reads N% of the view**: only when the view holds more than about four million samples. Each column then comes from a few stretches of its time, so a short burst can be missed. Zoom in to read them all.
- **N% left out as unevenly sampled**: that part comes at another rate than the rest, or at none. Zoom in to it to see it at its own.

**Settings.** **Window, colours and frequencies…** in the pane's ⋯ menu has:

- **Window**: **Automatic** follows the zoom. A longer window tells close frequencies apart, and a shorter one tells better when they change. The list says what each does at this recording's rate.
- **Colours**: how far below the strongest the scale goes. 60 dB is down to a thousandth of it. Raise it to see faint frequencies, lower it to keep only the strong ones.
- **Lowest** and **Highest**: the frequencies shown, in Hz. Leave them empty for all.

![A spectrogram's settings: the window, the colours and the frequencies shown.](../images/manual/spectrogram-settings.png)

The settings and the channel are kept with the pane in its layout. Some things to know:

- Stretches with no data stay blank, as does a column with fewer than half of its window's samples. Nothing is filled in.
- It is read at the rate of the samples in view, whatever gaps are between them. When a recording changes its rate, the rate that most of the time in view has counts, and the rest is blank rather than wrong. Samples that share one time, as loggers that write a packet at a time give them, are spread evenly up to the next one.
- A channel logged less often than the recording's other channels is read at its own rate.
- The highest frequency is half that rate. Faster changes in the real signal show up as lower frequencies, as in any sampled recording.
- The steady part of the signal (0 Hz) is taken out first, so an offset doesn't hide the rest.
- A channel that never changes has no frequencies: the plot stays at its background, and the line says so.
- The view needs at least 16 values of the channel; below that the pane asks you to zoom out.
- In a file with no time, each sample counts as one second, so 0.1 Hz is a pattern that repeats every 10 samples.

A **Spectrum** is worked out from up to 16,384 samples in the middle of the view, read the same way.

A spectrogram works on derived channels, on every file of a tab, on live recordings, in HTML exports and in browser-only mode, and it follows a table's **Apply to charts**.

## Time modes and time display

Click the time range in the top bar to choose how times are written. The menu offers **Automatic** (clock, dates or seconds, chosen from the file), **Clock, from start**, **Seconds**, **Milliseconds**, **Minutes and seconds**, **Hours**, **Days**, **Weeks**, **Years**, and **Wall clock**. Wall clock needs a file with absolute time. A file with no time uses sample numbers, and the menu says so. **More in Settings…** also has **Time decimals** and **Time labels** (which charts show the time axis: automatic, the bottom chart only, or every chart).

A tab is in one of three time modes:

- **Analyze**: the default for a file. The view stays where you put it.
- **Play**: a playhead moves through the file and the view follows it.
- **Live**: the view follows now. A live tab is always in this mode.

## Play

Click **Play back** in the top bar, or press Space, to open the transport above the panes. The playhead starts at cursor A, or near the end of the view.

![The transport strip with the playhead line on a chart and on the overview.](../images/manual/transport.png)

The transport has:

- **Play** and **Pause** (Space), the playhead's time over the file's length, and a scrubber across the whole file.
- **Speed**: from ¼× up to 1 day a second.
- **Window**: 10 s, 1 min, 10 min or 1 h, the width of the view that follows the playhead.
- **Follow playhead** / **Following**. Panning or zooming stops following while the playhead keeps going; click it to bring the view back.
- **Loop A–B**: repeats the stretch between cursors A and B. It needs both cursors.
- **Stop at**: **Nothing**, **Any event**, or the event categories you tick. Playback pauses at the event; play again to go on past it.
- A close button. The view stays where it is.

The playhead shows as a line on every chart and on the overview. While it plays, tiles, gauges and readouts follow it even with the pointer on a chart, and Stats over the view follows the view; paused, they read at the pointer when you point at a chart. Each tab remembers its playhead, speed and window and restores them paused.

## Markers

Event markers are the marks you or the rules put on the recording: instants and ranges, drawn as faint lines and washes on charts and in the overview. Toggle them with **Event markers** (E) in the top bar or View menu, or per pane with **Event markers in this pane** in the pane's ⋯ menu. A tab with no events shows nothing. The Events panel, with adding and editing events, is in its own chapter.

## Coarse views and hatching while a file builds

The first time a large file opens, the app reads it once to build its summaries. This takes a while and happens at disk speed. You do not wait for it:

- The status bar says **Reading the file**. A pane that has to show the whole range before the read is done draws from the summaries it has so far and carries a **coarse** label in its header (**Drawn from summaries; the exact view follows**). The label only appears if the pane stays coarse for a moment. The exact view replaces it by itself.
- The part of the file not read yet is **hatched** and labelled with a percentage ("Reading 37%"). Panes fill in from the left as the read goes on.
- Stats in Measure say "exact stats once it's read" until the read finishes.

Reopening a file that is already in the cache skips all of this.
