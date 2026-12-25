# Sharing with a folder

Everything you define in TelemetryBench (layouts, rule and check sets, recipes, events, widgets, icons, decoders) starts as personal: it lives in the app's cache, on your computer only. To give it to a team, you share it into the recordings' folder, in a small `.tlmbench/` folder of plain files that anyone who opens that folder, and the command line and Python too, reads. This chapter says what that folder holds, how **Share…** writes it, what to do when the folder is read-only, and when a folder's code is allowed to run.

## What `.tlmbench/` holds

`.tlmbench/` sits at the root of the folder you open in Explorer. It holds configuration only: no recordings, no caches, nothing generated.

| Folder or file | What it holds | Format |
| --- | --- | --- |
| `views/<name>.tlmview.json` | Layouts: panes, channels, time range | JSON |
| `checks/<set>.toml` | Rule and check sets, one `[[check]]` table per row; a rule is a row with `kind = "rule"` (no `kind` means a check) | TOML |
| `categories.toml` | Event categories: name, colour, shown on charts | TOML |
| `recipes/<recipe>.toml` | Derived-channel recipes | TOML |
| `profiles/<profile>.toml` | Import profiles: what you chose for a CSV header or a set of HDF5 or MAT arrays | TOML |
| `decoders/<format>.toml` | Format descriptors for binary files | TOML |
| `events/<recording>.toml` | The events you added to a recording (markers, ranges) | TOML |
| `widgets/<name>/` | A widget: `widget.toml` plus its SVG or code (`widget.js`) | TOML and SVG or JS |
| `icons/` | Icons for categories and pins | SVG |
| `timemaps/<name>.toml` | How two files line up | TOML |
| `alignment.toml` | How a new pair of the folder's files lines up: a method and its channels | TOML |
| `channels.toml` | Units, decimals, value labels, limits, colours and line styles, by channel name | TOML |
| `plugin-settings/<plugin>.toml` | The settings a plugin asks for, by plugin | TOML |
| `plugins/` | WASM and native plugins the folder shares | binary |

Every key each file may hold, with its type and default, is in [`.tlmbench/` configuration files](../reference/config.md). You can write the files by hand, or have a coding agent write them and check them with `tlmbench validate`: [Working with an agent](../developers/agents.md) has prompts to copy.

TOML is for what people edit and review. JSON is for layouts, which nobody edits by hand. Every file is its own small object, so changing one rule is a one-file change. The app writes keys in a fixed order, with no timestamps, and refers to channels by name and to recordings by path relative to the folder, never an absolute path. Saving an unchanged object rewrites nothing.

That makes `.tlmbench/` suitable for version control: commit it next to the recordings, or keep it in its own repository and point the command line at it with `--config` (see [the command line](16-command-line.md)). Recordings belong in Git LFS or on a file share. Share can add the recordings' file patterns to the folder's `.gitignore` for you, in a git repository.

The `examples/recordings/.tlmbench/` folder in the repository shows each kind of file as the app writes it.

## Share…

Open the folder in Explorer, then choose **Share…**: in the Explorer's folder menu, as **Share with this folder…** in the toolbar's **Export** menu, or in **Settings** under **Shared configuration**. It is greyed until a folder is open.

The dialog lists everything you have, grouped by kind: **Layouts**, **Events you added**, **Rules & check sets**, **Event categories**, **Recipes**, **Import profiles**, **Decoders**, **Widgets**, **Icons**, **Time maps (alignment)**, **Alignment of new files**, **Channel units, limits and looks** and **Plugin settings**. Each row says how it stands against the folder:

| Status | Meaning | Default choice |
| --- | --- | --- |
| **Only yours** | The folder doesn't have it | **Leave** (pick **Share** to share it) |
| **Differs** | You and the folder both have it, and they differ | **Leave** |
| **Same** | Identical (hidden unless you tick the box at the bottom) | none |
| **Only in the folder** | You don't have it | **Use the folder's** |

An import profile goes by its own name, or by its first three columns; when several start with the same columns, the row adds what sets each apart, such as **(with temp)**. Two with exactly the same columns (a file copied by hand) show their files' names.

For a row that differs you pick **Share mine** or **Use the folder's**; for events, **Share (merges)** joins your events with the folder's. Nothing is shared and nothing overwrites a colleague's file unless you choose it. **Share all** picks Share on every row that can take it; **Clear** puts every row back to **Leave**.

The button at the bottom says what it will do, for example **Share 3, use 1**. It writes only what changed: an object that is the same as the folder's is not touched, and nothing else in the folder is written. In a git repository, **Keep recordings out of git (adds them to .gitignore)** is ticked by default.

Files in the folder that don't read are listed in red with the reason, so a broken file is visible instead of silently skipped.

### Using what the folder has

Once a folder with a `.tlmbench/` is open, the app reads it next to your own: its recipes, check sets, decoders, profiles and events appear alongside yours, and **Settings** says **Reading the folder's .tlmbench/**. Yours win a name; the folder's fill in the rest. Event categories from the folder win a shared id, so a shared rule looks the same for everyone.

### Layouts: shared views

A layout is shared from its tab: open the tab's **⌄** menu and choose **Share with this folder…**, give it a name, and it is written to `.tlmbench/views/`. A shared layout carries the panes (with the widths and heights you dragged them to), the colours the app gave its channels, the file (by its path in the folder) and the time range it was saved with. If you change a layout you opened from the folder, **Update shared copy…** writes it back, and **Save as…** keeps your own copy instead.

Shared layouts show in the **+** menu under **Shared in this folder · .tlmbench/**, and in the Explorer as a `.tlmbench` entry. They open like your own and can be pinned to the top bar. Opening one opens its file straight into the layout's tab; a file you already have open in a tab of its own keeps that tab, and the layout opens beside it.

## Read-only folders

TelemetryBench never writes next to your data except when you ask. A folder on a read-only share, a mounted image or a locked drive can still be opened and used fully: the app keeps everything it learns in its own cache.

You can't share into such a folder. When the app sees that the folder looks read-only:

- The Share dialog is titled **Export configuration**, and its button is **Export…**. It writes the same files to a folder you choose. Put that folder next to the recordings later, or point `--config` at it.
- A tab's **⌄** menu offers **Export file…** (marked **Folder is read-only**) instead of **Share with this folder…**. It saves the layout as a `.tlmview.json` where you choose.

If a folder looked writable but refused the write (a network share, a lock), the app says so and offers **Export file…** in the same note.

## Trusting a folder

A shared folder can carry things that run: code widgets and plugins. Both run in a sandbox, and both ask first.

**Code widgets.** A widget made of code can draw inside its card and read the values you give it. It can't reach files, the network or other windows. The first time a layout uses a code widget from a folder, a question appears: **Run code widgets from this folder?** It names the widget, who made it and where it came from, and **Show the code** lets you read it. Choose **Run widgets from this folder** to allow it (remembered for that folder) or **Keep as value cards** to show the widget as a plain value card. Code you wrote yourself never asks. To refuse every shared code widget on a machine, turn off **Run code widgets** in **Settings**.

**Plugins.** A folder's `.tlmbench/plugins/` is not loaded until you trust the folder. When you open a folder that shares plugins, a note says so. In **Settings**, under **Plugins**, the folder's row reads *This folder has N plugins waiting for your OK*. Choose **Trust this folder's plugins** to load them, or **Stop trusting** later. Plugins decide how files decode and align, so trust a folder only when you trust who shared it. WASM plugins can't reach your files or network. Native plugins run with your rights, so a folder's are never loaded, trusted or not: copy one into your own plugins folder and turn it on there (**On** in **Settings**) if you trust it.

![The Share dialog with rows in each status, the Share all and Clear links, and the Share N button.](../images/manual/share-dialog.png)
![The "Run code widgets from this folder?" question with Show the code open.](../images/manual/trust-widget.png)

## Channels the folder describes

A folder's `channels.toml` says what its channels mean and how they look, by channel name: unit, decimals, value labels, warn and alarm limits, colour and line. Two rigs whose files share channel names keep their own folders, each with its own limits.

- **Unit, decimals, value labels and limits:** the folder's win over yours while that folder is open. The channel editor shows them greyed with "From the folder's channels.toml". **Use mine instead** makes yours apply to that channel in this folder; **Use the folder's** goes back.
- **Colour and line:** yours win. Where you haven't set one, the folder's is the default, and the editor says it is shared in this folder.

Share writes the file from what you see: the folder's meaning (or yours, where you chose yours) and your looks over the folder's, for the channels the folder lists and those of open files you set something for. It works from a read-only folder too: the folder's entries apply, and Share offers **Export file…**. The command line's `check` and derived channels and the Python package read the same labels and limits.

## Settings a folder shares for a plugin

A plugin can ask for settings of its own, such as a gain or which bus to read ([Settings](14-settings.md#plugins)). When they belong to the data, share them so everyone who opens the folder reads its recordings the same way: under the plugin in **Settings › Plugins**, choose **Share with this folder…**, or open **Share…** and find it under **Plugin settings**. The row shows the values it will write. It writes them to `.tlmbench/plugin-settings/`, one small file per plugin.

![The Share dialog with a plugin's settings among the rows, and the values it will write.](../images/manual/share-plugin-settings.png)

- **The folder's values win** over yours for recordings in that folder. Settings shows them greyed with *From the folder's .tlmbench/*. **Use mine instead** applies yours in this folder; **Use the folder's** goes back.
- **Only values are shared.** A file you chose for the plugin stays yours, and so does any setting the plugin calls personal, such as an operator's name or a path: it is never written to a folder, nor taken from one. Look at the values in the row before you share them.
- **They count when a recording opens next.** A changed value decodes the recording again; the recording's notes say what came from the folder.
- **They ask for no trust**, as they are values and run nothing. A value the plugin can't take stops the recording from opening and says which file holds it.
- **A read-only folder** works too: its values apply, and **Use mine instead** is kept on your computer. To share, use **Export…**, as above.

The command line, Python and browser-only mode read them as well (a browser tab can't share).
