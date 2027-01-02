# Python API

Generated from the docstrings of the `tlmbench` module by `tools/python_docs.py` (`just python-docs`). Do not edit.

```python
import tlmbench
```

TelemetryBench for Python: the same core as the app and the command line.

    import tlmbench
    rec = tlmbench.open("flight.bin")            # decodes once into the app's cache; reads the nearest .tlmbench/
    rec.channels                                  # names, units, types
    rec.read(["motor_rpm"], start="10 s", until="20 s")   # {"time_ns": ..., "motor_rpm": ...} as NumPy arrays
    rec.to_arrow(["motor_rpm"])                   # a pyarrow Table (needs pyarrow); the columns cross by the Arrow C stream
    polars.DataFrame(rec.arrow_stream())          # anything that reads the Arrow PyCapsule interface takes it directly
    rec.view("motor_rpm", 0, 60, width=1200)      # what the app draws for a 1200 px wide chart
    rec.stats(["motor_rpm"], 0, 60)               # exact count, min, max, mean, std
    rec.check("Flight acceptance")                # a check set's results, as the CLI's JSON report holds them
    rec.derive("speed_kmh", "speed * 3.6", unit="km/h")   # a new Recording with a derived channel (a recipe's expression)
    rec.add_event("Spike", "12.5 s", duration="2 s")       # an event of your own, kept in the app's cache
    rec.events()                                   # yours and the ones shared in .tlmbench/events/
    tlmbench.config("runs/")                       # the nearest .tlmbench/'s recipes, checks, views... as objects
    tlmbench.open("run.demo", plugins="my-plugins/")   # a format only a plugin decodes (default: the app's plugins folder)
    tlmbench.plugins()                             # the plugins found: what loaded, and why the rest didn't
    rec.convert("out/flight.parquet", "parquet")
    rec.export_html("site/", layout=...)          # the same folder as `tlmbench export html`
    rec.show(["motor_rpm", "battery_v"])          # its charts in the browser, or in the notebook

Times are nanoseconds as integers (`time_ns`) or seconds from the first sample (`t=` / `start=` / `until=` take seconds
as numbers or "10 s" text, or ISO 8601 text). Nothing is written beside the recording: the cache is the app's.

## Functions

### `tlmbench.open(path: 'str | os.PathLike[str]', descriptor: 'str | os.PathLike[str] | None' = None, cache: 'str | os.PathLike[str] | None' = None, config: 'Sequence[str | os.PathLike[str]] | None' = None, plugins: 'str | os.PathLike[str] | Sequence[str | os.PathLike[str]] | None' = None, native_plugins: 'str | Sequence[str] | None' = None) -> 'Recording'`

Opens a recording (CSV, Parquet, .tlm, packets, a format a plugin decodes, ...). `descriptor` names a format
descriptor for a binary file; `config` lists `.tlmbench/` folders to read instead of the nearest one; `cache`
overrides the cache folder.

`plugins` is a plugins folder or a list of them (default: the app's plugins folder, as the CLI's `--plugins`); the
`plugins/` of each folder in `config` load too. WASM plugins run in the app's sandbox with its limits. The nearest
`.tlmbench/`'s plugins, when `config` isn't given, are listed but not loaded: name the folder in `config` to load
them. `native_plugins` names the native plugins (file names) to turn on, as the CLI's `--native-plugin`; the rest stay
off. Raises `PluginError` for a plugin problem and `FileNotFoundError` for a `plugins` folder that isn't there.

### `tlmbench.plugins(plugins: 'str | os.PathLike[str] | Sequence[str | os.PathLike[str]] | None' = None, native_plugins: 'str | Sequence[str] | None' = None, config: 'Sequence[str | os.PathLike[str]] | None' = None) -> 'list[Plugin]'`

The plugins in the `plugins` folders (default: the app's plugins folder) and the `plugins/` of each `config`
folder, loaded as `open` loads them, with what became of each (the CLI's `tlmbench plugins`).

### `tlmbench.config(path: 'str') -> 'Config'`

The `.tlmbench/` folder at `path` (or the nearest one above it, for a recording or a folder), as objects.


## `Recording`

An opened recording. Channels are given by name or index.

### `Recording.add_event(self, name: 'str', start: 'Any', duration: 'Any' = 0, category: 'str' = '', channels: 'Sequence[str] | None' = None, note: 'str | None' = None) -> 'dict[str, Any]'`

Adds an event: a marker at `start`, or a range when `duration` isn't 0. Times are as for `read` (seconds from the
first sample, "10 s" text or ISO 8601); `duration` is a length ("2 s", "250 ms" or seconds). `note` is a longer comment,
in as many lines as it takes. Kept in the app's cache for this recording, so the app shows it too; nothing is written
beside the data. Returns the event.

### `Recording.arrow_stream(self, channels: 'Sequence[str | int] | None' = None, start: 'Any' = None, until: 'Any' = None) -> "'ArrowStream'"`

The same data as an object with `__arrow_c_stream__` (the Arrow PyCapsule interface): pyarrow, polars and DuckDB
take it directly, e.g. `polars.DataFrame(rec.arrow_stream(["rpm"]))`. It can be read once.

### `Recording.check(self, set: 'str') -> 'dict[str, Any]'`

Runs a check set (its name in the nearest `.tlmbench/checks`, or TOML text); its results as a dict with
`rollup` and `outcomes`, as `tlmbench check --report json` holds them.

### `Recording.config_dirs(self) -> 'list[str]'`

The `.tlmbench/` folders configuration is read from.

### `Recording.convert(self, out: 'str', fmt: 'str', channels: 'Sequence[str | int] | None' = None, start: 'Any' = None, until: 'Any' = None) -> 'tuple[str, int]'`

Writes the recording as csv, parquet, arrow, hdf5 or mat (the CLI's `convert`): `(path, rows)`. The folder is made
if it's missing.

### `Recording.delete_event(self, id: 'str') -> 'None'`

Removes one of the events you added, by its id.

### `Recording.derive(self, name: 'str | None' = None, expr: 'str | None' = None, *, unit: 'str | None' = None, category: 'str | None' = None, decimals: 'int | None' = None, recipes: 'Sequence[dict[str, Any]] | None' = None) -> "'Recording'"`

A new Recording with this one's channels and then derived ones, computed as the app computes them.

`derive("speed_kmh", "speed * 3.6", unit="km/h")` makes one; `recipes=[{"name": ..., "expr": ..., "unit": ...}]`
makes several; with neither, the recipes of the nearest `.tlmbench/` that apply to this recording are used.
Raises `ValueError` when a recipe you gave doesn't apply (a channel it names is missing, a mistake in it); shared
recipes that don't apply are skipped with a warning. This recording is not changed.

### `Recording.events(self) -> 'list[dict[str, Any]]'`

The events of this recording in start order: the ones you added (in the app's cache) and the ones shared in the
nearest `.tlmbench/events/`. Each is `{id, name, start, duration, category, source, channels}` with `start` and
`duration` as nanosecond integers, and with `by` (who added it) and `note` (a longer comment) where it has them.

### `Recording.export_html(self, out: 'str', layout: 'dict | str | None' = None, channels: 'Sequence[str | int] | None' = None, raw: 'Sequence[str | int] | None' = None, mode: 'str' = 'auto', budget: 'int | None' = None, *, start: 'Any' = None, until: 'Any' = None, single_file: 'bool' = False) -> 'dict[str, Any]'`

Export to HTML (the CLI's `export html`): a static folder holding the viewer and the data, or with `single_file`
one HTML file that opens from anywhere (`out` names it). `layout` is a shared view (a dict or its JSON); `raw` lists
the channels that keep raw samples in Light mode; `start` and `until` cut the time. `budget` is the size limit in
bytes (250 MB for a folder, 25 MB for one file): over it the export is Light, or an error when even that doesn't fit
in one file. Your events and the shared ones go with it.

### `Recording.ns(self, t: 'float | int | str | None', default: 'int | None' = None) -> 'int'`

A time as nanoseconds: seconds from the first sample (a number or "10 s", "250 ms"), or an ISO 8601 string.

### `Recording.read(self, channels: 'Sequence[str | int] | None' = None, start: 'Any' = None, until: 'Any' = None) -> 'dict[str, np.ndarray]'`

Samples from `start` up to `until` (default: all) as `{"time_ns": int64, name: float64, ...}`: shown values
(scale and offset applied), NaN where a sample is missing.

### `Recording.show(self, channels: 'Sequence[str | int] | None' = None, *, layout: 'dict | str | None' = None, start: 'Any' = None, until: 'Any' = None, mode: 'str' = 'auto', budget: 'int | None' = None, browser: 'bool | None' = None, embed: 'bool | None' = None, height: 'int' = 640) -> 'View'`

Shows the recording's charts: in the browser from a script or a terminal, as the cell's output in a notebook.
The page is an HTML export with its zoom, cursors, tables and exact statistics (it opens unlocked), not the app.

`channels` picks what to chart, a pane each; without them the page opens with the first few, as the app does, and
has the rest in its list. `layout` is a shared view (a dict or its JSON) instead. `start`, `until`, `mode` and
`budget` are as for `export_html`.

The page is served from a temporary folder, to this computer only, until Python ends or the view's `close()`. A
script that ends waits until the page has loaded, and the page then works on until it is reloaded; call the view's
`wait()` to keep it until Ctrl+C.

In a notebook on another computer (Colab, Kaggle, JupyterHub, Codespaces, Databricks or over SSH) the browser can't
reach that page, so the output holds the page and its data, up to 25 MB unless `budget` says otherwise, and so does
the saved notebook. `embed=True` or `False` decides it for you, and `browser` whether to open the browser. `height`
is the output's, in pixels.

### `Recording.stats(self, channels: 'Sequence[str | int] | None' = None, start: 'Any' = None, until: 'Any' = None) -> 'dict[str, dict[str, Any]]'`

Exact count, min, max (with their times), mean and standard deviation over `[start, until)`.

### `Recording.to_arrow(self, channels: 'Sequence[str | int] | None' = None, start: 'Any' = None, until: 'Any' = None)`

`read` as a pyarrow Table (channels keep their unit in the field metadata). The columns cross through the Arrow C
stream interface, not through a Python copy.

### `Recording.values_at(self, t: 'Any', channels: 'Sequence[str | int] | None' = None) -> 'dict[str, float | None] | None'`

The sample nearest `t`: `{"time_ns": ..., name: value}` (None for a missing sample).

### `Recording.view(self, channel: 'str | int', t0: 'Any', t1: 'Any', width: 'int' = 1000) -> 'tuple[np.ndarray, np.ndarray]'`

What the app draws for `channel` over `[t0, t1)` in a chart `width` pixels wide: the extremes of each pixel
column, so spikes stay. Returns `(time_ns, values)`.


## `View`

What `Recording.show()` returns. A notebook shows it as the page itself; `url` is the page's address (None when the
page is held in the notebook), `close()` ends it and `wait()` keeps a script running for it.

### `View.close(self) -> 'None'`

Ends the page: its address stops answering and its temporary folder is removed. A page that is open goes on
working until it is reloaded. Every page is closed when Python ends.

### `View.wait(self) -> 'None'`

Keeps the page answering, for a script that would end: until Ctrl+C, or `close()` from another thread.


## `Channel`

Channel(index: 'int', name: 'str', unit: 'str | None', dtype: 'str', category: 'str | None')


## `Plugin`

One plugin file found, as `tlmbench plugins --json` lists it. `kind` is "decoder", "payload" or "estimator" (None
when it didn't load), `tier` "wasm" or "native", `files` the file name patterns a decoder opens, `shared` whether it
came from a `config` folder, `status` "loaded", "off" (a native plugin not named in `native_plugins`), "untrusted"
(in a folder's `.tlmbench/plugins/` not named in `config`) or "failed", and `error` why it failed.


## `PluginError`

Raised by `open` and `plugins` for a plugin problem: a descriptor names a plugin that isn't loaded, a plugin
didn't load, or a native plugin you named isn't there or fails. The message names the plugin and why. A `RuntimeError`.


## `Config`

What a `.tlmbench/` folder holds, as objects. `dir` is the folder (None when there is none); `problems` lists files
that did not read, each `{path, why}`.

### `Config.checks: 'list[ConfigObject]'` (property)

### `Config.decoders: 'list[ConfigObject]'` (property)

### `Config.events: 'list[ConfigObject]'` (property)

### `Config.of(self, kind: 'str') -> 'list[ConfigObject]'`

### `Config.profiles: 'list[ConfigObject]'` (property)

### `Config.recipes: 'list[ConfigObject]'` (property)

### `Config.views: 'list[ConfigObject]'` (property)

### `Config.widgets: 'list[ConfigObject]'` (property)


## `ConfigObject`

One object in a `.tlmbench/` folder: a recipe, a check set, a shared view, an import profile, ... `files` maps each of
its files (relative to the folder) to its text; `text` is the first one, and `data` parses it (TOML or JSON).

### `ConfigObject.data: 'Any'` (property)

### `ConfigObject.text: 'str'` (property)
