//! The Python bindings: the same core as the app and the command line (`tlmbench-store` opens recordings, the same
//! queries answer, the same writers convert), exposed to `tlmbench/__init__.py`. Bulk data crosses as little-endian
//! bytes the Python side wraps as NumPy arrays; structured answers cross as JSON.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow_array::ffi_stream::FFI_ArrowArrayStream;
use arrow_array::{ArrayRef, Float64Array, Int64Array, RecordBatch, RecordBatchIterator};
use arrow_schema::{DataType, Field, Schema};
use pyo3::exceptions::{PyFileNotFoundError, PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyCapsule};
use std::collections::HashMap;
use tlmbench_core::Viewport;
use tlmbench_store::{Opened, Precision, Store};

fn err(e: impl std::fmt::Display) -> PyErr {
    PyRuntimeError::new_err(e.to_string())
}

fn json(v: &serde_json::Value) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

/// A recording opened through the store: decoded once into the app's cache (the same cache the app and CLI use).
#[pyclass(module = "tlmbench._core")]
struct Rec {
    opened: Arc<Opened>,
    config: Vec<PathBuf>,
}

fn store_for(cache: Option<&str>, descriptor_dirs: &[PathBuf]) -> Store {
    tlmbench_decode::descriptor::set_config_dirs(descriptor_dirs.to_vec());
    Store::new(cache.map(Path::new))
}

pyo3::create_exception!(
    _core,
    PluginError,
    PyRuntimeError,
    "A plugin problem: a descriptor names a plugin that isn't loaded, a plugin didn't load, or a native plugin you named \
     isn't there or fails."
);

/// What the plugins were loaded from: the same folders, unchanged, don't load (compile) again.
#[derive(PartialEq)]
struct Loaded {
    own: Vec<PathBuf>,
    config: Vec<PathBuf>,
    trust_config: bool,
    native: Vec<String>,
    files: Vec<(PathBuf, Option<std::time::SystemTime>, u64)>,
}

static LOADED: std::sync::Mutex<Option<(Loaded, Vec<tlmbench_plugin::Found>)>> = std::sync::Mutex::new(None);

fn files_of(dirs: impl Iterator<Item = PathBuf>) -> Vec<(PathBuf, Option<std::time::SystemTime>, u64)> {
    let mut v = Vec::new();
    for d in dirs {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let m = e.metadata().ok();
            v.push((e.path(), m.as_ref().and_then(|m| m.modified().ok()), m.map_or(0, |m| m.len())));
        }
    }
    v.sort();
    v
}

/// Loads the plugins as the command line does (`tlmbench_plugin::install_for_tools`): the folders in `plugins` (else
/// the app's plugins folder) and the `plugins/` of each of `config` (loaded when `trust_config`, else listed as waiting
/// for an OK). A native plugin named in `native` that isn't there or doesn't load is a `PluginError`.
fn load_plugins(
    py: Python<'_>,
    plugins: Option<Vec<String>>,
    native: Option<Vec<String>>,
    config: &[PathBuf],
    trust_config: bool,
) -> PyResult<Vec<tlmbench_plugin::Found>> {
    let own: Vec<PathBuf> = match plugins {
        Some(list) => {
            let list: Vec<PathBuf> = list.into_iter().map(PathBuf::from).collect();
            if let Some(d) = list.iter().find(|d| !d.is_dir()) {
                return Err(PyFileNotFoundError::new_err(format!("no plugins folder at {}", d.display())));
            }
            list
        }
        None => tlmbench_plugin::app_folder().into_iter().collect(),
    };
    let native = native.unwrap_or_default();
    let named = native.clone();
    let key = Loaded {
        files: files_of(own.iter().cloned().chain(config.iter().map(|d| d.join("plugins")))),
        own,
        config: config.to_vec(),
        trust_config,
        native,
    };
    // the lock is taken without the GIL held, so another thread opening at the same time waits without blocking this one
    let found = py.detach(move || {
        let mut last = LOADED.lock().unwrap_or_else(|e| e.into_inner());
        match last.as_ref() {
            Some((k, found)) if *k == key => found.clone(),
            _ => {
                let found = tlmbench_plugin::install_for_tools(&key.own, &key.config, trust_config, &key.native).found;
                *last = Some((key, found.clone()));
                found
            }
        }
    });
    for name in &named {
        match found.iter().find(|f| &f.file == name && f.tier == tlmbench_plugin::Tier::Native && !f.shared) {
            None => {
                let have: Vec<&str> = found
                    .iter()
                    .filter(|f| f.tier == tlmbench_plugin::Tier::Native && !f.shared)
                    .map(|f| f.file.as_str())
                    .collect();
                let have = if have.is_empty() { "none".to_owned() } else { have.join(", ") };
                return Err(PluginError::new_err(format!(
                    "no native plugin {name:?} in the plugins folders (native plugins there: {have})"
                )));
            }
            Some(f) => {
                if let tlmbench_plugin::Status::Failed(why) = &f.status {
                    return Err(PluginError::new_err(format!("the native plugin {name} didn't load: {why}")));
                }
            }
        }
    }
    Ok(found)
}

/// Why opening failed, with what the plugins say: the ones that failed to load and the ones waiting for an OK. A
/// `PluginError` when plugins are part of the story, else the usual `RuntimeError`.
fn open_error(e: impl std::fmt::Display, found: &[tlmbench_plugin::Found]) -> PyErr {
    use tlmbench_plugin::Status;
    let msg = e.to_string().replace("(Settings › Plugins lists them)", "(tlmbench.plugins() lists them)");
    let mut notes = Vec::new();
    for f in found {
        match &f.status {
            Status::Failed(why) => notes.push(format!("{} didn't load: {why}", f.file)),
            Status::Untrusted => notes.push(format!(
                "{} in {} isn't loaded: name that .tlmbench/ folder in config= to load its plugins",
                f.file,
                f.folder.as_deref().unwrap_or("a shared folder")
            )),
            _ => {}
        }
    }
    if notes.is_empty() && !msg.contains("plugin") {
        return err(msg);
    }
    let notes = if notes.is_empty() { String::new() } else { format!(". {}", notes.join("; ")) };
    PluginError::new_err(format!("{msg}{notes}"))
}

/// Opens a recording. `plugins` are plugins folders (None: the app's), `native_plugins` the native ones to turn on; the
/// `plugins/` of each `config` folder load when `config` is given (named, so trusted), and are listed otherwise.
#[pyfunction]
#[pyo3(signature = (path, descriptor=None, cache=None, config=None, plugins=None, native_plugins=None))]
#[allow(clippy::too_many_arguments)]
fn open(
    py: Python<'_>,
    path: &str,
    descriptor: Option<&str>,
    cache: Option<&str>,
    config: Option<Vec<String>>,
    plugins: Option<Vec<String>>,
    native_plugins: Option<Vec<String>>,
) -> PyResult<Rec> {
    let named = config.is_some();
    let config: Vec<PathBuf> = match config {
        Some(c) => c.into_iter().map(PathBuf::from).collect(),
        None => tlmbench_store::config::nearest(Path::new(path)).into_iter().collect(),
    };
    let found = load_plugins(py, plugins, native_plugins, &config, named)?;
    let store = store_for(cache, &config);
    let opened = store.open(Path::new(path), descriptor.map(Path::new)).map_err(|e| open_error(e, &found))?;
    Ok(Rec { opened: Arc::new(opened), config })
}

/// The plugins found and what became of each, as JSON (what `tlmbench plugins --json` prints), loading them as `open`
/// does with these arguments.
#[pyfunction]
#[pyo3(signature = (plugins=None, native_plugins=None, config=None))]
fn plugins(
    py: Python<'_>,
    plugins: Option<Vec<String>>,
    native_plugins: Option<Vec<String>>,
    config: Option<Vec<String>>,
) -> PyResult<String> {
    let config: Vec<PathBuf> = config.unwrap_or_default().into_iter().map(PathBuf::from).collect();
    let found = load_plugins(py, plugins, native_plugins, &config, true)?;
    serde_json::to_string(&found).map_err(err)
}

fn bytes_i64(py: Python<'_>, v: &[i64]) -> Py<PyBytes> {
    let b: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
    PyBytes::new(py, &b).into()
}

fn bytes_f64(py: Python<'_>, v: &[f64]) -> Py<PyBytes> {
    let b: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
    PyBytes::new(py, &b).into()
}

#[pymethods]
impl Rec {
    /// What the recording holds, as JSON: path, format, samples, time source, first and last times, channels.
    fn info(&self) -> PyResult<String> {
        serde_json::to_string(self.opened.recording().info()).map_err(err)
    }

    /// The nearest `.tlmbench/` folders configuration is read from.
    fn config_dirs(&self) -> Vec<String> {
        self.config.iter().map(|p| p.display().to_string()).collect()
    }

    /// Samples `start..end` (indexes): `(times_ns, [values...])`, each little-endian bytes (i64, f64 shown values).
    fn read(
        &self,
        py: Python<'_>,
        channels: Vec<usize>,
        start: usize,
        end: usize,
    ) -> PyResult<(Py<PyBytes>, Vec<Py<PyBytes>>)> {
        let rec = self.opened.recording();
        let n = rec.info().samples;
        let (start, end) = (start.min(n), end.min(n).max(start.min(n)));
        if let Some(&c) = channels.iter().find(|&&c| c >= rec.info().channels.len()) {
            return Err(PyValueError::new_err(format!("no channel {c}")));
        }
        let times = rec.read_times(start, end);
        let cols = channels
            .iter()
            .map(|&c| {
                let (scale, offset) = rec.scale_offset(c);
                bytes_f64(py, &rec.read(c, start, end).to_f64(scale, offset))
            })
            .collect();
        Ok((bytes_i64(py, &times), cols))
    }

    /// Samples `start..end` of `channels` as an Arrow C stream (a `PyCapsule` named `arrow_array_stream`): `time_ns` as int64
    /// and each channel as float64 with its unit in the field metadata. Read by anything that takes the Arrow PyCapsule
    /// interface (pyarrow, polars, DuckDB, ...) without a copy through Python.
    fn arrow_stream<'py>(
        &self,
        py: Python<'py>,
        channels: Vec<usize>,
        start: usize,
        end: usize,
    ) -> PyResult<Bound<'py, PyCapsule>> {
        let rec = self.opened.recording();
        let n = rec.info().samples;
        let (start, end) = (start.min(n), end.min(n).max(start.min(n)));
        if let Some(&c) = channels.iter().find(|&&c| c >= rec.info().channels.len()) {
            return Err(PyValueError::new_err(format!("no channel {c}")));
        }
        let mut fields = vec![Field::new("time_ns", DataType::Int64, false)];
        let mut arrays: Vec<ArrayRef> = vec![Arc::new(Int64Array::from(rec.read_times(start, end)))];
        for &c in &channels {
            let info = &rec.info().channels[c];
            let mut meta = HashMap::new();
            if let Some(u) = &info.unit {
                meta.insert("unit".to_owned(), u.clone());
            }
            fields.push(Field::new(&info.name, DataType::Float64, true).with_metadata(meta));
            let (scale, offset) = rec.scale_offset(c);
            arrays.push(Arc::new(Float64Array::from(rec.read(c, start, end).to_f64(scale, offset))));
        }
        let schema = Arc::new(Schema::new(fields));
        let batch = RecordBatch::try_new(schema.clone(), arrays).map_err(err)?;
        let reader = RecordBatchIterator::new(vec![Ok(batch)], schema);
        let stream = FFI_ArrowArrayStream::new(Box::new(reader));
        PyCapsule::new_with_value_and_destructor(py, stream, c"arrow_array_stream", |s, _| drop(s))
    }

    /// Index of the first sample at or after `t` (ns).
    fn lower_bound(&self, t: i64) -> usize {
        self.opened.recording().lower_bound(t)
    }

    /// The channel reduced to about `width` pixels over `[t0, t1)` (M4: the extremes of each pixel column, so a spike
    /// stays): `(times_ns, values)` as bytes (i64, f32).
    fn view(
        &self,
        py: Python<'_>,
        channel: usize,
        t0: i64,
        t1: i64,
        width: u32,
    ) -> PyResult<(Py<PyBytes>, Py<PyBytes>)> {
        if channel >= self.opened.recording().info().channels.len() {
            return Err(PyValueError::new_err(format!("no channel {channel}")));
        }
        if t1 <= t0 {
            return Err(PyValueError::new_err("t1 must be after t0"));
        }
        let vp = Viewport { t0, t1, width_px: width.clamp(1, 16_384), raw_max: 0 };
        let v = self.opened.view(channel, vp, tlmbench_core::gaps::DEFAULT_FACTOR, Precision::Exact);
        let y: Vec<u8> = v.trace.y.iter().flat_map(|x| x.to_le_bytes()).collect();
        Ok((bytes_i64(py, &v.trace.t), PyBytes::new(py, &y).into()))
    }

    /// The sample nearest `t` for each channel, as JSON `{index, t, values}` (null when empty).
    fn values_at(&self, channels: Vec<usize>, t: i64) -> PyResult<String> {
        let v = self.opened.values_at(&channels, t).map(|(i, ts, values)| {
            serde_json::json!({ "index": i, "t": ts, "values": values.iter().map(|v| (!v.is_nan()).then_some(*v)).collect::<Vec<_>>() })
        });
        Ok(json(&v.unwrap_or(serde_json::Value::Null)))
    }

    /// Exact count, min, max, mean and standard deviation of each channel over `[t0, t1)`, as JSON (null until the
    /// pyramid is built, which `build()` does).
    fn stats(&self, channels: Vec<usize>, t0: i64, t1: i64) -> PyResult<String> {
        let Some(all) = self.opened.stats(&channels, t0, t1) else { return Ok("null".into()) };
        let num = |v: f64| (!v.is_nan()).then_some(v);
        let out: Vec<_> = channels
            .iter()
            .zip(all)
            .map(|(&c, s)| {
                let at = |m: Option<(f64, usize)>| m.map(|(_, i)| self.opened.recording().time_at(i));
                serde_json::json!({
                    "channel": c, "count": s.count, "min": s.min.map(|m| m.0), "min_t": at(s.min),
                    "max": s.max.map(|m| m.0), "max_t": at(s.max), "mean": num(s.mean), "std": num(s.std),
                })
            })
            .collect();
        Ok(json(&serde_json::Value::Array(out)))
    }

    /// Builds the pyramid (exact stats and fast views need it); a no-op once built.
    fn build(&self, py: Python<'_>) -> PyResult<()> {
        let o = self.opened.clone();
        py.detach(move || o.build(&mut |_, _| {})).map_err(err)
    }

    /// Derived channels (design: Derived channels): `recipes` are `(name, expression, unit, category, decimals)` computed
    /// over this recording's channels; with none given, the recipes of the nearest `.tlmbench/` that apply. Returns a new
    /// recording holding this one's channels and then the derived ones, and the recipes that don't apply with why.
    #[pyo3(signature = (recipes=None))]
    #[allow(clippy::type_complexity)]
    fn derive(
        &self,
        py: Python<'_>,
        recipes: Option<Vec<(String, String, Option<String>, Option<String>, Option<u8>)>>,
    ) -> PyResult<(Rec, Vec<(String, String)>)> {
        let list: Vec<tlmbench_expr::Recipe> = match recipes {
            Some(r) => r
                .into_iter()
                .map(|(name, expr, unit, category, decimals)| tlmbench_expr::Recipe {
                    name,
                    expr,
                    unit,
                    category,
                    decimals,
                    automatic: false,
                })
                .collect(),
            None => tlmbench_store::config::shared_recipes(&self.config),
        };
        let base = self.opened.clone();
        let store = base.store().clone();
        store.set_expr_env(tlmbench_store::config::expr_env(&self.config));
        let (joined, skipped) = py
            .detach(move || -> Result<_, tlmbench_store::Error> {
                let d = store.open_derived(&base, &list)?;
                let skipped: Vec<(String, String)> =
                    d.skipped.iter().map(|(n, e)| (n.clone(), e.msg.clone())).collect();
                let opened = match d.opened {
                    Some(o) => store.join(base.clone(), Arc::new(o))?,
                    None => return Ok((None, skipped)),
                };
                Ok((Some(opened), skipped))
            })
            .map_err(err)?;
        let opened = match joined {
            Some(o) => Arc::new(o),
            None => self.opened.clone(),
        };
        Ok((Rec { opened, config: self.config.clone() }, skipped))
    }

    /// The events kept for this recording, as JSON: the ones you added (in the app's cache) and the ones shared in the
    /// nearest `.tlmbench/events/`, in start order.
    fn events(&self) -> PyResult<String> {
        serde_json::to_string(&self.all_events()?).map_err(err)
    }

    /// Adds an event (a marker when `duration_ns` is 0, else a range) to this recording's own events in the app's cache:
    /// nothing is written beside the data. Returns the event as JSON.
    #[pyo3(signature = (name, start_ns, duration_ns=0, category="", channels=None, note=None))]
    fn add_event(
        &self,
        name: &str,
        start_ns: i64,
        duration_ns: i64,
        category: &str,
        channels: Option<Vec<String>>,
        note: Option<String>,
    ) -> PyResult<String> {
        if name.trim().is_empty() {
            return Err(PyValueError::new_err("an event needs a name"));
        }
        let o = &self.opened;
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let ev = tlmbench_store::events::Event {
            id: format!("py{at:x}"),
            name: name.trim().to_owned(),
            start: start_ns.to_string(),
            duration: duration_ns.to_string(),
            category: category.to_owned(),
            source: "user".into(),
            channels: channels.unwrap_or_default(),
            by: None,
            note,
        };
        let id = ev.id.clone();
        let all = tlmbench_store::events::save(o.store().root(), o.identity(), ev).map_err(err)?;
        serde_json::to_string(&all.iter().find(|e| e.id == id)).map_err(err)
    }

    /// Removes one of the events you added, by id.
    fn delete_event(&self, id: &str) -> PyResult<()> {
        let o = &self.opened;
        tlmbench_store::events::delete(o.store().root(), o.identity(), id).map_err(err)?;
        Ok(())
    }

    /// Runs a check set (TOML text, or the name of one in the nearest `.tlmbench/checks`): its results as JSON.
    fn check(&self, py: Python<'_>, set: &str) -> PyResult<String> {
        let set = if set.contains('\n') || set.contains('=') {
            tlmbench_store::checks::from_toml(set).map_err(PyValueError::new_err)?
        } else {
            let mut found = None;
            for d in self.config.iter().rev() {
                found = found.or_else(|| tlmbench_store::checks::Sets::in_dir(&d.join("checks")).get(set));
            }
            found.ok_or_else(|| PyValueError::new_err(format!("no check set called {set:?}")))?
        };
        let o = self.opened.clone();
        let store = o.store().clone();
        let recipes = tlmbench_store::config::shared_recipes(&self.config);
        let env = tlmbench_store::config::expr_env(&self.config);
        let res = py.detach(move || store.run_checks_with(&o, &set, &recipes, env)).map_err(err)?;
        serde_json::to_string(&res).map_err(err)
    }

    /// Writes the recording (`fmt`: csv, parquet, arrow, hdf5 or mat) to `out`; the path written and the rows.
    #[pyo3(signature = (out, fmt, channels=None, start=0, end=None))]
    fn convert(
        &self,
        py: Python<'_>,
        out: &str,
        fmt: &str,
        channels: Option<Vec<usize>>,
        start: usize,
        end: Option<usize>,
    ) -> PyResult<(String, u64)> {
        use tlmbench_export::{Format, Options};
        let format = match fmt {
            "csv" => Format::Csv,
            "parquet" => Format::Parquet,
            "arrow" => Format::Arrow,
            "hdf5" => Format::Hdf5,
            "mat" => Format::Mat,
            other => {
                return Err(PyValueError::new_err(format!(
                    "{other:?} isn't a format (csv, parquet, arrow, hdf5, mat)"
                )));
            }
        };
        let o = self.opened.clone();
        let n = o.recording().info().samples;
        // all channels leaves out the recording's own time column: the export writes the time once
        let chans = channels.unwrap_or_else(|| tlmbench_export::all_channels(o.recording()));
        let opts = Options::new(format, chans, start, end.unwrap_or(n).min(n));
        let out = PathBuf::from(out);
        // the folder is made if it's missing, as the command line's --out is
        if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| PyRuntimeError::new_err(format!("{}: {e}", dir.display())))?;
        }
        let w = py.detach(move || tlmbench_export::export(o.recording(), &opts, &out)).map_err(err)?;
        Ok((w.path.display().to_string(), w.rows))
    }

    /// Export to HTML: the same folder as `tlmbench export html`, or with `single_file` the same one file. `layout` is a
    /// shared view as JSON text or empty; `start_ns` and `until_ns` cut the time. The recording's events and the widgets
    /// shared in its `.tlmbench/` folders go with it, as the command line sends them. `locked`: the viewer opens with its
    /// view held, as an export's does.
    #[pyo3(signature = (out, layout=None, channels=None, raw=None, mode="auto", budget=None, start_ns=None, until_ns=None, single_file=false, locked=true))]
    #[allow(clippy::too_many_arguments)]
    fn export_html(
        &self,
        py: Python<'_>,
        out: &str,
        layout: Option<&str>,
        channels: Option<Vec<usize>>,
        raw: Option<Vec<usize>>,
        mode: &str,
        budget: Option<u64>,
        start_ns: Option<i64>,
        until_ns: Option<i64>,
        single_file: bool,
        locked: bool,
    ) -> PyResult<String> {
        use tlmbench_export::html;
        let layout: serde_json::Value = match layout {
            Some(t) if !t.trim().is_empty() => {
                serde_json::from_str(t).map_err(|e| PyValueError::new_err(format!("the layout: {e}")))?
            }
            _ => serde_json::Value::Null,
        };
        let mode = match mode {
            "full" => html::Mode::Full,
            "light" => html::Mode::Light,
            "auto" => html::Mode::Auto,
            other => return Err(PyValueError::new_err(format!("{other:?} isn't a mode (auto, full, light)"))),
        };
        let viewer = if single_file { html::embedded_single_viewer() } else { html::embedded_viewer() };
        if single_file && viewer.is_empty() {
            return Err(PyRuntimeError::new_err(
                "this copy of tlmbench has no viewer: install it from a wheel, or run `just viewer` before you build it",
            ));
        }
        let o = self.opened.clone();
        let info = o.recording().info().clone();
        let chans = channels.unwrap_or_else(|| (0..info.channels.len()).collect());
        let out = PathBuf::from(out);
        // the events on the charts, and in Light the raw samples around them
        let events = self.all_events()?;
        let spans: Vec<(i64, i64)> =
            events.iter().filter_map(|e| Some((e.start.parse().ok()?, e.duration.parse().ok()?))).collect();
        let windows =
            html::window_spans(html::Window::default(), false, &spans, &[]).map_err(PyRuntimeError::new_err)?;
        let shared: Vec<serde_json::Value> = self
            .config
            .iter()
            .flat_map(|d| tlmbench_store::config::from_folder(d).widgets)
            .map(|w| serde_json::json!({ "id": format!("sw_{}", w.id), "name": w.name, "icon": w.icon, "svg": w.svg, "angle": w.angle, "code": w.code, "by": w.by }))
            .collect();
        let widgets = tlmbench_export::widgets::export_widgets(&shared);
        let report = py
            .detach(move || {
                let f = html::File {
                    name: file_name(&info),
                    rec: o.recording(),
                    channels: chans,
                    raw: raw.unwrap_or_default(),
                    windows,
                };
                let extra = serde_json::json!({
                    "layout": layout, "events": [{ "file": 0, "events": events }], "checks": [], "widgets": widgets,
                    "display": { "locked": locked },
                    "tool": { "name": "tlmbench-python", "version": env!("CARGO_PKG_VERSION") },
                });
                let opts = html::Options {
                    mode,
                    budget: budget.unwrap_or(html::DEFAULT_BUDGET),
                    from: start_ns,
                    until: until_ns,
                };
                if single_file {
                    let limit = budget.unwrap_or(html::SINGLE_FILE_LIMIT);
                    return html::export_single(&out, &[f], extra, &opts, limit, &viewer, &mut |_, _| {}).map(|r| r.0);
                }
                let report = html::export(&out, &[f], extra, &opts)?;
                if !viewer.is_empty() {
                    html::write_viewer(&out, &viewer)?;
                }
                Ok::<_, tlmbench_export::Error>(report)
            })
            .map_err(err)?;
        serde_json::to_string(&report).map_err(err)
    }
}

impl Rec {
    /// This recording's events in start order: your own (the app's cache) and the ones shared in its `.tlmbench/` folders.
    fn all_events(&self) -> PyResult<Vec<tlmbench_store::events::Event>> {
        let o = &self.opened;
        let mut all = tlmbench_store::events::list(o.store().root(), o.identity()).map_err(err)?;
        for e in tlmbench_store::config::shared_events(&self.config, o.identity(), &file_name(o.recording().info())) {
            if !all.iter().any(|x| x.id == e.id) {
                all.push(e);
            }
        }
        all.sort_by_key(|e| e.start.parse::<i64>().unwrap_or(0));
        Ok(all)
    }
}

/// The recording's file name, as an export and the shared events know it.
fn file_name(info: &tlmbench_core::RecordingInfo) -> String {
    info.path.file_name().map_or_else(|| "recording".into(), |n| n.to_string_lossy().into_owned())
}

/// Every object in a `.tlmbench/` folder (or the nearest one above `path`), as JSON: `{"dir", "objects": [{"kind", "name",
/// "files": {relative path: text}}], "problems": [{"path", "why"}]}`. A folder with none has nothing.
/// An ISO 8601 time in nanoseconds, as the command line reads it, or None.
#[pyfunction]
fn parse_iso(text: &str) -> Option<i64> {
    tlmbench_core::datetime::parse_iso(text)
}

#[pyfunction]
fn config_objects(path: &str) -> PyResult<String> {
    let p = Path::new(path);
    let dir = if p.file_name().is_some_and(|n| n == ".tlmbench") {
        Some(p.to_path_buf())
    } else {
        tlmbench_store::config::nearest(p)
    };
    let Some(dir) = dir else { return Ok(json(&serde_json::json!({ "dir": null, "objects": [], "problems": [] }))) };
    let (items, problems) = tlmbench_store::config::read_folder(&dir);
    let objects: Vec<serde_json::Value> = items
        .iter()
        .map(|i| {
            let files: serde_json::Map<String, serde_json::Value> = i
                .files
                .iter()
                .map(|(p, b)| (p.clone(), serde_json::Value::String(String::from_utf8_lossy(b).into_owned())))
                .collect();
            serde_json::json!({ "kind": i.kind, "name": i.name, "files": files })
        })
        .collect();
    let problems: Vec<serde_json::Value> =
        problems.iter().map(|x| serde_json::json!({ "path": x.path, "why": x.why })).collect();
    Ok(json(&serde_json::json!({ "dir": dir.display().to_string(), "objects": objects, "problems": problems })))
}

#[pymodule]
fn _core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(open, m)?)?;
    m.add_function(wrap_pyfunction!(config_objects, m)?)?;
    m.add_function(wrap_pyfunction!(parse_iso, m)?)?;
    m.add_function(wrap_pyfunction!(plugins, m)?)?;
    m.add("PluginError", m.py().get_type::<PluginError>())?;
    m.add_class::<Rec>()?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
