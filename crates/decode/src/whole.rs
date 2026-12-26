//! Writes a file whole or not at all: a disk that fills up halfway leaves the file that was there, not half of a new one.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::Path;

/// `fs::write`, through a temporary file beside `path` that takes its place once it is complete. When that fails, the
/// file that was there is as it was and the temporary one is gone. A link keeps pointing at the file it names, a file
/// that may not be written is refused as before, and the new one keeps the old one's permissions.
///
/// Where no file can be made beside it (a folder that is read-only, with a file that isn't) and for what isn't a
/// regular file (`/dev/stdout`), it is written in place.
pub fn write(path: &Path, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    let bytes = bytes.as_ref();
    let old = match OpenOptions::new().write(true).open(path) {
        Ok(f) => Some(f.metadata()?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    if old.as_ref().is_some_and(|m| !m.is_file()) {
        return fs::write(path, bytes);
    }
    let real = if old.is_some() { fs::canonicalize(path)? } else { path.to_owned() };
    let tmp = real.with_file_name(format!(".tlmbench.tmp-{}", crate::cache::unique_suffix()));
    if let Err(e) = OpenOptions::new().write(true).create_new(true).open(&tmp) {
        return if old.is_some() { fs::write(path, bytes) } else { Err(e) };
    }
    let done = fs::write(&tmp, bytes)
        .and_then(|()| old.map_or(Ok(()), |m| fs::set_permissions(&tmp, m.permissions())))
        .and_then(|()| fs::rename(&tmp, &real));
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}
