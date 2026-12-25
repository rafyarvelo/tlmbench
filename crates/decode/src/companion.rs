//! What a plugin is lent besides the recording: companion files and its settings.
//!
//! A **companion file** says how the recording's data is laid out (a message definition, an interface description), or
//! is anything else a plugin needs to read. A descriptor names one for its payload plugins (`companion =
//! "telemetry.def"`, id [`COMPANION`]), and a plugin asks for its own ([`Needs::files`]). **Settings** are fields the
//! plugin declares ([`Needs::settings`]): Settings › Plugins shows them, and the person's values go to the plugin.
//!
//! The host finds and reads the files, once per open; the plugin gets bytes, never a path. All that was lent is part of
//! the cache key ([`Lent::key`]), so a recording whose companion file or plugin setting changed is decoded again, and
//! one whose companion file is only copied or touched is not.
//!
//! Where a file is looked for, first found wins: beside the recording, beside the descriptor that names it, in the
//! shared `.tlmbench/decoders/` of the recording's folder, the file the person chose in Settings › Plugins, then their
//! own `decoders/` in the app cache. The folder comes first because its file is the one that goes with its data; the
//! last two are the person's, so a read-only folder needs nothing written to it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::descriptor::{companion_name_ok, name_matches, shared_dirs};
use crate::plugin_settings::{self, PluginSettings};

/// The largest companion file read: a plugin holds it in its memory (1 GiB) beside what it makes of it, and the host
/// hashes it on every open.
pub const MAX_BYTES: u64 = 64 << 20;
/// The most a folder's file of plugin settings may hold: a few values.
const MAX_SETTINGS: u64 = 1 << 20;

/// The id of the file a descriptor names with `companion = "…"`.
pub const COMPANION: &str = "companion";

/// A file a plugin asks for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Need {
    /// What the plugin calls it.
    pub id: String,
    /// The file's name, or a pattern with `*` that one file in a folder matches (`*.def`). Empty: it is only ever the
    /// file chosen in Settings.
    pub name: String,
    /// What Settings calls it.
    pub label: String,
    /// Without it the recording doesn't open; else the plugin goes on with none.
    pub required: bool,
}

/// A field a plugin asks for in Settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Field {
    pub key: String,
    pub label: String,
    pub help: Option<String>,
    #[serde(flatten)]
    pub kind: FieldKind,
    /// The value until the person sets one.
    pub default: String,
    /// Each person's own (a taste, an operator's name, a path on their computer): never shared with a folder, and
    /// never taken from one.
    pub personal: bool,
}

/// What a field takes. Every value is text: a number as typed, a toggle `true` or `false`, a choice its own text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "choices", rename_all = "lowercase")]
pub enum FieldKind {
    Text,
    Number,
    Toggle,
    Choice(Vec<String>),
}

/// The longest text value: a setting is a line, not a file.
const MAX_TEXT: usize = 4096;

impl FieldKind {
    /// Whether `v` is a value of this kind.
    pub fn check(&self, v: &str) -> Result<(), String> {
        let ok = match self {
            FieldKind::Text => v.len() <= MAX_TEXT,
            FieldKind::Number => v.trim().parse::<f64>().is_ok_and(f64::is_finite),
            FieldKind::Toggle => v == "true" || v == "false",
            FieldKind::Choice(c) => c.iter().any(|x| x == v),
        };
        let what = match self {
            _ if ok => return Ok(()),
            FieldKind::Text => format!("longer than {MAX_TEXT} bytes"),
            FieldKind::Number => "not a number".into(),
            FieldKind::Toggle => "not true or false".into(),
            FieldKind::Choice(c) => format!("not one of {}", c.join(", ")),
        };
        let short: String = v.chars().take(40).collect();
        Err(format!("\"{short}\" is {what}"))
    }
}

/// What a plugin asks for besides the recording.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Needs {
    pub files: Vec<Need>,
    pub settings: Vec<Field>,
}

/// What a plugin that asks for nothing needs.
pub static NOTHING: Needs = Needs { files: Vec::new(), settings: Vec::new() };

impl Needs {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.settings.is_empty()
    }

    /// Whether Settings can show it and the host serve it: a plugin whose needs aren't well formed doesn't load.
    pub fn check(&self) -> Result<(), String> {
        const MOST: usize = 64;
        if self.files.len() > MOST || self.settings.len() > MOST {
            return Err(format!("it asks for more than {MOST} files or settings"));
        }
        let word = |w: &str| {
            !w.is_empty() && w.len() <= 64 && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        };
        let line = |l: &str| !l.trim().is_empty() && l.len() <= 200 && !l.chars().any(char::is_control);
        let mut seen = std::collections::HashSet::new();
        for f in &self.files {
            if !word(&f.id) || !line(&f.label) || !seen.insert(&f.id) {
                return Err(format!("the file {:?} it asks for needs an id of its own and a label", f.id));
            }
            if !f.name.is_empty() {
                companion_name_ok(&f.name)?;
            }
        }
        let mut seen = std::collections::HashSet::new();
        for s in &self.settings {
            if !word(&s.key) || !line(&s.label) || !seen.insert(&s.key) {
                return Err(format!("the setting {:?} it asks for needs a key of its own and a label", s.key));
            }
            s.kind.check(&s.default).map_err(|e| format!("the setting {:?}: its default {e}", s.key))?;
        }
        Ok(())
    }
}

/// What the person chose for a plugin in Settings › Plugins.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    /// By a setting's key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub settings: BTreeMap<String, String>,
    /// By a file's id: where it is.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, PathBuf>,
    /// The folders (their `.tlmbench/`) whose shared settings for this plugin the person set aside for their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mine: Vec<PathBuf>,
}

/// The choice of a plugin nothing was chosen for.
pub static UNCHOSEN: Choice = Choice { settings: BTreeMap::new(), files: BTreeMap::new(), mine: Vec::new() };

/// What one open lends a plugin.
#[derive(Clone, Debug, Default)]
pub struct Lent {
    /// By id, in the order asked. A file it does without isn't here.
    files: Vec<(String, Companion)>,
    /// Every setting it declares, set or default.
    settings: BTreeMap<String, String>,
    /// The ones among them that a folder shares, and what to say of others it names.
    shared: BTreeMap<String, String>,
    ignored: Vec<String>,
}

impl Lent {
    pub fn file(&self, id: &str) -> Option<&Companion> {
        self.files.iter().find(|(i, _)| i == id).map(|(_, c)| c)
    }

    pub fn setting(&self, key: &str) -> Option<&str> {
        self.settings.get(key).map(String::as_str)
    }

    /// The settings that came from the folder's `.tlmbench/`: a live recording keeps them with it.
    pub fn shared(&self) -> &BTreeMap<String, String> {
        &self.shared
    }

    /// What it adds to a cache key: the values that count, wherever they came from; nothing for a plugin that asks for nothing, whose entries stay as they were.
    pub fn key(&self) -> String {
        let mut out = String::new();
        // lengths first: no two lists read the same
        for (id, c) in &self.files {
            out += &format!("\0file {id} {} {} {}", c.name.len(), c.name, c.hash);
        }
        for (k, v) in &self.settings {
            out += &format!("\0setting {k} {} {v}", v.len());
        }
        out
    }

    /// The notes a recording decoded with it carries.
    pub fn notes(&self) -> Vec<String> {
        let mut out: Vec<String> = self.files.iter().map(|(_, c)| c.note()).collect();
        if !self.shared.is_empty() {
            let all: Vec<String> = self.shared.iter().map(|(k, v)| format!("{k} {v:?}")).collect();
            out.push(format!("Plugin settings from the folder's .tlmbench/: {}", all.join(", ")));
        }
        out.extend(self.ignored.iter().cloned());
        out
    }
}

/// Finds and reads what the plugin called `plugin` asks for (`needs`). `named` is the companion file a descriptor names: it stands for the plugin's
/// file [`COMPANION`], whether or not the plugin asked for one. `recording` itself is never a companion file.
///
/// A setting a folder shares wins over the person's own, as the folder's own file does: the same data reads the same for
/// everyone, until the person sets that folder's aside (`choice.mine`).
pub fn lend(
    plugin: &str,
    needs: &Needs,
    choice: &Choice,
    named: Option<&str>,
    places: &Places,
    recording: Option<&Path>,
) -> Result<Lent, String> {
    let mut lent = Lent::default();
    let by_descriptor = |n: &str| Need { id: COMPANION.into(), name: n.into(), label: String::new(), required: true };
    let wanted = named
        .map(by_descriptor)
        .into_iter()
        .chain(needs.files.iter().filter(|f| named.is_none() || f.id != COMPANION).cloned());
    for need in wanted {
        let chosen = choice.files.get(&need.id);
        if let Some(c) = get(&need, chosen.map(PathBuf::as_path), places, recording)? {
            lent.files.push((need.id, c));
        }
    }
    if needs.settings.is_empty() {
        return Ok(lent);
    }
    for dir in places.shared.iter().filter(|d| !choice.mine.iter().any(|m| same_dir(m, d))) {
        for (key, v) in shared_settings(dir, plugin)?.map(|s| s.settings).unwrap_or_default() {
            match needs.settings.iter().find(|f| f.key == key) {
                Some(f) if f.personal => lent.ignored.push(format!(
                    "The folder's .tlmbench/ sets {:?} for the plugin {plugin:?}, which is each person's own: not used",
                    f.label
                )),
                Some(f) => {
                    let place = dir.join(plugin_settings::DIR);
                    let bad = |e| format!("its setting {}: {e} (shared in {})", f.label, place.display());
                    f.kind.check(&v).map_err(bad)?;
                    // the first folder that has it wins
                    lent.shared.entry(key).or_insert(v);
                }
                None => lent.ignored.push(format!(
                    "The folder's .tlmbench/ sets {key:?} for the plugin {plugin:?}, which has no such setting"
                )),
            }
        }
    }
    for f in &needs.settings {
        let v = match (lent.shared.get(&f.key), choice.settings.get(&f.key)) {
            (Some(v), _) => v,
            (None, own) => {
                let v = own.unwrap_or(&f.default);
                f.kind.check(v).map_err(|e| format!("its setting {}: {e} (Settings › Plugins)", f.label))?;
                v
            }
        };
        lent.settings.insert(f.key.clone(), v.clone());
    }
    Ok(lent)
}

/// What the `.tlmbench/` folder `dir` shares for the plugin called `plugin`. Only regular files in the folder itself
/// count, as with companion files. The plugin's own file not reading is an error, since its values would be missed; one
/// of another name is `tlmbench validate`'s to report.
fn shared_settings(dir: &Path, plugin: &str) -> Result<Option<PluginSettings>, String> {
    let place = Place { dir: dir.join(plugin_settings::DIR), own: false };
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&place.dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    paths.sort();
    let own = PluginSettings::new(plugin, BTreeMap::new()).file_name();
    let mut found: Option<(PathBuf, PluginSettings)> = None;
    for p in paths {
        let bad = |e: String| format!("the folder's plugin settings {}: {e}", p.display());
        let s = match read(&place, p.clone(), MAX_SETTINGS)
            .and_then(|c| PluginSettings::parse(&String::from_utf8_lossy(c.bytes())))
        {
            Ok(s) if s.plugin == plugin => s,
            Err(e) if p.file_name().is_some_and(|n| n == own.as_str()) => return Err(bad(e)),
            _ => continue,
        };
        if let Some((first, _)) = &found {
            return Err(bad(format!("{} is for the plugin {plugin:?} too: keep one", first.display())));
        }
        found = Some((p, s));
    }
    Ok(found.map(|(_, s)| s))
}

/// Whether two paths are one folder, however each is written.
fn same_dir(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// A companion file as read: its bytes are what the key hashes and what the plugin sees, whatever happens to the file
/// afterwards. Cheap to clone.
#[derive(Clone)]
pub struct Companion {
    name: String,
    path: PathBuf,
    hash: String,
    bytes: Arc<Vec<u8>>,
}

impl std::fmt::Debug for Companion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Companion({}, {} bytes, {})", self.path.display(), self.bytes.len(), &self.hash[..8])
    }
}

impl Companion {
    fn new(name: String, path: PathBuf, bytes: Vec<u8>) -> Self {
        let hash = blake3::hash(&bytes).to_hex()[..32].to_owned();
        Self { name, path, hash, bytes: Arc::new(bytes) }
    }

    /// Its file name.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// At most `len` bytes from `offset` (fewer at the end).
    pub fn read(&self, offset: u64, len: usize) -> &[u8] {
        let a = usize::try_from(offset).unwrap_or(usize::MAX).min(self.bytes.len());
        &self.bytes[a..a.saturating_add(len).min(self.bytes.len())]
    }

    /// Whether `other` has the same name and content.
    pub fn same_as(&self, other: &Companion) -> bool {
        (&self.name, &self.hash) == (&other.name, &other.hash)
    }

    /// The note a recording read with it carries: which file, and the start of its hash to tell versions apart.
    pub fn note(&self) -> String {
        format!("Read with {} ({}, content {})", self.name, size(self.bytes.len()), &self.hash[..8])
    }
}

fn size(n: usize) -> String {
    match n {
        0..1000 => format!("{n} bytes"),
        1000..1_000_000 => format!("{:.1} KB", n as f64 / 1e3),
        _ => format!("{:.1} MB", n as f64 / 1e6),
    }
}

/// A folder a companion file is looked for in.
#[derive(Clone, Debug, PartialEq)]
struct Place {
    dir: PathBuf,
    /// The person's own folder: a link in it may lead anywhere. In any other (it may have come from someone else), a
    /// link that leads out of the folder isn't followed, so a shared folder can't have the app read a file elsewhere.
    own: bool,
}

/// The folders to look in, best first, for one open: a file read from them is read once and shared by all that ask for it
/// (every packet type and field of a descriptor), so what a descriptor costs doesn't grow with its fields.
#[derive(Clone, Debug, Default)]
pub struct Places {
    files: Vec<Place>,
    reads: Arc<Mutex<Vec<(Place, Companion)>>>,
    /// The `.tlmbench/` folders whose shared plugin settings count.
    shared: Vec<PathBuf>,
}

impl Places {
    /// For a recording at `path` (with the descriptor file that names the companion, when one does).
    pub fn of(path: &Path, descriptor: Option<&Path>, cache_root: &Path) -> Self {
        let dir = parent(path);
        let mut dirs = vec![dir.clone()];
        dirs.extend(descriptor.map(parent));
        let decoders = shared_dirs(&dir);
        let shared = decoders.iter().map(|d| parent(d)).collect();
        dirs.extend(decoders);
        Self::in_dirs(dirs, cache_root).sharing(shared)
    }

    /// The same, with the plugin settings that the `.tlmbench/` folders `dirs` share.
    pub fn sharing(self, dirs: Vec<PathBuf>) -> Self {
        Self { shared: dirs, ..self }
    }

    /// `dirs` in their order, then the person's own `decoders/`: for a live stream, whose recording isn't there yet.
    pub fn in_dirs(dirs: Vec<PathBuf>, cache_root: &Path) -> Self {
        let own = cache_root.join("decoders");
        let mut out: Vec<Place> = Vec::new();
        for dir in dirs {
            if dir != own && !out.iter().any(|p| p.dir == dir) {
                out.push(Place { dir, own: false });
            }
        }
        out.push(Place { dir: own, own: true });
        Self { files: out, ..Self::default() }
    }

    /// The file at `path`, as `place` allows it, read the first time it is asked for.
    fn read(&self, place: &Place, path: PathBuf) -> Result<Companion, String> {
        let mut reads = self.reads.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, c)) = reads.iter().find(|(p, c)| p == place && c.path == path) {
            return Ok(c.clone());
        }
        let c = read(place, path, MAX_BYTES)?;
        reads.push((place.clone(), c.clone()));
        Ok(c)
    }

    fn listed(&self) -> String {
        let names: Vec<String> = self.files.iter().map(|p| p.dir.display().to_string()).collect();
        match names.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
            _ => names.concat(),
        }
    }
}

fn parent(p: &Path) -> PathBuf {
    match p.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_owned(),
        _ => PathBuf::from("."),
    }
}

/// The file `name` stands for in the first of `places` that has one, the person's own folder left out or alone.
fn find(name: &str, places: &Places, own: bool, recording: Option<&Path>) -> Result<Option<Companion>, String> {
    companion_name_ok(name)?;
    for place in places.files.iter().filter(|p| p.own == own) {
        let Some(path) = pick(name, &place.dir, recording)? else { continue };
        return places.read(place, path).map(Some);
    }
    Ok(None)
}

/// The file `name` stands for in `dir` alone, a folder of the app's own (a live session's).
pub fn in_folder(name: &str, dir: &Path) -> Result<Option<Companion>, String> {
    find(name, &Places { files: vec![Place { dir: dir.to_owned(), own: true }], ..Places::default() }, true, None)
}

/// The file `need` asks for (`chosen`: the one the person picked for it). One it can't do without and that is nowhere is
/// an error that says where it was looked for.
fn get(
    need: &Need,
    chosen: Option<&Path>,
    places: &Places,
    recording: Option<&Path>,
) -> Result<Option<Companion>, String> {
    let named = !need.name.is_empty();
    if named && let Some(c) = find(&need.name, places, false, recording)? {
        return Ok(Some(c));
    }
    if let Some(p) = chosen {
        // the person's own pick: read wherever it is
        return places
            .read(&Place { dir: parent(p), own: true }, p.to_owned())
            .map(Some)
            .map_err(|e| format!("{e} (chosen in Settings › Plugins)"));
    }
    if named && let Some(c) = find(&need.name, places, true, recording)? {
        return Ok(Some(c));
    }
    match (need.required, named) {
        (false, _) => Ok(None),
        (true, true) => {
            Err(format!("it needs the companion file \"{}\", which isn't in {}", need.name, places.listed()))
        }
        (true, false) => Err(format!("it needs a file you choose in Settings › Plugins: {}", need.label)),
    }
}

/// The one file in `dir` that `name` stands for.
fn pick(name: &str, dir: &Path, recording: Option<&Path>) -> Result<Option<PathBuf>, String> {
    if !name.contains('*') {
        let p = dir.join(name);
        return Ok((p.symlink_metadata().is_ok() && Some(p.as_path()) != recording).then_some(p));
    }
    let not = recording.and_then(Path::file_name).filter(|_| recording.is_some_and(|r| parent(r) == dir));
    let mut hits: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        // hidden files are never what a pattern means (macOS leaves `._telemetry.def` beside a file on a USB stick)
        .filter(|e| Some(e.file_name().as_os_str()) != not && !e.file_name().to_string_lossy().starts_with('.'))
        .filter(|e| name_matches(name, &e.file_name().to_string_lossy()) && !e.path().is_dir())
        .map(|e| e.path())
        .collect();
    hits.sort();
    if hits.len() > 1 {
        let names: Vec<String> =
            hits.iter().take(4).map(|p| p.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect();
        return Err(format!(
            "{} files in {} match the companion file \"{name}\" ({}{}): keep the one that describes this data",
            hits.len(),
            dir.display(),
            names.join(", "),
            if hits.len() > 4 { ", …" } else { "" }
        ));
    }
    Ok(hits.pop())
}

fn read(place: &Place, path: PathBuf, most: u64) -> Result<Companion, String> {
    use std::io::Read;
    let fail = |e: std::io::Error| format!("the companion file {}: {e}", path.display());
    let meta = std::fs::metadata(&path).map_err(fail)?;
    // a pipe or a device would block, or never end
    if !meta.is_file() {
        return Err(format!("the companion file {} isn't a plain file", path.display()));
    }
    let too_big = |n: u64| {
        format!("the companion file {} is {}: at most {} MB is read", path.display(), size(n as usize), most >> 20)
    };
    if meta.len() > most {
        return Err(too_big(meta.len()));
    }
    if !place.own {
        let (real, dir) = (path.canonicalize().map_err(fail)?, place.dir.canonicalize().map_err(fail)?);
        if !real.starts_with(&dir) {
            return Err(format!(
                "the companion file {} is a link out of its folder, which isn't followed: copy the file there",
                path.display()
            ));
        }
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    std::fs::File::open(&path).map_err(fail)?.take(most + 1).read_to_end(&mut bytes).map_err(fail)?;
    if bytes.len() as u64 > most {
        return Err(too_big(bytes.len() as u64));
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    Ok(Companion::new(name, path, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn places(dir: &Path) -> Places {
        Places::of(&dir.join("data/run.bin"), None, &dir.join("cache"))
    }

    fn seek(name: &str, places: &Places, recording: Option<&Path>) -> Result<Option<Companion>, String> {
        get(&Need { id: "x".into(), name: name.into(), label: "X".into(), required: false }, None, places, recording)
    }

    fn put(p: PathBuf, text: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    #[test]
    fn a_file_is_read_once_for_one_open_and_never_past_its_places_rules() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        put(d.join("data/t.def"), "one");
        let open = places(d);
        let first = seek("t.def", &open, None).unwrap().unwrap();
        put(d.join("data/t.def"), "two");
        let again = seek("*.def", &open.clone(), None).unwrap().unwrap();
        assert!(Arc::ptr_eq(&first.bytes, &again.bytes), "one copy, whoever asks");
        assert_eq!(seek("t.def", &places(d), None).unwrap().unwrap().bytes(), b"two", "the next open reads it again");
        // a link out of the folder that the person chose themselves was read: the folder still can't use it
        #[cfg(unix)]
        {
            put(d.join("else/secret.def"), "s");
            std::os::unix::fs::symlink(d.join("else/secret.def"), d.join("data/link.def")).unwrap();
            let need = Need { id: "x".into(), name: String::new(), label: "X".into(), required: true };
            assert!(get(&need, Some(&d.join("data/link.def")), &open, None).unwrap().is_some());
            assert!(seek("link.def", &open, None).unwrap_err().contains("a link out of its folder"));
        }
    }

    #[test]
    fn it_is_looked_for_beside_the_recording_then_the_descriptor_the_shared_folder_and_your_own() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        put(d.join("data/run.bin"), "x");
        fs::create_dir_all(d.join("data/.tlmbench/decoders")).unwrap();
        let all = Places::of(&d.join("data/run.bin"), Some(&d.join("layouts/bench.toml")), &d.join("cache"));
        assert!(seek("t.def", &all, None).unwrap().is_none());
        let must = Need { id: "x".into(), name: "t.def".into(), label: "X".into(), required: true };
        let e = get(&must, None, &all, None).unwrap_err();
        for place in ["data", "layouts", "decoders", "cache"] {
            assert!(e.contains(place), "{place}: {e}");
        }
        // the last place first, each one before it then wins
        for (at, text) in [
            ("cache/decoders/t.def", "own"),
            ("data/.tlmbench/decoders/t.def", "shared"),
            ("layouts/t.def", "layout"),
            ("data/t.def", "beside"),
        ] {
            put(d.join(at), text);
            let c = seek("t.def", &all, None).unwrap().unwrap();
            assert_eq!((c.bytes(), c.name()), (text.as_bytes(), "t.def"));
            assert_eq!(c.path(), d.join(at));
        }
    }

    #[test]
    fn its_key_is_its_name_and_content() {
        let t = tempfile::tempdir().unwrap();
        let get = |text: &str| {
            put(t.path().join("data/t.def"), text);
            seek("t.def", &places(t.path()), None).unwrap().unwrap()
        };
        let key = |c: &Companion| Lent { files: vec![("x".into(), c.clone())], ..Default::default() }.key();
        let (a, b, again) = (get("one"), get("two"), get("one"));
        assert_ne!(key(&a), key(&b));
        assert_eq!(key(&a), key(&again), "written again with the same text: the same");
        assert!(a.same_as(&again) && !a.same_as(&b));
        assert_ne!(a.note(), b.note());
        assert!(a.note().starts_with("Read with t.def (3 bytes, content "), "{}", a.note());
        assert_eq!((a.read(1, 9), a.read(3, 1), a.read(u64::MAX, 1)), (&b"ne"[..], &b""[..], &b""[..]));
    }

    #[test]
    fn a_pattern_names_the_one_file_that_matches() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        put(d.join("data/run.bin"), "x");
        put(d.join("data/._v3.def"), "a mac's shadow file");
        put(d.join("data/v3.def"), "three");
        assert_eq!(seek("*.def", &places(d), None).unwrap().unwrap().bytes(), b"three");
        put(d.join("data/v4.def"), "four");
        let e = seek("*.def", &places(d), None).unwrap_err();
        assert!(e.contains("2 files") && e.contains("v3.def, v4.def"), "{e}");
        // the recording isn't its own description
        assert!(seek("*.bin", &places(d), Some(&d.join("data/run.bin"))).unwrap().is_none());
        assert!(seek("run.bin", &places(d), Some(&d.join("data/run.bin"))).unwrap().is_none());
    }

    #[test]
    fn names_that_reach_elsewhere_and_files_that_arent_plain_are_refused() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        put(d.join("secret.txt"), "secret");
        fs::create_dir_all(d.join("data/folder.def")).unwrap();
        for name in ["../secret.txt", "/etc/passwd", "a/b.def", "a\\b.def", "C:x.def", "..", ".env", "a\nb"] {
            assert!(seek(name, &places(d), None).is_err(), "{name:?}");
        }
        assert!(seek("folder.def", &places(d), None).unwrap_err().contains("isn't a plain file"));
        let big = fs::File::create(d.join("data/big.def")).unwrap();
        big.set_len(MAX_BYTES + 1).unwrap();
        assert!(seek("big.def", &places(d), None).unwrap_err().contains("at most 64 MB"));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_a_shared_folder_isnt_followed_and_one_in_your_own_is() {
        use std::os::unix::fs::symlink;
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        put(d.join("elsewhere/t.def"), "outside");
        put(d.join("data/real.def"), "inside");
        symlink(d.join("elsewhere/t.def"), d.join("data/t.def")).unwrap();
        assert!(seek("t.def", &places(d), None).unwrap_err().contains("link out of its folder"));
        symlink("real.def", d.join("data/in.def")).unwrap();
        assert_eq!(seek("in.def", &places(d), None).unwrap().unwrap().bytes(), b"inside");
        // one copy for every folder: a link in your own decoders folder
        fs::create_dir_all(d.join("cache/decoders")).unwrap();
        symlink(d.join("elsewhere/t.def"), d.join("cache/decoders/mine.def")).unwrap();
        assert_eq!(seek("mine.def", &places(d), None).unwrap().unwrap().bytes(), b"outside");
        // a link to nothing says so
        symlink("gone.def", d.join("data/dead.def")).unwrap();
        assert!(seek("dead.def", &places(d), None).unwrap_err().contains("dead.def"));
    }

    fn asks() -> Needs {
        let field = |key: &str, kind, default: &str| Field {
            key: key.into(),
            label: key.into(),
            help: None,
            kind,
            default: default.into(),
            personal: key == "account",
        };
        Needs {
            files: vec![
                Need { id: "companion".into(), name: "*.def".into(), label: "Definition".into(), required: true },
                Need { id: "table".into(), name: String::new(), label: "Calibration table".into(), required: false },
            ],
            settings: vec![
                field("scale", FieldKind::Number, "1"),
                field("raw", FieldKind::Toggle, "false"),
                field("mode", FieldKind::Choice(vec!["a".into(), "b".into()]), "a"),
            ],
        }
    }

    #[test]
    fn a_plugin_is_lent_the_files_and_settings_it_asks_for() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        put(d.join("chosen/mine.def"), "chosen");
        put(d.join("chosen/cal.bin"), "table");
        let mut choice = Choice::default();
        let e = lend("p", &asks(), &choice, None, &places(d), None).unwrap_err();
        assert!(e.contains("\"*.def\""), "{e}");
        choice.files.insert("companion".into(), d.join("chosen/mine.def"));
        let first = lend("p", &asks(), &choice, None, &places(d), None).unwrap();
        assert_eq!(first.file("companion").unwrap().bytes(), b"chosen");
        assert!(first.file("table").is_none(), "only ever the chosen file, and none is");
        assert_eq!((first.setting("scale"), first.setting("nope")), (Some("1"), None));
        // each choice is its own key
        choice.files.insert("table".into(), d.join("chosen/cal.bin"));
        let second = lend("p", &asks(), &choice, None, &places(d), None).unwrap();
        assert_eq!(second.file("table").unwrap().bytes(), b"table");
        choice.settings.insert("scale".into(), "2.5".into());
        let third = lend("p", &asks(), &choice, None, &places(d), None).unwrap();
        assert_eq!(third.setting("scale"), Some("2.5"));
        assert!(first.key() != second.key() && second.key() != third.key());
        // the data's own file comes before the chosen one, and the one a descriptor names stands for it
        put(d.join("data/v3.def"), "the folder's");
        put(d.join("data/other.txt"), "the descriptor's");
        let own = lend("p", &asks(), &choice, None, &places(d), None).unwrap();
        assert_eq!(own.file("companion").unwrap().bytes(), b"the folder's");
        let named = lend("p", &asks(), &choice, Some("other.txt"), &places(d), None).unwrap();
        assert_eq!(named.file("companion").unwrap().bytes(), b"the descriptor's");
        let any = lend("p", &NOTHING, &UNCHOSEN, Some("other.txt"), &places(d), None).unwrap();
        assert_eq!(any.file("companion").unwrap().name(), "other.txt");
        assert_eq!(lend("p", &NOTHING, &UNCHOSEN, None, &places(d), None).unwrap().key(), "");
        // a value that no longer fits, and a chosen file that went, say so
        choice.settings.insert("mode".into(), "z".into());
        let e = lend("p", &asks(), &choice, None, &places(d), None).unwrap_err();
        assert!(e.contains("\"z\" is not one of a, b"), "{e}");
        choice.settings.clear();
        choice.files.insert("table".into(), d.join("gone.bin"));
        let e = lend("p", &asks(), &choice, None, &places(d), None).unwrap_err();
        assert!(e.contains("gone.bin") && e.contains("chosen in Settings"), "{e}");
        // one only ever chosen, needed and not chosen: what Settings calls it, not where it was looked for
        let mut needs = asks();
        needs.files[1].required = true;
        let e = lend("p", &needs, &UNCHOSEN, None, &places(d), None).unwrap_err();
        assert_eq!(e, format!("it needs a file you choose in Settings › Plugins: {}", needs.files[1].label));
        // nowhere but your own folder to look: that one place is named
        let own = Places::in_dirs(Vec::new(), &d.join("cache"));
        let e = lend("p", &NOTHING, &UNCHOSEN, Some("t.def"), &own, None).unwrap_err();
        assert!(e.ends_with(&format!("isn't in {}", d.join("cache").join("decoders").display())), "{e}");
    }

    /// A folder's shared settings: they win over yours, are in the key by value alone, and are noted; a personal one, one
    /// the plugin hasn't, and other plugins' are never used; you can set the folder's aside; what doesn't fit is an error.
    #[test]
    fn a_folder_shares_a_plugins_settings_by_value() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        put(d.join("data/v3.def"), "x");
        put(d.join("data/run.bin"), "x");
        let tlm = d.join("data/.tlmbench");
        let file = |name: &str, text: &str| put(tlm.join("plugin-settings").join(name), text);
        let mut needs = asks();
        needs.settings.push(Field { key: "account".into(), personal: true, ..needs.settings[0].clone() });
        needs.settings.last_mut().unwrap().kind = FieldKind::Text;
        let mut choice = Choice::default();
        choice.settings.insert("scale".into(), "2.5".into());
        choice.settings.insert("account".into(), "me".into());
        // the folder's places as each open finds them
        let open = |choice: &Choice| lend("p", &needs, choice, None, &places(d), None);
        let own = open(&choice).unwrap();
        assert_eq!((own.setting("scale"), own.shared().len()), (Some("2.5"), 0));

        file("p.toml", "schema = 1\nplugin = \"p\"\n[settings]\nscale = 4\naccount = \"theirs\"\ngian = 1\n");
        file("other.toml", "schema = 1\nplugin = \"q\"\n[settings]\nscale = 9\n");
        file("broken.toml", "schema =");
        file(".p.toml", "schema =");
        let theirs = open(&choice).unwrap();
        assert_eq!((theirs.setting("scale"), theirs.setting("account")), (Some("4"), Some("me")));
        assert_ne!(theirs.key(), own.key());
        let notes = theirs.notes();
        assert!(notes[1].ends_with("from the folder's .tlmbench/: scale \"4\""), "{notes:?}");
        let said = |what: &str| notes.iter().any(|n| n.contains(what));
        assert!(
            said("which is each person's own: not used") && said("\"gian\"") && said("no such setting"),
            "{notes:?}"
        );
        assert!(!notes.iter().any(|n| n.contains("theirs")), "a personal value isn't repeated: {notes:?}");
        // the same value set by the person is the same decode
        choice.settings.insert("scale".into(), "4".into());
        choice.mine = vec![tlm.join(".")];
        let mine = open(&choice).unwrap();
        assert_eq!((mine.shared().len(), mine.key()), (0, theirs.key()));
        choice.mine = vec![d.join("elsewhere")];
        assert_eq!(open(&choice).unwrap().shared().len(), 1);

        // a value that doesn't fit, a second file for the plugin, and its own file not reading say so
        file("p.toml", "schema = 1\nplugin = \"p\"\nsettings = { scale = \"loud\" }\n");
        let e = open(&choice).unwrap_err();
        assert!(e.contains("\"loud\" is not a number (shared in ") && e.contains("plugin-settings"), "{e}");
        file("q.toml", "schema = 1\nplugin = \"p\"\n");
        assert!(open(&choice).unwrap_err().contains("is for the plugin \"p\" too: keep one"));
        file("p.toml", "schema = 9\nplugin = \"p\"\n");
        assert!(open(&choice).unwrap_err().contains("schema 9 isn't supported"));
        // a plugin with no settings doesn't read them
        assert!(lend("p", &NOTHING, &choice, None, &places(d), None).is_ok());
    }

    #[test]
    fn needs_that_settings_cant_show_are_refused() {
        asks().check().unwrap();
        let bad = |f: &dyn Fn(&mut Needs)| {
            let mut n = asks();
            f(&mut n);
            n.check().unwrap_err()
        };
        assert!(bad(&|n| n.files[1].id = "companion".into()).contains("id of its own"));
        assert!(bad(&|n| n.files[0].name = "../x".into()).contains("plain file name"));
        assert!(bad(&|n| n.settings[1].key = "scale".into()).contains("key of its own"));
        assert!(bad(&|n| n.settings[0].label = " ".into()).contains("a label"));
        assert!(bad(&|n| n.settings[0].default = "x".into()).contains("not a number"));
        assert!(bad(&|n| n.settings[1].default = "yes".into()).contains("not true or false"));
        assert!(bad(&|n| n.settings = vec![n.settings[0].clone(); 65]).contains("more than 64"));
        let long = "é".repeat(MAX_TEXT / 2);
        assert!(FieldKind::Text.check(&long).is_ok());
        let e = FieldKind::Text.check(&(long + "x")).unwrap_err();
        assert!(e.ends_with("is longer than 4096 bytes") && e.chars().count() < 80, "{e}");
    }
}
