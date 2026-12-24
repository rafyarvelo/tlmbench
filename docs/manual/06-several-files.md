# Several files in one tab

A tab can hold more than one recording on a shared timeline. Use it to compare two runs, to line up a logger with an external GPS, or to read a channel from one file against another. To find the odd run among many, start with [every file's statistics in one table](#every-files-statistics-in-one-table), at the end of this chapter. Each extra file takes a numbered slot, and an alignment method says how its clock maps onto the first file's. Nothing in the data is rewritten: the shift is applied when values are read, so changing it is instant.

## Slots and names

The first file in a tab is the **primary**, slot 1. It defines time zero, and its channels keep their plain names. Each other file takes the next free slot, and its channels read `accel_x·2`, `accel_x·3` and so on. Layouts store these numbered names, so a saved layout works for any pair of runs.

What you see is friendlier: with more than one file in the tab, a channel reads `flight-2 · accel_x` (the file's short name, then the channel) in chips, legends, tables, readouts and event labels. A file's **Channel prefix** (below) changes the short name.

In Explorer the channel tree gains a file level. Each file's row shows its slot number and how it is aligned ("2 · same clock"), and every file closes from its own row. The tab's row ("flight-1 + flight-2") acts on every file: its **Add**, **Chart** and **Table** on hover and its right-click's channel actions take all the files' channels. A file's own row, right-clicked, offers the same for that file's channels alone.

**Make primary** swaps a file into slot 1. Channel names, sort and filter settings and colours are renamed to match, and the other files are re-measured against the new primary. Closing the primary promotes the lowest-numbered remaining file.

## Put files in one tab

**Open together.** Select two or more files in Explorer (⌘-click or Shift-click on a Mac; Ctrl-click or Shift-click on Windows and Linux), then press **Open together** in the selection bar. The first file is the primary; the others go on its timeline. The new tab is named after its files ("flight-1 + flight-2"). If any of them is a CSV, HDF5 or MAT file the app hasn't seen before, the import dialog asks about it first. The tab starts light, like a starter layout: at most eight channels in four panes, the channels the files share first (each pane holding every file's copy), then channels only one file has.

**Open each with layout.** To look at several runs the same way, select the files in Explorer, right-click one of them and choose **Open each with layout ▸**, then a saved layout (yours, then the folder's shared ones). Each file opens in a tab of its own, laid out with that layout; **Open together** puts them in one tab instead. With more than eight files the app asks "Open N tabs?" first. A file that already has a tab with that layout is not opened again.

**Add to this tab.** With a file already open, right-click another file in Explorer and choose **Add to this tab**. A file open in a tab of its own can join too; its own tab stays. If the files were logged in one session (their recording clocks overlap) they start on **Same clock**; otherwise they start on **Align starts**.

**Compare runs.** Select exactly two files and press **Compare**, or right-click a file and choose **Compare with** the file in front. It opens a tab with the starts aligned and one pane per channel both files have (the first of each group, up to four). **Save as…** keeps it as a layout.

**Chips.** In a tab with several files, right-click a channel chip for **From file N · name** (read this channel from that file instead) and **Add from every file** (every file's version of it in the pane). A pane's ⋯ menu has **Duplicate for file N**.

![Explorer with two files in a tab, slot numbers and "same clock" on the rows, and a pane with both files' channels.](../images/manual/slots.png)

## Alignment

Click the row of any file but the first in Explorer, or right-click it and choose **Alignment and channel prefix…**. Its Alignment section opens under the row.

![A file's Alignment section after cross-correlation: method, note, Fit, residuals plot, Now, Nudge, Lock.](../images/manual/alignment-section.png)

Choose a method in **Alignment**:

| Method | What it does | When to use it |
| --- | --- | --- |
| **Align starts** | Both files start at the same moment. | Comparing separate runs. |
| **Same clock** | No shift: the recording clocks agree. | Files logged in one session. |
| **Offset** | Starts aligned, then shifted by the seconds you type (**Seconds after file 1 starts**, may be negative). | Clocks that were never synced. |
| **Sync points** | You say which moment in file 1 matches which in this file. Two points give an offset and clock drift; more follow the points piece by piece. | Any pair where you can see the same event in both. |
| **Event matching** | Pairs events with the same name in both files, in order, and fits the shift to them. **Event name** picks which; **Automatic** looks for one both have. | An armed flag or a step that both files recorded as an event. |
| **Cross-correlation** | Matches a channel both files have, in windows, to find the offset and track drift. **Channel** picks it, or **Automatic**. | Two loggers that saw the same signal. |
| **Time channel** | Reads a time channel both files record (such as a GPS time of week, in seconds) as the map. **In file 1** picks it there, **In this file** when this file names it otherwise (Same name by default). | Files that record absolute time as data. |
| *plugin name* **(plugin)** | An alignment plugin you installed. **Parameters** takes the JSON text the plugin expects. | Anything custom. **Settings › Plugins** lists what is installed. |

When a method can't work it says why under the box, for example "Both files need a channel named …", "No clear match on … (r = 0.31)" or "The files don't overlap on that channel".

### Add sync points

1. Choose **Sync points**.
2. In the chart, put cursor A on a moment in file 1.
3. Put cursor B on the same moment in this file as it is drawn now.
4. Press **Add a point from cursors A and B**. The list shows each point as "12.40 s → 12.90 s".
5. Repeat for more points. Each **×** removes one.

### Fit, residuals and preview

Event matching, cross-correlation, Time channel, Sync points and plugins report how well they fit:

- **Fit** is a percentage; a note names what was matched, for example "Matched on accel_x: +1.2 s, r = 0.98".
- The **residuals plot** has time across and the leftover error of each matched point up, in milliseconds, with a line at zero. The two numbers beside it are the highest and lowest residual. Points close to the line mean a good fit.
- The result is drawn straight away with **Showing the result.** Press **Keep** to accept it or **Undo** to go back to the map you had.

**Now** shows the current shift (and clock drift in ppm, when the map has one).

### Nudge, lock and prefix

- **Nudge** moves the file earlier or later on top of any method. Set the step in seconds (default 0.01) and press **−** or **+**.
- **Lock** freezes the file's alignment. While locked, the method, offset and nudge are disabled and nothing re-estimates it.
- **Channel prefix** sets the file's short name for channel labels. Leave it empty to use the file name.

A pair of files you aligned before opens the way you left it, with your knots. **Share…** writes the alignment to the folder's `.tlmbench/timemaps/` so a colleague gets the same one.

A new pair, one never aligned before, can line up by a rule instead of the default. Align one pair the way you want (for example **Time channel**, `gps_time` in file 1 and `GPS_TOW` in this file), then click **Use for new files in this folder** under the method. From then on, a file from that folder added to a tab lines up that way at once, and its Alignment section says **From your rule for new files in this folder**. **Share…** writes the rule to the folder's `.tlmbench/alignment.toml`, so everyone with the folder gets it; theirs says **From the folder's rule for new files**. Your rule wins over the folder's, and a pair's own saved alignment wins over both. When a rule doesn't fit a file (it has no such channel, say), the default applies and a note says why. **Stop using for new files** takes your rule away.

## Events, checks and rules across files

Every file's events show on the tab's timeline through its alignment, labelled with the file, with file chips in the Events panel to filter by file. A new event goes to file 1, unless the selected pane holds only another file's channels; the event editor's **File** moves it. Each file's check sets run on that file, and the results are put on the tab's timeline through the map. The Rules & checks panel lists each file of the tab as a section of its own, with its slot number, name and a count of failures or passes; open one to see that file's results.

## Tables and XY across files

- **Tables.** Rows are counted by the first column's file. A column from another file shows its last value held between its own samples, and a cell that repeats the one above is dimmed. You can sort and filter by those columns.
- **XY.** An XY pane can pair a channel from one file with a channel from another on the shared timeline, at the X channel's samples, holding the Y channel's value.
- **Derived channels.** A recipe can read another file's channel by its numbered name (`"Close·2"`) or its short name; see chapter 5.

## Lock the view

The **Lock** button on the top bar (press **L**) locks the time view so zoom, pan and fit can't change it. With **Settings › Mouse › Also lock the layout** on, panes and their channels stay put too: no moving, adding, closing or resizing. It is separate from a file's alignment lock.

## Every file's statistics in one table

The **File stats** tab has a row for each file and the statistics of the channels you pick across, so the run that differs from the others is easy to find. It only reads: nothing is plotted, lined up or written.

**To open it**, use the one nearest to hand:

- **+** in the tab strip, then **File stats** for every file in the open folder, or for the files open in tabs.
- The folder's menu at the top of Explorer, or a right-click on a folder in the tree. The folder's sub-folders are included.
- A right-click on several files selected in Explorer: just those.

The files are read as soon as the tab opens, three at a time, and rows fill in as they come. **Stop** starts no more files and keeps the ones read; **Read the other N** goes on. What was read is kept while the app is open, so coming back to the tab or showing another number is immediate. A new channel or a file whose size changed is read then. When you change import settings, a recipe, a channel's scale, or a limit that a derived channel uses, the numbers it touches are read again by themselves. **Read again** reads every file. Your other tabs are not touched.

<!-- The picture is made on a machine with a browser: node app/ui/tests/shots.js docs/images/manual --manual file-stats
![The File stats tab: a row per flight, three channels with Min, Max and Mean, and the flight whose temperature stands out marked.](../images/manual/file-stats.png)
-->

**Choose what it shows.**

- **Files**: every file in the folder, or the files open in tabs. The table follows both: a file that arrives gets a row, and **Read the other 1** reads it.
- **Channels**: tick the ones to show; type part of a name to find one. A channel only some files have says so ("in 7 of 9"). To start with, the table has the selected pane's channels, else the first three. Text channels have no statistics and are left out.
- **Numbers**: **Min**, **Max**, **Mean**, **Std**, **Count** and **Missing**, over the whole file and exact. Min, Max and Mean show to start with; your choice is kept for the next table.

**Find the odd file.** A number far from the other files' is marked in the warning colour, with ▲ for above and ▼ for below, and **Stands out** at the row's end names it. "2 stand out" above the table puts those rows first. A click on a column's heading sorts by it: the largest first, and again for the smallest first. Files without that number stay at the bottom.

A number stands out when it is more than six times the usual distance from the middle file's value, where the usual distance is the middle one of all the files' distances. It takes at least five files with that number to tell. It is a hint about where to look, not a check: for a limit that must hold, use a check set on the folder ([Run a set on a folder](08-rules-and-checks.md#run-a-set-on-a-folder)).

**Open a file from its row.** Click its name, or double-click the row. Click a **Min** or a **Max** to open the file with cursor A where it occurred.

**When files differ:**

- A file without a channel shows –.
- A file that gives a channel in another unit than most shows its own unit beside the number, and that number is not compared. Nothing is converted. A file with no unit is taken to have the others'.
- A file that can't be read keeps its row, with the reason. The other files are not held up.
- A packet file with several packet types has a row for each. A click on one opens the file's tab, with that type's channel.
- Import settings, scale and offset, missing values and derived channels apply as they do when the file is open.

**Save as CSV…** writes the table as it is sorted, with every digit. `tlmbench stats` makes the same table without the app ([chapter 16](16-command-line.md)). Browser-only mode doesn't have the tab.
