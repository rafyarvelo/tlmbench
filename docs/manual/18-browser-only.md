# Browser-only mode

Browser-only mode is TelemetryBench in a browser tab, with nothing to install. It is the same interface as the app, with the core compiled to WebAssembly and running in the page. Nothing is uploaded (the page has no server behind it), and nothing is written beside your data. Choose a file or drop one on the page. It is a good way to look at a recording on a machine where you can't install software, or to give someone a link.

![Browser-only mode: a CSV chosen in the page, read in the tab, four panes](../images/app-browser.png)

## What it reads

- **CSV**, by the decoder's own reader, so units in the header, the time column and time that goes backwards read as in the app.
- **Reference files** (`.tlm`), with their own header, descriptor and time code.
- **Parquet**: snappy, LZ4, gzip, brotli and Zstandard, with the app's rules for the time column, units and nulls. The reader is a separate module of about 1 MB that the page fetches only when a Parquet file opens.
- **MATLAB files** (`.mat`) saved as v5 or v7 (MATLAB's default), read as the app reads them. A v7.3 file, and any HDF5 file, needs the app: the HDF5 library doesn't run in the page.
- **Fixed-width and packet files through descriptors**. A descriptor is kept in the browser and found by file name.
- **WASM plugins** (decoders, payload decoders and alignment methods), run in the browser's own WebAssembly engine under the app's sandbox limits. Add one in **Settings** under **Plugins** with **Add plugin…**; **Remove** takes it away. A native plugin shows *Needs the app: a browser tab runs WASM plugins only*. A file or setting a plugin asks for is found in the open folder or set in **Settings › Plugins**, as in the app, and kept in this browser. Settings the folder shares for a plugin win over yours, as in the app, until you choose **Use mine instead**; sharing your own needs the app.

A CSV or MAT file opens through the **import dialog** the first time its columns are seen, as in the app (see [Opening data](03-opening-data.md)): the time column or array, names, units, categories, types and the rate. The choices are kept in this browser by the file's header, so a file with the same columns opens with them without asking; **Import settings…** in a file's right-click menu changes them, and **Settings › Import profiles** lists and forgets them.

**Derived channels** and a channel's **scale, offset and missing values** work as in the app (see [Derived channels](05-channels.md#derived-channels) and [Missing values and gaps](05-channels.md#missing-values-and-gaps)): **Derive…** is the **ƒ** in Explorer's header, in the selection bar and in a channel's right-click menu, and the channel's settings have **Scale**, **Offset**, **Treat as missing**, **Valid from**, **Valid to** and **Missing when**. Your recipes are kept in this browser, and an open folder's are used beside them (yours win a name); **Recipes and profiles…** in Explorer's **⋯** lists, exports and imports them, and **Reset app…** forgets them. A recipe is computed again each time its file opens, since the page keeps only the file's own values. For a descriptor's channel with a scale, the values that **Treat as missing**, the range and the condition compare are the scaled ones (the app compares the stored integers).

**Rules and checks** work as in the app (see [Rules and checks](08-rules-and-checks.md)): **Rules & checks** in the rail, the set editor with its preview, **Mark when…** and **Add check…** in a channel's menu, violations and rule events marked on the charts and the overview, the **Checks** view and check tiles, and **Run on folder…** with its Report. The page runs the app's own check code, so a set gives the same verdicts, counts and times here as in the app and in `tlmbench check`.

![Browser-only mode with Rules & checks open: a flight that fails its battery check, the violations marked on its charts.](../images/manual/browser-checks.png)

- **Your sets are kept in this browser**, and **Reset app…** forgets them. The **⋯** of Rules & checks has **Import sets…** and **Export a set ▸**: each set is a `.toml` file, the same as in a folder's `.tlmbench/checks/`, so a set made here can go to a folder, to the app or to `tlmbench check --sets-from`.
- **An open folder's sets** run on its files, read-only. Edit one and your copy is kept in this browser under the same name and wins; delete your copy and the folder's is back. A set file that doesn't read is left out without a message (the app names it in Settings, and `tlmbench validate` does too).
- **Results last as long as the tab.** They are worked out again when a file opens (the app keeps them in its cache).
- **A big file** is checked beside the page, not in it, so you can keep looking at charts. A check needs memory for the channels it reads, on top of the open file's own: when the tab runs out, Rules & checks says so and the app is the place for that file.

**Saved layouts** work as in the app (see [Tabs](02-the-window.md#tabs)): **Layouts** in the rail, **Save as…**, **Save layout**, **Revert changes** and **Rename…** in a tab's **⌄** menu, the **+** menu, pins, and **Open with layout ▸** in a file's right-click menu.

- **Your layouts are kept in this browser**, with the tabs you had open, and **Reset app…** forgets them. They aren't the app's own list: another browser, and the app on the same computer, have theirs.
- **An open folder's shared views** (its `.tlmbench/views/`) are listed beside yours and open their files, panes and time range. They are read-only here: **Save as…** keeps your own copy of one you changed.
- **Export file…** in the tab's **⌄** menu downloads the layout as a `.tlmview.json`. Put it in a folder's `.tlmbench/views/` and everyone who opens the folder sees it.
- **Open file…** in Layouts opens a `.tlmview.json` somebody sent you, and so does dropping one on the page. It joins your layouts (the page asks before it replaces one of the same name, and says when that one's tab has unsaved changes, which go too). When the open folder has the files it was made on, they open with it, lined up and at its time range; otherwise it shows on the file in front. The page takes only what a layout can hold from the file, and says why when it can't open one; the others you dropped with it still open, and the last one shows. Recipes the layout plots are added only when you press **Add recipe**.

![Layouts in a browser tab: a layout of yours, open, and a view the folder shares.](../images/manual/browser-layouts.png)

**Several files in one tab** work as in the app (see [Several files in one tab](06-several-files.md)): **Open together**, **Compare**, **Add to this tab**, **Make primary**, and a packet file's types in one tab. Channels, tables, XY and derived channels read across the files.

- **Alignment** runs the app's own methods in the page: **Align starts**, **Same clock**, **Offset**, **Sync points**, **Event matching**, **Cross-correlation**, **Time channel**, and an alignment plugin, run in the same sandbox as a decoder (256 MB and 2 s a call, as in the app).
- **How a pair was left is kept in this browser**, by what the files hold: rename a file and it still opens lined up. **Reset app…** forgets it. When the browser has no room for it, the page says so.
- **An open folder's alignments** (its `.tlmbench/timemaps/`, and its rule for new files) are used when you have none for the pair. A tab finds them by the files' names in the folder, so a file renamed since it was shared isn't matched (the app also knows it by its contents).
- **Memory**: every file in a tab is held whole, so two big files need the room of both. When the page runs out, the app is the place for them.

![Two flights in one browser tab: a slot each in Explorer, the Alignment section open on the second, and their altitudes in one pane.](../images/manual/browser-together.png)

**Events** work as in the app (see [Events](07-events.md)): **Events** in the rail with its filters and groups, **Marker at A** and **Range A–B**, **Marker here** in a chart's right-click menu, names, categories, notes and deleting, and marks on the charts, the overview and tables.

- **Events you add are kept in this browser**, by what the file holds: rename or move the file and they are still there. Read the file another way (another time column or rate in **Import settings…**) and it counts as another recording, as in the app. **Reset app…** forgets them.
- **An open folder's events** (its `.tlmbench/events/`) are listed beside yours, tagged **Shared** and read-only. A tab finds them by the recording's name in the folder, so a file renamed since they were shared shows none (the app also knows it by its contents).
- **Events the file makes** come from a column marked **Events** in the import dialog, or from a descriptor's event fields.
- **Event matching** in the Alignment section lines two files up by the events you added to both.
- **To pass events on**, press **Export your events** (the arrow in the panel's title row). It downloads the events you added to a file as a `.toml`. Put it in the `.tlmbench/events/` of the recording's folder, and everyone who opens that folder sees them as **Shared**. When a file of that name is there already it holds somebody's events: share yours from the app, which adds them to it. With several files in the tab it asks which file's. Open the folder rather than a single file first, so the download names the recording by its place in the folder.

![Events in a browser tab: a marker of yours beside the folder's shared takeoff and turn, all marked on the charts.](../images/manual/browser-events.png)

The parse runs in a Worker, so a big file doesn't freeze the tab. What was read is kept in the browser's private storage; the same file opens from it next time, and a reload brings back the files that were open. **Settings › Clear cache** empties it.

## Folders

In browsers that have the folder picker (Chromium-based browsers; not Firefox or Safari), **Open folder…** lists a folder in Explorer, read-only: the picker asks for read access only, and nothing is written to the folder. Sub-folders and the files the app can read are listed; dot folders are left out. A file opens from its handle. The folder is remembered, and after a reload the browser asks for permission again. Where there is no picker, the start page says so and offers **Open recording…**.

A folder's `.tlmbench/` is read too, read-only: its event categories, widgets and icons are used as in the app, its `channels.toml` gives channels their unit, decimals, value labels, limits and colours as in the app, its `plugin-settings/` give its plugins their settings, and its `decoders/` are found first when a binary file needs one. Its recipes and check sets are used beside your own. Plugins the folder shares load only when you trust the folder. Its shared views are listed in **Layouts**, and its events in **Events**.

**Run on folder…** in Rules & checks runs sets on every recording in the folder, as in the app: up to three files at a time, fewer when they are big. It carries on at full speed while you use another tab. A file it only reads for the report isn't kept in the browser's storage. Each set's last report is kept, apart from your settings, so it is there after a reload; **Reset app…** forgets it with **Things the app remembers**. If the browser has no room for it, the page says so and the report lasts until the tab closes. **Results as CSV…** saves as a download.

![The Report in a browser tab: a verdict for each flight and group.](../images/manual/browser-report.png)

## What the browser builds don't do

This is the one complete list. It covers both browser builds: browser-only mode (this chapter) and the viewer of an HTML export ([Exporting](12-exporting.md)). A browser build shows only controls that can act: what isn't on this list works as in the app. Each item says whether it **needs the app** (a browser page can't do it) or comes **later** (planned for a browser page, not in this release).

### Browser-only mode

Needs the app:

- **Live sources**: connecting, recording a session, triggers and file playback as a live source. No Live in the rail.
- **Writing anything beside your data**: Share… and Update shared copy… in the tab menu, and sharing a descriptor to the folder. A folder is read-only in a tab; Export file… saves a layout as a download.
- **Native plugins**. WASM plugins work.
- **Export to HTML** and **Export data**. Save the view as an image works, and saves as a download.
- **A check report as PDF or HTML** (Save report…). The Report's **Results as CSV…** works.
- **Windows**: more than one window, dragging a tab out, linking time views or cursors between windows. A tab can't be dragged between browser tabs.
- **Browser access** (another browser showing the app's core), the menu bar, Install command-line tool, opening files from the file manager (Open With, double-click).
- **Showing the cache, a folder or a file in the file manager** (Show in Finder). Settings › Clear cache empties it.

Later:

- **File stats**: every file's statistics in one table.
- **A phone layout**: the page works on a phone, laid out as on a computer.

### The HTML export viewer

An export is a finished picture of a recording: the viewer edits nothing. Besides what browser-only mode can't do, it leaves out:

- **Opening other files**, the start page and new tabs. It opens what the export holds.
- **Editing**: layouts (it opens Locked; Unlock rearranges panes for this visit only), channels' display settings, events, rules and checks, derived channels. Derived channels the layout shows were computed when the export was made.
- **Exporting again**. Save the view as an image works, and saves as a download.
- **Settings beyond the look**: event categories, icons, plugins, import profiles, the cache and Reset app….

Pan, zoom, Back and Fit, cursors and Measure, Play, the pane views, events with their category chips, the checks summary and a table's sort and filter work as in the app.

## Hosting it

The page is a folder of static files with relative paths. Serve it from any folder of any static host. The release has `tlmbench-<version>-browser-site.zip`; to build it yourself:

```sh
just browser-site          # builds app/browser/dist
python3 -m http.server --directory app/browser/dist
```

and open `http://localhost:8000`. A browser runs WebAssembly and Workers only from a web address, not from a file opened from disk, so the folder needs a host or a local server. For GitHub Pages, publish `app/browser/dist` with the standard Pages action.

![A browser tab with a folder open in Explorer and the file's panes.](../images/manual/browser-folder.png)
