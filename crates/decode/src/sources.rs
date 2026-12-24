//! Where an HDF5 file's arrays come from when they aren't in the file itself. A *virtual* array takes its values from
//! arrays in other files, and the library fills in zeros, without a word, for a source it can't open: so each source is
//! tried here first, as the library would try it, and an array with one missing is never read. The reader process opens
//! only files in the recording's folder ([`crate::confine`]), which makes a source elsewhere one of those.

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::io;
use std::path::{Path, PathBuf};

use hdf5::dataset::Layout;
use hdf5::sync::sync;
use hdf5_sys::h5l::{H5Lget_val, H5Lunpack_elink_val};
use hdf5_sys::h5p::{H5P_DEFAULT, H5Pget_virtual_count, H5Pget_virtual_dsetname, H5Pget_virtual_filename};

/// The sources asked about so far, by the folder of the file that names them, their file and their array: why each
/// can't be read, or nothing when it can.
#[derive(Debug, Default)]
pub(crate) struct Sources {
    asked: HashMap<(PathBuf, String, String), Option<String>>,
}

impl Sources {
    /// Why `ds` can't be read whole, for the person to read after its name: a file its values are in is missing, or
    /// can't be opened, or hasn't got them. None: its values are its own, or every source is there.
    pub(crate) fn missing(&mut self, ds: &hdf5::Dataset) -> Option<String> {
        let plan = ds.dcpl().ok()?;
        if plan.layout() != Layout::Virtual {
            return None;
        }
        let main = PathBuf::from(ds.filename());
        mapped(&plan).into_iter().find_map(|(file, array)| {
            let key = (main.parent().map(Path::to_owned).unwrap_or_default(), file, array);
            if let Some(known) = self.asked.get(&key) {
                return known.clone();
            }
            // until it is known: what is met again on the way is an array whose values are its own, in a circle
            self.asked.insert(key.clone(), Some("takes its values from itself, through other files".into()));
            let (_, file, array) = &key;
            let why = if file == "." {
                self.within(ds.file().ok()?, "this file", array)
            } else {
                match open(&main, file, "HDF5_VDS_PREFIX") {
                    Ok(f) => self.within(f, file, array),
                    Err(why) => Some(format!("takes its values from {file}, which {why}")),
                }
            };
            self.asked.insert(key, why.clone());
            why
        })
    }

    /// The same of `array` in the source `f`: it has to be there, and its own sources too.
    fn within(&mut self, f: hdf5::File, name: &str, array: &str) -> Option<String> {
        match f.dataset(array) {
            Ok(ds) => self.missing(&ds),
            Err(_) => Some(format!("takes its values from {array} in {name}, which isn't there")),
        }
    }
}

/// The file and the array of each source of a virtual array, a numbered one (`run-%b.h5`) as its first.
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
    first_numbered(&String::from_utf8_lossy(&b))
}

/// A source's name with its block number, which starts at 0, written in: `%b` stands for it and `%%` for a `%`.
fn first_numbered(name: &str) -> String {
    let parts: Vec<String> = name.split("%%").map(|p| p.replace("%b", "0")).collect();
    parts.join("%")
}

/// Opens the file `name` that a file at `main` refers to, looking where the library does (`H5F_prefix_open_file`): an
/// absolute name as it is, then its last part; in the folders that the environment's `prefix` names (`${ORIGIN}` at its
/// start is `main`'s), beside `main`, from the current folder, and beside the file `main` is a link to.
fn open(main: &Path, name: &str, prefix: &str) -> Result<hdf5::File, String> {
    let given = Path::new(name);
    let rest = if given.is_absolute() { Path::new(given.file_name().unwrap_or_default()) } else { given };
    let origin = main.parent().unwrap_or(Path::new("")).to_string_lossy();
    let prefixes = std::env::var(prefix).unwrap_or_default().replacen("${ORIGIN}", &origin, 1);
    let mut places: Vec<PathBuf> = given.is_absolute().then(|| given.to_owned()).into_iter().collect();
    places.extend(std::env::split_paths(&prefixes).filter(|p| !p.as_os_str().is_empty()).map(|p| p.join(rest)));
    places.extend(main.parent().map(|p| p.join(rest)));
    places.push(rest.to_owned());
    places.extend(main.canonicalize().ok().and_then(|p| Some(p.parent()?.join(rest))));
    if let Some(f) = places.iter().find_map(|p| hdf5::File::open(p).ok()) {
        return Ok(f);
    }
    let Some(there) = places.iter().find(|p| p.exists()) else { return Err("isn't there".into()) };
    let inside = || Some(there.canonicalize().ok()?.starts_with(main.canonicalize().ok()?.parent()?));
    Err(match std::fs::File::open(there) {
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied && inside() == Some(false) => {
            "is outside this file's folder, where TelemetryBench doesn't read"
        }
        Err(_) => "can't be opened",
        Ok(_) => "isn't an HDF5 file that can be read",
    }
    .into())
}

/// The file that the link `name` in `g` leads to and why it can't be followed, when it is a link to another file.
pub(crate) fn dead_link(g: &hdf5::Group, name: &str) -> Option<String> {
    if g.link_info(name).ok()?.link_type != hdf5::LinkType::External {
        return None;
    }
    let link = CString::new(name).ok()?;
    let mut value = vec![0u8; 64 << 10];
    let (file, object) = sync(|| {
        let (mut file, mut object) = (std::ptr::null(), std::ptr::null());
        // SAFETY: `g` is open and `value` writable for its length; a link's value is at most 64 KB. The two strings are
        // inside `value`, NUL-terminated, once the second call says that it took the value apart.
        unsafe {
            let buf = value.as_mut_ptr().cast::<c_void>();
            let ok = H5Lget_val(g.id(), link.as_ptr(), buf, value.len(), H5P_DEFAULT) >= 0
                && H5Lunpack_elink_val(buf, value.len(), std::ptr::null_mut(), &mut file, &mut object) >= 0;
            ok.then(|| [file, object].map(|s| CStr::from_ptr(s).to_string_lossy().into_owned()))
        }
        .map(|[f, o]| (f, o))
    })?;
    Some(match open(Path::new(&g.filename()), &file, "HDF5_EXT_PREFIX") {
        Ok(_) => format!("a link to {object} in {file}, which isn't there"),
        Err(why) => format!("a link to {file}, which {why}"),
    })
}
