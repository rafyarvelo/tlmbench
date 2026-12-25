//! TelemetryBench plugins: custom decoders, payload decoders and alignment estimators as WASM components on wasmtime (sandboxed), and
//! native decoders (trusted code).
//!
//! [`install`] reads the plugins folders and hands what it loads to the decoders (`tlmbench_decode::plugin`) and to
//! alignment (`tlmbench_store::align`); [`Found`] is what Settings lists, loaded or not.
//!
//! Trust: a `.wasm` file runs in the sandbox, so it loads from the person's own folder and from a folder's shared
//! `.tlmbench/plugins/` once the person has trusted that folder (until then they are listed, not loaded). A native library runs with the person's rights, so it loads only from their own folder and
//! only once they turn it on (by file name): until then it isn't even opened.

pub mod choices;
mod decoder;
mod estimator;
mod native;
mod needs;
mod payload;
mod wasm;

use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use decoder::WasmDecoder;
pub use estimator::WasmEstimator;
pub use native::NativeDecoder;
pub use payload::WasmPayload;
pub use tlmbench_decode::plugin::Tier;
pub use wasm::Limits;

use tlmbench_decode::companion::{Choice, Needs};
use tlmbench_decode::payload::PayloadPlugin;
use tlmbench_decode::plugin::DecoderPlugin;
use tlmbench_store::align::EstimatorPlugin;

/// What a plugin does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Decoder,
    Estimator,
    /// Decodes the payloads of a packet type or a field a descriptor names it for.
    Payload,
}

/// A WASM plugin file loaded on its own (the author's `tlmbench plugins --check`).
#[derive(Debug)]
pub enum Loaded {
    Decoder(WasmDecoder),
    Estimator(WasmEstimator),
    Payload(WasmPayload),
}

/// Loads one `.wasm` file, whichever world it implements, with what the `settings.toml` beside it chooses for it.
pub fn load_wasm(path: &Path) -> Result<Loaded, String> {
    match wasm::kind_of(&wasm::load(path)?) {
        Some(Kind::Decoder) => {
            let d = WasmDecoder::load(path)?;
            let c = chosen(path.parent(), &d.info().name, None, d.needs())?;
            Ok(Loaded::Decoder(d.with_choice(c)))
        }
        Some(Kind::Estimator) => WasmEstimator::load(path).map(Loaded::Estimator),
        Some(Kind::Payload) => {
            let p = WasmPayload::load(path)?;
            let c = chosen(path.parent(), &p.info().name, None, p.needs())?;
            Ok(Loaded::Payload(p.with_choice(c)))
        }
        None => Err(format!("{}: it implements no decoder, estimator or payload world", path.display())),
    }
}

/// What the person chose for the plugin `name` (from the shared folder `shared`, when it is a folder's) in their
/// plugins folder `own`. A plugin that asks for nothing has no choice to read.
fn chosen(own: Option<&Path>, name: &str, shared: Option<&Path>, needs: &Needs) -> Result<Choice, String> {
    match own {
        Some(own) if !needs.is_empty() => choices::read(own, &choices::key(name, shared)),
        _ => Ok(Choice::default()),
    }
}

/// Where a plugin stands.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(tag = "state", content = "why", rename_all = "lowercase")]
pub enum Status {
    Loaded,
    /// A native plugin the person hasn't turned on: not loaded.
    Off,
    /// In a folder's shared plugins that the person hasn't trusted yet: listed, not loaded (not even compiled).
    Untrusted,
    /// Loading failed, or it isn't allowed here.
    Failed(String),
}

/// One plugin file, as Settings lists it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Found {
    /// The file name: what turning a native plugin on is keyed by.
    pub file: String,
    pub path: PathBuf,
    pub tier: Tier,
    /// None until the plugin has been loaded.
    pub kind: Option<Kind>,
    /// The name the plugin gives; the file's stem when it isn't loaded.
    pub name: String,
    pub version: Option<String>,
    pub description: Option<String>,
    /// The file name patterns a decoder opens (`*` matches any text); empty until loaded, and for the other kinds.
    pub files: Vec<String>,
    /// Found in a folder's shared `.tlmbench/plugins/` and not the person's own.
    pub shared: bool,
    /// For a shared plugin: that plugins folder, which is what trusting it is keyed by.
    pub folder: Option<String>,
    /// The files and settings it asks for (Settings shows a field for each), what is chosen for them, and the name that
    /// is kept under ([`choices::write`]). Nothing until loaded.
    pub needs: Needs,
    pub choice: Choice,
    pub choice_key: String,
    pub status: Status,
}

/// What `install` loaded.
#[derive(Debug, Default)]
pub struct Installed {
    pub found: Vec<Found>,
}

impl Found {
    fn asks(&mut self, needs: &Needs, choice: &Choice, from: Option<&Path>) {
        (self.needs, self.choice) = (needs.clone(), choice.clone());
        self.choice_key = choices::key(&self.name, from);
    }
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
        .collect();
    v.sort();
    v
}

/// Reads the plugins folders and replaces the loaded plugins everywhere. `own` is the person's plugins folder (the
/// only one native plugins load from), `shared` are folders' `.tlmbench/plugins/` and `trusted` the ones the person
/// has said to load (by path; an untrusted folder's plugins are only listed), `native_on` the file names of the
/// native plugins they have turned on.
pub fn install(own: Option<&Path>, shared: &[PathBuf], trusted: &[String], native_on: &[String]) -> Installed {
    let own: Vec<PathBuf> = own.map(Path::to_path_buf).into_iter().collect();
    install_dirs(&own, shared, trusted, native_on)
}

/// The app's plugins folder (the one Settings › Plugins opens): where the command line and Python look when no
/// folder is named.
pub fn app_folder() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("io.github.rafyarvelo.tlmbench").join("plugins"))
}

/// What the command line and Python load: the person's plugins folders `own` (the CLI's `--plugins`, Python's
/// `plugins=`; give [`app_folder`] for the default) and the `plugins/` of each configuration folder in `config`. A
/// configuration folder the person named is their own choice, so with `trust_config` its plugins load; without, they
/// are listed as waiting for an OK, as the app lists an untrusted folder's. Folders that don't exist are skipped.
/// Native plugins load only from `own`, and only those named in `native_on`.
pub fn install_for_tools(own: &[PathBuf], config: &[PathBuf], trust_config: bool, native_on: &[String]) -> Installed {
    let own: Vec<PathBuf> = own.iter().filter(|d| d.is_dir()).cloned().collect();
    let shared: Vec<PathBuf> = config.iter().map(|d| d.join("plugins")).filter(|d| d.is_dir()).collect();
    let trusted: Vec<String> =
        if trust_config { shared.iter().map(|d| d.to_string_lossy().into_owned()).collect() } else { Vec::new() };
    install_dirs(&own, &shared, &trusted, native_on)
}

fn install_dirs(own: &[PathBuf], shared: &[PathBuf], trusted: &[String], native_on: &[String]) -> Installed {
    let mut found = Vec::new();
    let mut decoders: Vec<Arc<dyn DecoderPlugin>> = Vec::new();
    let mut estimators: Vec<Arc<dyn EstimatorPlugin>> = Vec::new();
    let mut payloads: Vec<Arc<dyn PayloadPlugin>> = Vec::new();
    let dirs = own.iter().map(|d| (d.clone(), false)).chain(shared.iter().map(|d| (d.clone(), true)));
    for (dir, is_shared) in dirs {
        for path in files_in(&dir) {
            let file = path.file_name().unwrap().to_string_lossy().into_owned();
            let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let mut f = Found {
                file: file.clone(),
                path: path.clone(),
                tier: Tier::Wasm,
                kind: None,
                name: path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                version: None,
                description: None,
                files: Vec::new(),
                shared: is_shared,
                folder: is_shared.then(|| dir.to_string_lossy().into_owned()),
                needs: Needs::default(),
                choice: Choice::default(),
                choice_key: String::new(),
                status: Status::Loaded,
            };
            // a folder's plugin reads your choices for it, never any the folder brings
            let (chooser, from) = if is_shared { (own.first(), Some(&dir)) } else { (Some(&dir), None) };
            let (chooser, from) = (chooser.map(PathBuf::as_path), from.map(PathBuf::as_path));
            let held_back = is_shared && !trusted.contains(&dir.to_string_lossy().into_owned());
            if ext == "wasm" && held_back {
                f.status = Status::Untrusted;
            } else if ext == "wasm" {
                match wasm::load(&path).map(|c| (wasm::kind_of(&c), c)) {
                    Err(e) => f.status = Status::Failed(e),
                    Ok((None, _)) => {
                        f.status = Status::Failed("it implements no decoder, estimator or payload world".into())
                    }
                    Ok((Some(Kind::Decoder), _)) => match WasmDecoder::load(&path)
                        .and_then(|d| Ok((chosen(chooser, &d.info().name, from, d.needs())?, d)))
                    {
                        Ok((c, d)) => {
                            fill(&mut f, Kind::Decoder, d.info());
                            f.asks(d.needs(), &c, from);
                            decoders.push(Arc::new(d.with_choice(c)));
                        }
                        Err(e) => f.status = Status::Failed(e),
                    },
                    Ok((Some(Kind::Estimator), _)) => match WasmEstimator::load(&path) {
                        Ok(e) => {
                            fill(&mut f, Kind::Estimator, e.info());
                            estimators.push(Arc::new(e));
                        }
                        Err(e) => f.status = Status::Failed(e),
                    },
                    Ok((Some(Kind::Payload), _)) => match WasmPayload::load(&path)
                        .and_then(|p| Ok((chosen(chooser, &p.info().name, from, p.needs())?, p)))
                    {
                        Ok((c, p)) => {
                            fill(&mut f, Kind::Payload, p.info());
                            f.asks(p.needs(), &c, from);
                            payloads.push(Arc::new(p.with_choice(c)));
                        }
                        Err(e) => f.status = Status::Failed(e),
                    },
                }
            } else if ext == std::env::consts::DLL_EXTENSION {
                f.tier = Tier::Native;
                f.kind = Some(Kind::Decoder);
                if is_shared {
                    f.status = Status::Failed("Native plugins load only from your own plugins folder".into());
                } else if !native_on.contains(&file) {
                    f.status = Status::Off;
                } else {
                    match NativeDecoder::load(&path) {
                        Ok(d) => {
                            fill(&mut f, Kind::Decoder, d.info());
                            decoders.push(Arc::new(d));
                        }
                        Err(e) => f.status = Status::Failed(e),
                    }
                }
            } else {
                continue;
            }
            found.push(f);
        }
    }
    tlmbench_decode::plugin::set_plugins(decoders);
    tlmbench_store::align::set_estimators(estimators);
    tlmbench_decode::payload::set_payload_plugins(payloads);
    Installed { found }
}

fn fill(f: &mut Found, kind: Kind, info: &tlmbench_decode::plugin::PluginInfo) {
    f.kind = Some(kind);
    f.name = info.name.clone();
    f.version = Some(info.version.clone());
    f.description = info.description.clone();
    f.files = info.files.clone();
}
