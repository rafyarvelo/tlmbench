//! Where an HDF5 file's arrays come from when they aren't in the file itself. A *virtual* array takes its values from
//! arrays in other files, and the library fills in zeros, without a word, for a source it can't open: so each source is
//! tried here first, as the library would try it, and an array with one missing is never read. The reader process opens
//! only files in the recording's folder ([`crate::confine`]), which makes a source elsewhere one of those.
//!
//! The library looks for a file in several places and takes the first that it can open. Confined, it would pass by the
//! right file and take another of the same name beside the recording. So here a file that is there but can't be opened
//! ends the search, for a virtual array as for a link: only a place with nothing in it leads to the next.

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::io;
use std::path::{Path, PathBuf};

use hdf5::LinkType;
use hdf5::dataset::Layout;
use hdf5::sync::sync;
use hdf5_sys::h5l::{H5Lget_val, H5Lunpack_elink_val};
use hdf5_sys::h5p::{H5P_DEFAULT, H5Pget_virtual_count, H5Pget_virtual_dsetname, H5Pget_virtual_filename};

use crate::cache::{Outside, whole};

/// The most numbered sources looked at when the array's own size is unknown.
const MOST_NUMBERED: usize = 1_000_000;

/// Why something in a file can't be had.
#[derive(Clone, Debug)]
pub(crate) enum Lost {
    /// There is nothing by that name.
    Gone,
    /// It is known of, but out of reach: why, to be read after its name.
    Because(String),
}

impl Lost {
    /// In words, after `name`.
    fn after(self, name: &str) -> String {
        match self {
            Self::Gone => format!("{name}, which isn't there"),
            Self::Because(why) => format!("{name}, {why}"),
        }
    }
}

/// The sources asked about so far, by the folder of the file that names them, their file and their array: why each
/// can't be read, or nothing when it can.
#[derive(Debug)]
pub(crate) struct Sources {
    asked: HashMap<(PathBuf, String, String), Option<Problem>>,
    /// Every place looked in for another file, and what was there: the cache entry is good while that stays so.
    pub(crate) outside: Outside,
}

/// Why an array hasn't got its values. `gone`: only because the source it names isn't there.
#[derive(Clone, Debug)]
struct Problem {
    why: String,
    gone: bool,
}

impl Sources {
    /// For the recording at `path`.
    pub(crate) fn of(path: &Path) -> Self {
        Self { asked: HashMap::new(), outside: Outside::of(path) }
    }

    /// Why `ds` can't be read whole, for the person to read after its name: a file its values are in is missing, or
    /// can't be opened, or hasn't got them. None: its values are its own, or every source is there.
    pub(crate) fn missing(&mut self, ds: &hdf5::Dataset) -> Option<String> {
        let plan = ds.dcpl().ok()?;
        if plan.layout() != Layout::Virtual {
            return self.cut_short(ds, &plan);
        }
        mapped(&plan).iter().find_map(|(file, array)| {
            // numbered files or arrays (`run-%b.h5`): the first has to be there, and the array ends before the first
            // number that isn't. One that is there and can't be read would end it too, too soon
            let is_numbered = |name: &str| numbered(name, 0) != numbered(name, 1);
            // (no more of them than there are values, when the library can tell how many: not when it can't open one)
            let values = || ds.space().map_or(MOST_NUMBERED, |s| s.size());
            let most = if is_numbered(file) || is_numbered(array) { values() } else { 0 };
            for n in 0..=most {
                match self.source(ds, numbered(file, n), numbered(array, n)) {
                    None => {}
                    Some(p) if n > 0 && p.gone => break,
                    Some(p) => return Some(p.why),
                }
            }
            None
        })
    }

    /// What keeps `ds` from the values of `array` in `file`, one of its sources.
    fn source(&mut self, ds: &hdf5::Dataset, file: String, array: String) -> Option<Problem> {
        let main = PathBuf::from(ds.filename());
        let key = (main.parent().map(Path::to_owned).unwrap_or_default(), file, array);
        if let Some(known) = self.asked.get(&key) {
            return known.clone();
        }
        let because = |why: String| Problem { why: format!("takes its values from {why}"), gone: false };
        // until it is known: what is met again on the way is an array whose values are its own, in a circle
        self.asked.insert(key.clone(), Some(because("itself, through other files".into())));
        let (_, file, array) = &key;
        let (opened, shown) = if file == "." {
            (ds.file().map_err(|_| Lost::Gone), "this file")
        } else {
            (self.open(&main, file, VIRTUAL), file.as_str())
        };
        let lost = |l: Lost, name: &str| Problem { gone: matches!(l, Lost::Gone), ..because(l.after(name)) };
        let problem = match opened {
            Err(l) => Some(lost(l, shown)),
            // it has to be there, and its own sources too
            Ok(f) => match self.follow(&f, array).map(|(g, name)| g.dataset(&name)) {
                Ok(Ok(source)) => self.missing(&source).map(|why| Problem { why, gone: false }),
                Ok(Err(_)) => Some(lost(Lost::Gone, &format!("{array} in {shown}"))),
                Err(l) => Some(lost(l, &format!("{array} in {shown}"))),
            },
        };
        self.asked.insert(key, problem.clone());
        problem
    }

    /// Why the values of `ds` aren't all there when they are the bytes of plain files (external storage): the library gives
    /// zeros past the end of one. A file that isn't there, or can't be opened, is its error to give.
    fn cut_short(&mut self, ds: &hdf5::Dataset, plan: &hdf5::plist::DatasetCreate) -> Option<String> {
        let mut left = ds.size().saturating_mul(ds.dtype().ok()?.size()) as u64;
        // from the current folder, unless the setting names one
        let folder = BYTES.folder(Path::new(&ds.filename())).unwrap_or_default();
        plan.external().into_iter().find_map(|part| {
            // 0: as many as there are
            let here = if part.size == 0 { left } else { left.min(part.size as u64) };
            left -= here;
            let file = folder.join(&part.name);
            self.outside.look(&file);
            let len = std::fs::metadata(file).ok()?.len();
            let short = len < (part.offset as u64).saturating_add(here) && here > 0;
            short.then(|| format!("takes its values from {}, which is cut short", part.name))
        })
    }

    /// Opens the file `name` that a file at `main` refers to, looking where the library does (`H5F_prefix_open_file`): an
    /// absolute name as it is, then its last part; in the folders that the environment's `prefix` names, beside `main`, from
    /// the current folder, and beside the file `main` is a link to. The first place with a file in it is the one: when that
    /// can't be opened, a later one could be another file of the same name.
    fn open(&mut self, main: &Path, name: &str, prefix: Prefix) -> Result<hdf5::File, Lost> {
        let main = &whole(main).unwrap_or_else(|| main.to_owned());
        let given = Path::new(name);
        let rest = if given.is_absolute() { Path::new(given.file_name().unwrap_or_default()) } else { given };
        let mut places: Vec<PathBuf> = given.is_absolute().then(|| given.to_owned()).into_iter().collect();
        let folders = std::env::var_os(prefix.0).unwrap_or_default();
        places.extend(std::env::split_paths(&folders).filter(|p| !p.as_os_str().is_empty()).map(|p| p.join(rest)));
        if prefix == VIRTUAL {
            places.extend(prefix.folder(main).map(|p| p.join(rest)));
        }
        places.extend(main.parent().map(|p| p.join(rest)));
        // (none when there is no telling which folder that is)
        places.extend(whole(rest));
        places.extend(main.canonicalize().ok().and_then(|p| Some(p.parent()?.join(rest))));
        for place in places {
            self.outside.look(&place);
            if let Ok(f) = hdf5::File::open(&place) {
                return Ok(f);
            }
            if !place.exists() {
                continue;
            }
            let inside = || Some(place.canonicalize().ok()?.starts_with(main.canonicalize().ok()?.parent()?));
            let why = match std::fs::File::open(&place) {
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied && inside() == Some(false) => {
                    "which is outside this file's folder, where TelemetryBench doesn't read"
                }
                Err(_) => "which can't be opened",
                Ok(_) => "which isn't an HDF5 file that can be read",
            };
            return Err(Lost::Because(why.into()));
        }
        Err(Lost::Gone)
    }

    /// Where `path` in `g` leads: the group that holds the array or group itself, and its name there. Each link on the way is
    /// followed here, as the library would, but a link to another file only to the right one (see [`open`]).
    pub(crate) fn follow(&mut self, g: &hdf5::Group, path: &str) -> Result<(hdf5::Group, String), Lost> {
        // as many as the library follows
        self.walk(g.clone(), path, &mut 16)
    }

    fn walk(&mut self, mut at: hdf5::Group, path: &str, left: &mut usize) -> Result<(hdf5::Group, String), Lost> {
        if path.starts_with('/') {
            at = at.file().and_then(|f| f.group("/")).map_err(|_| Lost::Gone)?;
        }
        let mut parts = path.split('/').filter(|p| !p.is_empty() && *p != ".").peekable();
        let mut name = String::from(".");
        while let Some(part) = parts.next() {
            (at, name) = match at.link_info(part).map_err(|_| Lost::Gone)?.link_type {
                LinkType::Hard => (at, part.to_owned()),
                kind => {
                    *left = left.checked_sub(1).ok_or(Lost::Gone)?;
                    match target(&at, part, kind).ok_or(Lost::Gone)? {
                        (None, object) => self.walk(at, &object, left)?,
                        (Some(file), object) => {
                            let f = self
                                .open(Path::new(&at.filename()), &file, LINK)
                                .map_err(|l| Lost::Because(l.after(&format!("a link to {file}"))))?;
                            let root = f.group("/").map_err(|_| Lost::Gone)?;
                            self.walk(root, &object, left)
                                .map_err(|l| Lost::Because(l.after(&format!("a link to {object} in {file}"))))?
                        }
                    }
                }
            };
            if parts.peek().is_some() {
                at = at.group(&name).map_err(|_| Lost::Gone)?;
            }
        }
        Ok((at, name))
    }
}

/// The file and the array of each source of a virtual array, as they are written (see [`numbered`]).
fn mapped(plan: &hdf5::plist::DatasetCreate) -> Vec<(String, String)> {
    sync(|| {
        let id = plan.id();
        let mut n = 0;
        // SAFETY: `id` is a dataset creation list with a virtual layout, `n` is writable, and `text` gives each call a
        // buffer with its size (or none, to learn the size).
        unsafe {
            H5Pget_virtual_count(id, &mut n);
            (0..n)
                .map(|i| {
                    (
                        text(|buf, len| H5Pget_virtual_filename(id, i, buf, len)),
                        text(|buf, len| H5Pget_virtual_dsetname(id, i, buf, len)),
                    )
                })
                .collect()
        }
    })
}

/// A string from a call that writes up to `len` bytes and returns how many there are.
fn text(call: impl Fn(*mut c_char, usize) -> isize) -> String {
    let n = usize::try_from(call(std::ptr::null_mut(), 0)).unwrap_or(0);
    let mut b = vec![0u8; n + 1];
    call(b.as_mut_ptr().cast(), b.len());
    b.truncate(n);
    String::from_utf8_lossy(&b).into_owned()
}

/// A source's name with the block number `n`, from 0, written in: `%b` stands for it and `%%` for a `%`.
fn numbered(name: &str, n: usize) -> String {
    let parts: Vec<String> = name.split("%%").map(|p| p.replace("%b", &n.to_string())).collect();
    parts.join("%")
}

/// The environment's settings for where the library looks: for the files of virtual arrays, of links, and of plain bytes.
#[derive(Clone, Copy, PartialEq)]
struct Prefix(&'static str);
const VIRTUAL: Prefix = Prefix("HDF5_VDS_PREFIX");
const LINK: Prefix = Prefix("HDF5_EXT_PREFIX");
const BYTES: Prefix = Prefix("HDF5_EXTFILE_PREFIX");

impl Prefix {
    /// The setting as one folder, where `${ORIGIN}` at the start is the folder of `main`.
    fn folder(self, main: &Path) -> Option<PathBuf> {
        let set = std::env::var(self.0).ok().filter(|s| !s.is_empty())?;
        Some(match set.strip_prefix("${ORIGIN}") {
            Some(rest) => format!("{}{rest}", main.parent().unwrap_or(Path::new("")).display()).into(),
            None => set.into(),
        })
    }
}

/// What the link `name` in `g` says: the other file, if it leads to one, and the path there.
fn target(g: &hdf5::Group, name: &str, kind: LinkType) -> Option<(Option<String>, String)> {
    let link = CString::new(name).ok()?;
    // a link's value is at most 64 KB; one more byte ends it
    let mut value = vec![0u8; (64 << 10) + 1];
    sync(|| {
        let (mut file, mut object) = (std::ptr::null(), std::ptr::null());
        // SAFETY: `g` is open and `value` writable for the length given, which leaves its last byte 0. The strings read
        // are inside `value` and end in 0: a soft link's is all of it, the other two once the second call says that it
        // took the value apart.
        unsafe {
            let (buf, len) = (value.as_mut_ptr().cast::<c_void>(), value.len() - 1);
            if H5Lget_val(g.id(), link.as_ptr(), buf, len, H5P_DEFAULT) < 0 {
                return None;
            }
            let text = |s: *const c_char| CStr::from_ptr(s).to_string_lossy().into_owned();
            if kind == LinkType::Soft {
                return Some((None, text(buf.cast())));
            }
            let ok = H5Lunpack_elink_val(buf, len, std::ptr::null_mut(), &mut file, &mut object) >= 0;
            ok.then(|| (Some(text(file)), text(object)))
        }
    })
}
