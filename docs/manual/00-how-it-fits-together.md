# How it fits together

TelemetryBench is one engine, the **core**, with several ways to use it. This chapter shows how data gets in, what happens to it, and the ways to get it out. It ends with short recipes for common jobs. Each recipe links to the chapter with the details.

![Every kind of data goes through one core, which reads it once into a cache. The app, the command line, Python and a browser tab all ask that core, and each can write data files, HTML exports, images or shared settings.](../images/manual/overview/fits-together.svg)

## The core reads your data once

When you open a file, the core decodes it once into the app's **cache**. The cache holds the values plus min/max summaries, so zooming through hours of data stays fast. After that, everything reads from the cache. Your file is never changed, and nothing is written next to it unless you ask: **Share** writes settings into the folder's `.tlmbench/`, and exports write where you choose. A read-only folder works fully.

The same core runs everywhere, so the same file gives the same answers in each place:

- **The desktop app**: everything in this manual.
- **The command line** (`tlmbench`): for scripts and CI; [chapter 16](16-command-line.md).
- **Python** (`pip install tlmbench`): read into NumPy or Arrow; [chapter 17](17-python.md).
- **A browser tab**: the core compiled to WebAssembly, with nothing to install. It powers browser-only mode ([chapter 18](18-browser-only.md)) and the viewer inside an HTML export ([chapter 12](12-exporting.md)).

## Getting a format in

Most files open as they are. For the rest, you describe the format once and every file in that format opens the same way after that.

![Which way a format gets in: CSV, TSV, Parquet, HDF5, MAT and .tlm open as they are. Fixed-size records or framed packets need a descriptor, plus a payload plugin when a payload needs code. A layout the file describes itself can be turned into a descriptor by a script. Anything else needs a decoder plugin.](../images/manual/overview/which-way-in.svg)

- **CSV, TSV, Parquet, HDF5, MATLAB `.mat`, `.tlm`**: open directly. A CSV, an HDF5 or a MAT file goes through the import dialog the first time its header (or set of arrays) is seen ([chapter 3](03-opening-data.md)).
- **A descriptor** is a small TOML file that says where each field sits in a record or a packet: its type, unit and scale. Write it by hand, or build it in the **Format descriptor** form, which shows the decoded rows as you go ([chapter 3](03-opening-data.md); every key is in the [formats guide](../developers/formats.md)).
- **A payload plugin** handles one part a descriptor can't, such as a compressed or custom-encoded packet payload. The descriptor still does the framing and checksums, and names the plugin for that packet type or field.
- **A decoder plugin** reads a whole format the descriptor can't express. It is a sandboxed `.wasm` file you drop in the plugins folder ([chapter 3](03-opening-data.md#plugins); writing one is in the [plugins guide](../developers/plugins.md)).

**When each file lists its own fields in a header**, you often don't need a plugin. A short script can read the header and write the matching descriptor, and the app then opens the file through it. Run the script once per layout; files with the same layout share the descriptor.

## Getting data out

| You want | Use | Details |
| --- | --- | --- |
| The samples in another tool (MATLAB, Excel, pandas) | **Export data…**: CSV, Parquet, Arrow IPC, HDF5 or MAT; or `tlmbench convert` | [Chapter 12](12-exporting.md#export-data) |
| The charts from a Python script or a notebook | `rec.show()` opens them in the browser, or under the cell | [Chapter 17](17-python.md#show-the-charts) |
| The numbers in your own Python code | `tlmbench.open(…).read(…)` gives NumPy arrays | [Chapter 17](17-python.md) |
| To show someone a view who doesn't have the app | **Export to HTML…**: one file, or a folder for a web server | [Chapter 12](12-exporting.md#export-to-html) |
| A picture for a report | **Save the view as an image…**: PNG or SVG | [Chapter 12](12-exporting.md#save-the-view-as-an-image) |
| Your team to see the same layouts, checks and formats | **Share…**: into the folder's `.tlmbench/`, which you can commit to git | [Chapter 11](11-sharing.md) |

Every export is a static file: it opens without TelemetryBench and runs nothing on a server.

## Live data is recorded raw

A live source (serial port, UDP, TCP, a file another program is still writing, or a replayed recording) is saved exactly as its bytes arrive. Nothing is translated. The live view decodes that growing file with the descriptor or plugin you picked when connecting. When you're done, the recording is an ordinary file that reopens the same way.

![A live source's bytes go unchanged into a raw recording with a copy of its descriptor. A decoder reads that file as it grows and feeds the live view. Later the same file reopens like any other.](../images/manual/overview/live-recording.svg)

The recording keeps a copy of its descriptor, so it reopens even on another computer. [Chapter 10](10-live.md) covers connecting, following and recording.

## Recipes

**Open a folder of CSV logs the same way every time.** Open the folder, open one file, and set the time column and rate in the import dialog. The app remembers those settings for that header. **Share…** the import profile so everyone who opens the folder reads the files the same way ([chapter 3](03-opening-data.md), [chapter 11](11-sharing.md)).

**Read a binary log from your own logger.** Right-click the file in Explorer › **Format descriptor…**. Add the fields and check the decoded rows. **Save** keeps it for you; **Share…** puts it in the folder for everyone. The same descriptor also decodes the logger's live stream ([chapter 3](03-opening-data.md), [chapter 10](10-live.md)).

**Read a format a descriptor can't describe.** Start from the decoder template in the [plugins guide](../developers/plugins.md), build it to a `.wasm` file, and drop it into **Settings › Plugins › Open folder**. The app reloads it when it changes. The same plugin decodes the format's live stream if it follows a growing file. The command line and Python read the same plugins folder, so `tlmbench convert` and `tlmbench.open()` open the format too ([chapter 16](16-command-line.md), [chapter 17](17-python.md#plugins)).

**Hand data to someone using MATLAB.** **Export data…** › **MAT v7.3**, choosing the time span and channels. Or, for many files at once: `tlmbench convert runs/*.bin --to mat --out out/` ([chapter 16](16-command-line.md)).

**Send a finding to someone without the app.** Place cursors around it, then **Export to HTML…** › **One file**, Light if it is big. They double-click the file and see your panes, locked to your view ([chapter 12](12-exporting.md#export-to-html)).

**Check every recording in CI.** Share a check set into the folder's `.tlmbench/`, then run `tlmbench check` on the folder in your pipeline. It exits non-zero when a check fails ([chapter 8](08-rules-and-checks.md), [chapter 16](16-command-line.md)).

**Record a test run.** **Live** › pick the source and its descriptor or plugin › **Connect**. The recording is the raw bytes, with its descriptor beside it, in your recordings folder. Reopen it from the start page's **Live recordings** ([chapter 10](10-live.md)).

Next: [Getting started](01-getting-started.md).
