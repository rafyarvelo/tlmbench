# Python

The `tlmbench` Python package is the same core as the app and the command line, as a library. Use it to read a recording into NumPy or Arrow, ask for what the app draws, compute exact statistics, run check sets, convert, export HTML and show the charts, all from a script or a notebook. It reads the same recordings and the same `.tlmbench/` folder, and it never writes beside your data. The app itself never runs Python: scripts run outside it and hand results back as files the app already reads.

The full list of functions and their signatures is in [`docs/python-api.md`](../python-api.md), generated from the package's docstrings. This chapter shows how to use them.

## Install

```sh
pip install tlmbench
```

It needs Python 3.10 or later and NumPy 2. Install `pyarrow` as well (`pip install pyarrow`) if you want `to_arrow()`.

There are wheels for macOS, Windows x64 and Linux x86_64. Elsewhere `pip` builds the package from source, which needs Rust and CMake, and that copy can't show charts: it has no viewer in it.

## Open a recording

```python
import tlmbench

rec = tlmbench.open("flight.bin", descriptor="formats/flight.toml")
rec.channels       # a list of Channel(index, name, unit, dtype, category)
rec.samples        # the number of samples
rec.t_first, rec.t_last   # nanoseconds
```

`open(path, descriptor=None, cache=None, config=None)` opens CSV, Parquet, HDF5, MAT, `.tlm` and descriptor-described binary files. The first open decodes into the app's cache, shared with the app and the command line; later opens are fast. `descriptor` names a format descriptor for a binary file. `config` is a list of `.tlmbench/` folders to read instead of the nearest one above the recording. `cache` overrides the cache folder.

**HDF5 and MATLAB v7.3 files.** The app and the command line read these in a process of their own; Python reads them inside your script, as h5py does, so a badly damaged file can stop the script. For files you don't trust, run `tlmbench info <file>` first: it decodes the file safely into the shared cache, and `open` then reads it from there.

`open` also takes `plugins` and `native_plugins`, for files that need a plugin: see [Plugins](#plugins) below.

**Times.** Methods take times as seconds from the first sample (a number, or text such as `"10 s"` or `"250 ms"`), or as ISO 8601 text. Results carry times as integer nanoseconds (`time_ns`). Channels are given by name or by index.

## Plugins

A file that needs a decoder plugin, or a descriptor that names a payload plugin, opens in Python as it does in the app and on the command line:

```python
rec = tlmbench.open("run.demo")                                  # your plugins folder, as the app's
rec = tlmbench.open("run.demo", plugins="~/my-plugins")          # another folder, or a list of folders
rec = tlmbench.open("bench.bin", descriptor="bench.toml", config=["runs/.tlmbench"])   # and that folder's plugins/

for p in tlmbench.plugins():      # what loaded, and why the rest didn't
    print(p.file, p.kind, p.version, p.status, p.error)
```

- **Where they're read from.** `plugins` is a folder or a list of folders; by default it's your plugins folder, the one **Settings › Plugins** opens. The `plugins/` of each folder you name in `config` is read too. When you don't name `config`, the nearest `.tlmbench/`'s plugins are listed but not loaded, as the app waits for your OK before it loads a folder's plugins: name the folder in `config` to load them.
- **Files and settings a plugin asks for** come from the recording's folder and from what you chose in **Settings › Plugins** (`settings.toml` in the plugins folder; with `plugins=`, that folder's own). Settings shared in the folder's `.tlmbench/`, or in a `config` folder, win over yours.
- **WASM plugins** (decoders, payload decoders and alignment estimators) run in the same sandbox as in the app, with the same limits: no network or clock, no files but the ones the app lends, a time budget for each call and a memory cap.
- **Native plugins** run with your rights, so each stays off until you name its file: `native_plugins=["libmyformat.dylib"]`. They load only from the `plugins` folders, never from a `config` folder.
- **When something is wrong**, `open` raises `tlmbench.PluginError` (a `RuntimeError`): a descriptor names a plugin that isn't loaded, a plugin didn't load, or a native plugin you named isn't there or fails. The message names the plugin and why. A `plugins` folder that doesn't exist raises `FileNotFoundError`.

`tlmbench.plugins(plugins=None, native_plugins=None, config=None)` loads the same way and returns a list of `Plugin`: `file`, `path`, `name`, `kind` (`"decoder"`, `"payload"` or `"estimator"`), `tier` (`"wasm"` or `"native"`), `version`, `description`, `files` (the file name patterns a decoder opens), `shared` (from a `config` folder), `status` (`"loaded"`, `"off"`, `"untrusted"` or `"failed"`) and `error`. It matches `tlmbench plugins --json`.

## Read samples

```python
d = rec.read(["motor_rpm", "battery_v"], start="10 s", until="20 s")
d["time_ns"], d["motor_rpm"]      # NumPy arrays
```

`read` returns a dictionary of arrays: `time_ns` as `int64`, and each channel as `float64` with the app's scale and offset applied, `NaN` where a sample is missing. With no channels it reads all; with no `start` or `until` it reads everything. A CSV's time column is a channel too (unless its import settings say otherwise), so reading every channel gives it as written beside `time_ns`, as in the app.

For Arrow:

```python
table = rec.to_arrow(["motor_rpm"], start=0, until=60)   # a pyarrow Table; units in the field metadata

import polars
df = polars.DataFrame(rec.arrow_stream(["motor_rpm"]))   # any reader of the Arrow PyCapsule interface
```

The columns cross by the Arrow C stream, not through a Python copy. An `arrow_stream()` can be read once.

## Show the charts

```python
rec.show()                                    # the first few channels
rec.show(["motor_rpm", "battery_v"])          # these, a pane each
rec.show(["motor_rpm"], start="10 s", until="20 s")
rec.show(layout=tlmbench.config("runs/").views[0].data)   # a layout shared in .tlmbench/
```

From a script or a terminal, `show` opens the charts in your browser. In a notebook they are the cell's output, so make it the cell's last line. You get the viewer of an [HTML export](12-exporting.md#the-viewer), not the app: zoom, cursors, tables, statistics and your events are there, and nothing you change is saved. It opens unlocked, unlike an export you send to someone.

![A notebook cell that ends in rec.show(), with its two charts under it and the events shared for the recording.](../images/manual/python-show.png)

- **Where the page is.** `show` writes the export to a temporary folder and serves it to this computer only, at an address nobody can guess. On Linux, other users of the computer are refused even if they learn the address; if your notebook runs as another user than your browser, as in some containers, use `embed=True`. The folder can take as much space as an export (up to 250 MB each; `budget` changes that) and goes away when Python ends, or when you call `close()` on what `show` returned. If Python is killed, it stays until the system clears its temporary files.
- **When a script ends.** After `show` as its last line, a script waits until the browser has loaded the page, then ends. The page works on, but can't be reloaded. To keep it, use `rec.show().wait()`, which holds the script until you press Ctrl+C.
- **No browser.** On a computer without a display, `show` prints the address instead.
- **A notebook on another computer** (Colab, Kaggle, JupyterHub, Codespaces, Databricks, or over SSH). Your browser can't reach the page there, so the output holds the page and its data: about 3 MB and up, with a limit of 25 MB before it is packed. Past that, long recordings lose their finest detail; give `channels`, `start` and `until`, or a bigger `budget`. The data is saved with the notebook, so share it with the same care as the recording.
- **When the guess is wrong**, `embed=True` or `embed=False` decides whether the output holds the page, and `browser=True` opens the browser from a notebook. Spyder counts as a notebook: use `browser=True` there.

`height` sets the output's height in a notebook, 640 pixels unless you say so. After you open a saved notebook again, run the cell again to see its charts, unless its output holds the page.

## What the app draws

```python
t, y = rec.view("motor_rpm", 0, 60, width=1200)
```

Returns `(time_ns, values)`: the extremes of each pixel column, as the app draws a chart `width` pixels wide, so spikes stay at any zoom. Use it to plot a long recording in matplotlib without reading every sample.

```python
rec.values_at("12.5 s")             # the sample nearest a time, for every channel
rec.values_at(12.5, ["motor_rpm"])  # {"time_ns": ..., "motor_rpm": ...}
```

## Exact statistics

```python
s = rec.stats(["motor_rpm"], 0, 60)
s["motor_rpm"]      # a dict: the count, min and max (with their times), mean and standard deviation
```

Count, min, max (with the times they happen), mean and standard deviation over `[start, until)`, exact whatever the length. The first call builds the pyramid.

## Check sets

```python
result = rec.check("Flight acceptance")
result["rollup"], result["outcomes"]
```

`check` takes a set's name (looked up in the nearest `.tlmbench/checks`) or the set's TOML text. The result has the same `rollup` and `outcomes` as the JSON report of `tlmbench check`.

## Derived channels and events

```python
fast = rec.derive("speed_kmh", "speed * 3.6", unit="km/h")   # a new Recording
fast.read(["speed_kmh"])

rec.derive(recipes=[{"name": "power", "expr": "battery_v * current_a", "unit": "W"}])
rec.derive()                      # the recipes of the nearest .tlmbench/ that apply

rec.add_event("Spike", "12.5 s", duration="2 s", category="Alarm", note="Same as run 12.")
rec.events()                      # yours, plus the ones shared in .tlmbench/events/
rec.delete_event(id)              # one of the events you added, by its id
```

`derive` returns a new `Recording` with this one's channels and the derived ones; the original isn't changed. It raises `ValueError` when a recipe you gave doesn't apply (a channel it names is missing, or a mistake in it). Shared recipes that don't apply are skipped with a warning. Events you add are kept in the app's cache, so the app shows them too; nothing is written beside the data. Each event is a dict `{id, name, start, duration, category, source, channels}` with `start` and `duration` in nanoseconds.

## Convert and export HTML

```python
path, rows = rec.convert("out/flight.parquet", "parquet", channels=["motor_rpm"], start=0, until=60)
rec.export_html("site/", layout=view_dict, mode="auto", budget=250 * 1024 * 1024)
rec.export_html("flight.html", channels=["motor_rpm"], start=0, until=60, single_file=True)
```

`convert` writes `csv`, `parquet`, `arrow`, `hdf5` or `mat` to the file path you give and returns `(path, rows)`. `export_html` writes the same folder as `tlmbench export html` and returns its result as a dict. `layout` is a shared view (a dict or its JSON text), `channels` limits the data, `raw` lists channels that keep raw samples in Light mode, `mode` is `"auto"`, `"full"` or `"light"`, `start` and `until` cut the time, and `budget` is the size limit in bytes. With `single_file=True` it writes [one HTML file](12-exporting.md#folder-or-one-file) that opens from anywhere, up to 25 MB unless `budget` says otherwise. Your events and the ones shared in `.tlmbench/` go with either.

## Read a `.tlmbench/` folder

```python
cfg = tlmbench.config("runs/")     # the nearest .tlmbench/ above the path
cfg.dir, cfg.problems              # the folder, and files that didn't read ({path, why})
for r in cfg.recipes:
    print(r.name, r.data)          # parsed TOML (or JSON, for views)
cfg.checks, cfg.views, cfg.events, cfg.profiles, cfg.decoders, cfg.widgets
cfg.of("timemaps")                 # any kind by name
```

Each object has `kind`, `name`, `files` (path to text), `text` (the first file) and `data` (parsed). `rec.config_dirs()` lists the folders a recording's configuration is read from.

## Python and the app

Python is how you do what the app deliberately doesn't. A script can detect something the check language can't express, then hand it back as a file: events in `.tlmbench/events/<recording>.toml`, extra channels as a Parquet file opened beside the recording, or pass and fail as the JSON or JUnit report `tlmbench check` writes.
