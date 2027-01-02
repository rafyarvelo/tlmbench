"""TelemetryBench for Python: the same core as the app and the command line.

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
"""

from __future__ import annotations

import builtins
import json
import os
import re
import shutil
import tempfile
from dataclasses import dataclass
from typing import Any, Iterable, Sequence

import numpy as np

from . import _core, _show
from ._show import View

__all__ = [
    "open", "plugins", "config", "Recording", "View", "ArrowStream", "Channel", "Plugin", "PluginError", "Config", "ConfigObject",
    "__version__",
]
__version__ = _core.__version__

PluginError = _core.PluginError
PluginError.__doc__ = """Raised by `open` and `plugins` for a plugin problem: a descriptor names a plugin that isn't loaded, a plugin
didn't load, or a native plugin you named isn't there or fails. The message names the plugin and why. A `RuntimeError`."""
PluginError.__module__ = "tlmbench"
View.__module__ = "tlmbench"


class ArrowStream:
    """A recording's data as an Arrow C stream (the PyCapsule interface). Read it once."""

    def __init__(self, capsule: Any) -> None:
        self._capsule = capsule

    def __arrow_c_stream__(self, requested_schema: Any = None):
        return self._capsule


@dataclass(frozen=True)
class Channel:
    index: int
    name: str
    unit: str | None
    dtype: str
    category: str | None


_SECONDS = re.compile(r"^\s*(-?[0-9]*\.?[0-9]+(?:[eE][-+]?[0-9]+)?)\s*(ns|us|ms|s)?\s*$")
_UNIT = {None: 1e9, "s": 1e9, "ms": 1e6, "us": 1e3, "ns": 1.0}


class Recording:
    """An opened recording. Channels are given by name or index."""

    def __init__(self, core: _core.Rec) -> None:
        self._rec = core
        self._info = json.loads(core.info())
        self.path: str = self._info["path"]
        self.format: str = self._info["format"]
        self.samples: int = self._info["samples"]
        self.t_first: int | None = self._info["t_first"]
        self.t_last: int | None = self._info["t_last"]
        self.channels: list[Channel] = [
            Channel(i, c["name"], c.get("unit"), c["dtype"], c.get("category")) for i, c in enumerate(self._info["channels"])
        ]
        self._by_name = {c.name: c.index for c in self.channels}

    def __repr__(self) -> str:
        return f"<tlmbench.Recording {self.path!r} {self.samples:,} samples, {len(self.channels)} channels>"

    # -- helpers --------------------------------------------------------------------------------------------------

    def _chan(self, c: str | int) -> int:
        if isinstance(c, str):
            if c not in self._by_name:
                raise KeyError(f"no channel {c!r} (have: {', '.join(self._by_name)})")
            return self._by_name[c]
        if not 0 <= c < len(self.channels):
            raise IndexError(f"no channel {c}")
        return int(c)

    def _chans(self, channels: Iterable[str | int] | None) -> list[int]:
        return list(range(len(self.channels))) if channels is None else [self._chan(c) for c in channels]

    def ns(self, t: float | int | str | None, default: int | None = None) -> int:
        """A time as nanoseconds: seconds from the first sample (a number or "10 s", "250 ms"), or an ISO 8601 string."""
        if t is None:
            if default is None:
                raise ValueError("a time is needed")
            return default
        first = self.t_first or 0
        if isinstance(t, str):
            m = _SECONDS.match(t)
            if m:
                return first + round(float(m.group(1)) * _UNIT[m.group(2)])
            iso = _core.parse_iso(t)
            if iso is not None:
                return iso
            # the spellings only Python reads (no seconds, a week's day...), in whole microseconds: seconds as a float are
            # off by up to 200 ns today, so a span could leave out the very sample it names
            from datetime import datetime, timedelta, timezone

            d = datetime.fromisoformat(t.replace("Z", "+00:00"))
            if d.tzinfo is None:
                d = d.replace(tzinfo=timezone.utc)
            return (d - datetime(1970, 1, 1, tzinfo=timezone.utc)) // timedelta(microseconds=1) * 1000
        return first + round(float(t) * 1e9)

    # -- reading --------------------------------------------------------------------------------------------------

    def read(self, channels: Sequence[str | int] | None = None, start: Any = None, until: Any = None) -> dict[str, np.ndarray]:
        """Samples from `start` up to `until` (default: all) as `{"time_ns": int64, name: float64, ...}`: shown values
        (scale and offset applied), NaN where a sample is missing."""
        idx = self._chans(channels)
        a = 0 if start is None else self._rec.lower_bound(self.ns(start))
        b = self.samples if until is None else self._rec.lower_bound(self.ns(until))
        times, cols = self._rec.read(idx, a, max(a, b))
        out = {"time_ns": np.frombuffer(times, dtype="<i8")}
        for i, raw in zip(idx, cols):
            out[self.channels[i].name] = np.frombuffer(raw, dtype="<f8")
        return out

    def to_arrow(self, channels: Sequence[str | int] | None = None, start: Any = None, until: Any = None):
        """`read` as a pyarrow Table (channels keep their unit in the field metadata). The columns cross through the Arrow C
        stream interface, not through a Python copy."""
        import pyarrow as pa

        return pa.table(self.arrow_stream(channels, start, until))

    def arrow_stream(self, channels: Sequence[str | int] | None = None, start: Any = None, until: Any = None) -> "ArrowStream":
        """The same data as an object with `__arrow_c_stream__` (the Arrow PyCapsule interface): pyarrow, polars and DuckDB
        take it directly, e.g. `polars.DataFrame(rec.arrow_stream(["rpm"]))`. It can be read once."""
        idx = self._chans(channels)
        a = 0 if start is None else self._rec.lower_bound(self.ns(start))
        b = self.samples if until is None else self._rec.lower_bound(self.ns(until))
        return ArrowStream(self._rec.arrow_stream(idx, a, max(a, b)))

    def __arrow_c_stream__(self, requested_schema: Any = None):
        """Every channel as an Arrow C stream: `pyarrow.table(rec)` works."""
        return self.arrow_stream().__arrow_c_stream__(requested_schema)

    def view(self, channel: str | int, t0: Any, t1: Any, width: int = 1000) -> tuple[np.ndarray, np.ndarray]:
        """What the app draws for `channel` over `[t0, t1)` in a chart `width` pixels wide: the extremes of each pixel
        column, so spikes stay. Returns `(time_ns, values)`."""
        t, y = self._rec.view(self._chan(channel), self.ns(t0), self.ns(t1), int(width))
        return np.frombuffer(t, dtype="<i8"), np.frombuffer(y, dtype="<f4")

    def values_at(self, t: Any, channels: Sequence[str | int] | None = None) -> dict[str, float | None] | None:
        """The sample nearest `t`: `{"time_ns": ..., name: value}` (None for a missing sample)."""
        idx = self._chans(channels)
        r = json.loads(self._rec.values_at(idx, self.ns(t)))
        if r is None:
            return None
        return {"time_ns": r["t"], **{self.channels[i].name: v for i, v in zip(idx, r["values"])}}

    def stats(self, channels: Sequence[str | int] | None = None, start: Any = None, until: Any = None) -> dict[str, dict[str, Any]]:
        """Exact count, min, max (with their times), mean and standard deviation over `[start, until)`."""
        self._rec.build()
        idx = self._chans(channels)
        t0 = self.t_first or 0 if start is None else self.ns(start)
        t1 = (self.t_last or 0) + 1 if until is None else self.ns(until)
        r = json.loads(self._rec.stats(idx, t0, t1))
        return {self.channels[s["channel"]].name: {k: v for k, v in s.items() if k != "channel"} for s in r}

    # -- checks, conversion, export -------------------------------------------------------------------------------

    def check(self, set: str) -> dict[str, Any]:
        """Runs a check set (its name in the nearest `.tlmbench/checks`, or TOML text); its results as a dict with
        `rollup` and `outcomes`, as `tlmbench check --report json` holds them."""
        return json.loads(self._rec.check(set))

    def convert(self, out: str, fmt: str, channels: Sequence[str | int] | None = None, start: Any = None, until: Any = None) -> tuple[str, int]:
        """Writes the recording as csv, parquet, arrow, hdf5 or mat (the CLI's `convert`): `(path, rows)`. The folder is made
        if it's missing."""
        a = 0 if start is None else self._rec.lower_bound(self.ns(start))
        b = None if until is None else self._rec.lower_bound(self.ns(until))
        return self._rec.convert(out, fmt, None if channels is None else self._chans(channels), a, b)

    def export_html(
        self,
        out: str,
        layout: dict | str | None = None,
        channels: Sequence[str | int] | None = None,
        raw: Sequence[str | int] | None = None,
        mode: str = "auto",
        budget: int | None = None,
        *,
        start: Any = None,
        until: Any = None,
        single_file: bool = False,
    ) -> dict[str, Any]:
        """Export to HTML (the CLI's `export html`): a static folder holding the viewer and the data, or with `single_file`
        one HTML file that opens from anywhere (`out` names it). `layout` is a shared view (a dict or its JSON); `raw` lists
        the channels that keep raw samples in Light mode; `start` and `until` cut the time. `budget` is the size limit in
        bytes (250 MB for a folder, 25 MB for one file): over it the export is Light, or an error when even that doesn't fit
        in one file. Your events and the shared ones go with it."""
        return self._export(out, layout, channels, raw, mode, budget, start, until, single_file)

    def _export(self, out, layout, channels, raw, mode, budget, start, until, single_file=False, locked=True) -> dict[str, Any]:
        text = layout if isinstance(layout, str) or layout is None else json.dumps(layout)
        r = self._rec.export_html(
            out,
            text,
            None if channels is None else self._chans(channels),
            None if raw is None else self._chans(raw),
            mode,
            budget,
            None if start is None else self.ns(start),
            None if until is None else self.ns(until),
            single_file,
            locked,
        )
        return json.loads(r)

    def show(
        self,
        channels: Sequence[str | int] | None = None,
        *,
        layout: dict | str | None = None,
        start: Any = None,
        until: Any = None,
        mode: str = "auto",
        budget: int | None = None,
        browser: bool | None = None,
        embed: bool | None = None,
        height: int = 640,
    ) -> View:
        """Shows the recording's charts: in the browser from a script or a terminal, as the cell's output in a notebook.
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
        is the output's, in pixels."""
        if isinstance(channels, (str, int)):
            channels = [channels]
        if channels is not None and layout is None:
            panes = [{"channels": [self.channels[i].name], "beside": False, "view": "chart"} for i in self._chans(channels)]
            layout = {"schema": 1, "name": "Charts", "panes": panes}
        if isinstance(layout, str):
            layout = json.loads(layout)
        # what a table, values, an XY pane or a spectrum reads keeps its raw samples in Light, as the command line has it
        reads = ("table", "both", "values", "xy", "spectrum", "spectrogram")
        used = {c for p in (layout or {}).get("panes", []) if p.get("view") in reads for c in p.get("channels", [])}
        what = dict(
            layout=layout, channels=channels, raw=[c for c in used if c in self._by_name],
            mode=mode, budget=budget, start=start, until=until, locked=False,
        )
        in_notebook = _show.notebook()
        if embed is None:
            embed = in_notebook and not browser and _show.remote()
        folder = tempfile.mkdtemp(prefix="tlmbench-show-")
        try:
            if embed:
                page = os.path.join(folder, "page.html")
                self._export(page, single_file=True, **what)
                with builtins.open(page, "rb") as f:
                    return View(page=f.read(), height=height)
            self._export(folder, **what)
            if not os.path.exists(os.path.join(folder, "index.html")):
                raise RuntimeError("this copy of tlmbench has no viewer: install it from a wheel, or run `just viewer` before you build it")
            view = View(folder, height=height)
            folder = ""
        finally:
            if folder:
                shutil.rmtree(folder, ignore_errors=True)
        if browser or (browser is None and not in_notebook):
            view._open()
        return view

    def config_dirs(self) -> list[str]:
        """The `.tlmbench/` folders configuration is read from."""
        return self._rec.config_dirs()

    # -- derived channels and events ------------------------------------------------------------------------------

    def derive(
        self,
        name: str | None = None,
        expr: str | None = None,
        *,
        unit: str | None = None,
        category: str | None = None,
        decimals: int | None = None,
        recipes: Sequence[dict[str, Any]] | None = None,
    ) -> "Recording":
        """A new Recording with this one's channels and then derived ones, computed as the app computes them.

        `derive("speed_kmh", "speed * 3.6", unit="km/h")` makes one; `recipes=[{"name": ..., "expr": ..., "unit": ...}]`
        makes several; with neither, the recipes of the nearest `.tlmbench/` that apply to this recording are used.
        Raises `ValueError` when a recipe you gave doesn't apply (a channel it names is missing, a mistake in it); shared
        recipes that don't apply are skipped with a warning. This recording is not changed."""
        if (name is None) != (expr is None):
            raise ValueError("derive needs both a name and an expression")
        given: list[dict[str, Any]] = list(recipes or [])
        if name is not None:
            given.append({"name": name, "expr": expr, "unit": unit, "category": category, "decimals": decimals})
        rows = [(r["name"], r["expr"], r.get("unit"), r.get("category"), r.get("decimals")) for r in given] or None
        core, skipped = self._rec.derive(rows)
        if skipped:
            what = "; ".join(f"{n}: {why}" for n, why in skipped)
            if rows is not None:
                raise ValueError(f"these recipes don't apply: {what}")
            import warnings

            warnings.warn(f"shared recipes skipped: {what}", stacklevel=2)
        return Recording(core)

    def events(self) -> list[dict[str, Any]]:
        """The events of this recording in start order: the ones you added (in the app's cache) and the ones shared in the
        nearest `.tlmbench/events/`. Each is `{id, name, start, duration, category, source, channels}` with `start` and
        `duration` as nanosecond integers, and with `by` (who added it) and `note` (a longer comment) where it has them."""
        out = json.loads(self._rec.events())
        for e in out:
            e["start"], e["duration"] = int(e["start"]), int(e["duration"])
        return out

    def add_event(self, name: str, start: Any, duration: Any = 0, category: str = "", channels: Sequence[str] | None = None, note: str | None = None) -> dict[str, Any]:
        """Adds an event: a marker at `start`, or a range when `duration` isn't 0. Times are as for `read` (seconds from the
        first sample, "10 s" text or ISO 8601); `duration` is a length ("2 s", "250 ms" or seconds). `note` is a longer comment,
        in as many lines as it takes. Kept in the app's cache for this recording, so the app shows it too; nothing is written
        beside the data. Returns the event."""
        if isinstance(duration, str):
            m = _SECONDS.match(duration)
            if not m:
                raise ValueError(f"{duration!r} isn't a length (try '2 s' or 0.25)")
            length = round(float(m.group(1)) * _UNIT[m.group(2)])
        else:
            length = round(float(duration) * 1e9)
        e = json.loads(self._rec.add_event(name, self.ns(start), length, category, None if channels is None else list(channels), note))
        e["start"], e["duration"] = int(e["start"]), int(e["duration"])
        return e

    def delete_event(self, id: str) -> None:
        """Removes one of the events you added, by its id."""
        self._rec.delete_event(id)


def _paths(p: Any) -> list[str] | None:
    if p is None:
        return None
    if isinstance(p, (str, os.PathLike)):
        p = [p]
    return [os.path.expanduser(os.fspath(x)) for x in p]


def _names(n: Any) -> list[str] | None:
    if n is None:
        return None
    return [n] if isinstance(n, str) else [str(x) for x in n]


def open(
    path: str | os.PathLike[str],
    descriptor: str | os.PathLike[str] | None = None,
    cache: str | os.PathLike[str] | None = None,
    config: Sequence[str | os.PathLike[str]] | None = None,
    plugins: str | os.PathLike[str] | Sequence[str | os.PathLike[str]] | None = None,
    native_plugins: str | Sequence[str] | None = None,
) -> Recording:
    """Opens a recording (CSV, Parquet, .tlm, packets, a format a plugin decodes, ...). `descriptor` names a format
    descriptor for a binary file; `config` lists `.tlmbench/` folders to read instead of the nearest one; `cache`
    overrides the cache folder.

    `plugins` is a plugins folder or a list of them (default: the app's plugins folder, as the CLI's `--plugins`); the
    `plugins/` of each folder in `config` load too. WASM plugins run in the app's sandbox with its limits. The nearest
    `.tlmbench/`'s plugins, when `config` isn't given, are listed but not loaded: name the folder in `config` to load
    them. `native_plugins` names the native plugins (file names) to turn on, as the CLI's `--native-plugin`; the rest stay
    off. Raises `PluginError` for a plugin problem and `FileNotFoundError` for a `plugins` folder that isn't there."""
    return Recording(
        _core.open(
            os.fspath(path),
            None if descriptor is None else os.fspath(descriptor),
            None if cache is None else os.fspath(cache),
            None if config is None else [os.fspath(c) for c in config],
            _paths(plugins),
            _names(native_plugins),
        )
    )


@dataclass(frozen=True)
class Plugin:
    """One plugin file found, as `tlmbench plugins --json` lists it. `kind` is "decoder", "payload" or "estimator" (None
    when it didn't load), `tier` "wasm" or "native", `files` the file name patterns a decoder opens, `shared` whether it
    came from a `config` folder, `status` "loaded", "off" (a native plugin not named in `native_plugins`), "untrusted"
    (in a folder's `.tlmbench/plugins/` not named in `config`) or "failed", and `error` why it failed."""

    file: str
    path: str
    name: str
    kind: str | None
    tier: str
    version: str | None
    description: str | None
    files: list[str]
    shared: bool
    status: str
    error: str | None


def plugins(
    plugins: str | os.PathLike[str] | Sequence[str | os.PathLike[str]] | None = None,
    native_plugins: str | Sequence[str] | None = None,
    config: Sequence[str | os.PathLike[str]] | None = None,
) -> list[Plugin]:
    """The plugins in the `plugins` folders (default: the app's plugins folder) and the `plugins/` of each `config`
    folder, loaded as `open` loads them, with what became of each (the CLI's `tlmbench plugins`)."""
    found = json.loads(_core.plugins(_paths(plugins), _names(native_plugins), None if config is None else [os.fspath(c) for c in config]))
    return [
        Plugin(
            f["file"], str(f["path"]), f["name"], f["kind"], f["tier"], f["version"], f["description"], f["files"],
            f["shared"], f["status"]["state"], f["status"].get("why"),
        )
        for f in found
    ]


@dataclass(frozen=True)
class ConfigObject:
    """One object in a `.tlmbench/` folder: a recipe, a check set, a shared view, an import profile, ... `files` maps each of
    its files (relative to the folder) to its text; `text` is the first one, and `data` parses it (TOML or JSON)."""

    kind: str
    name: str
    files: dict[str, str]

    @property
    def text(self) -> str:
        return next(iter(self.files.values()), "")

    @property
    def data(self) -> Any:
        path = next(iter(self.files), "")
        if path.endswith(".json"):
            return json.loads(self.text)
        try:
            import tomllib  # Python 3.11+
        except ModuleNotFoundError:  # pragma: no cover - Python 3.10
            import tomli as tomllib  # type: ignore[no-redef]
        return tomllib.loads(self.text)


@dataclass(frozen=True)
class Config:
    """What a `.tlmbench/` folder holds, as objects. `dir` is the folder (None when there is none); `problems` lists files
    that did not read, each `{path, why}`."""

    dir: str | None
    objects: list[ConfigObject]
    problems: list[dict[str, str]]

    def of(self, kind: str) -> list[ConfigObject]:
        return [o for o in self.objects if o.kind == kind]

    @property
    def recipes(self) -> list[ConfigObject]:
        return self.of("recipes")

    @property
    def checks(self) -> list[ConfigObject]:
        return self.of("checks")

    @property
    def views(self) -> list[ConfigObject]:
        return self.of("views")

    @property
    def events(self) -> list[ConfigObject]:
        return self.of("events")

    @property
    def profiles(self) -> list[ConfigObject]:
        return self.of("profiles")

    @property
    def decoders(self) -> list[ConfigObject]:
        return self.of("decoders")

    @property
    def widgets(self) -> list[ConfigObject]:
        return self.of("widgets")


def config(path: str) -> Config:
    """The `.tlmbench/` folder at `path` (or the nearest one above it, for a recording or a folder), as objects."""
    r = json.loads(_core.config_objects(str(path)))
    return Config(r["dir"], [ConfigObject(o["kind"], o["name"], o["files"]) for o in r["objects"]], r["problems"])
