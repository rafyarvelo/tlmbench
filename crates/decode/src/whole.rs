//! Writes a file whole or not at all: a disk that fills up halfway leaves the file that was there, not half of a new one.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

/// `fs::write`, through a temporary file beside `path` that takes its place once it is complete. When that fails, the
/// file that was there is as it was and the temporary one is gone. A link keeps pointing at the file it names, a file
/// that may not be written is refused as before, and the new one keeps the old one's permissions.
///
/// It is written in place, as `fs::write` does, where that can't be done: no file can be made beside it (a folder that is
/// read-only, or a system that lets the app at the chosen file alone), the new one can't have the old one's permissions,
/// or it can't take its place (another person's file in a shared folder, which one may change but not replace); and for
/// what isn't a regular file (`/dev/stdout`) or a link to a file that isn't there yet. On Windows a new file is written in
/// place too: a network drive may give the right to add files and none to delete, and would keep the temporary ones.
pub fn write(path: &Path, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    let bytes = bytes.as_ref();
    let old = match OpenOptions::new().write(true).open(path) {
        Ok(f) => Some(f.metadata()?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    // a file that is there is opened as it is: Linux refuses to "make" another person's in a shared folder
    let in_place = || {
        let mut f = OpenOptions::new().write(true).create(old.is_none()).truncate(true).open(path)?;
        f.write_all(bytes)
    };
    if old.as_ref().map_or_else(|| path.is_symlink(), |m| !m.is_file()) {
        return in_place();
    }
    if cfg!(windows) && old.is_none() {
        return in_place().inspect_err(|_| drop(fs::remove_file(path)));
    }
    let real = if path.is_symlink() { fs::canonicalize(path)? } else { path.to_owned() };
    if !may_be_replaced(&real) {
        return in_place();
    }
    let tmp = real.with_file_name(format!(".tlmbench.tmp-{}", crate::cache::unique_suffix()));
    if let Err(e) = OpenOptions::new().write(true).create_new(true).open(&tmp) {
        let full = matches!(e.kind(), io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded);
        return if full { Err(e) } else { in_place() };
    }
    // the permissions first: what is in a private file is never in one that others can read
    let ready = old.as_ref().map_or(Ok(()), |m| fs::set_permissions(&tmp, m.permissions()));
    if ready.is_ok()
        && let Err(e) = fs::write(&tmp, bytes)
    {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if ready.and_then(|()| fs::rename(&tmp, &real)).is_err() {
        let _ = fs::remove_file(&tmp);
        return in_place();
    }
    Ok(())
}

/// Whether another file may take the place of the one at `path`, which Windows asks the right to delete for. Asked first, as
/// where that is missing the temporary file couldn't be deleted either.
fn may_be_replaced(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const DELETE: u32 = 0x0001_0000;
        OpenOptions::new().access_mode(DELETE).open(path).is_ok()
    }
    #[cfg(not(windows))]
    {
        // no way to ask: taking its place says so
        let _ = path;
        true
    }
}
