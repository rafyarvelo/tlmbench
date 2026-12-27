//! Writing a file whole, where a new file can't take the old one's place: a shared folder whose files a person may change
//! but not replace, and what else is written in place. (A disk that fills up: `full_disk.rs`.)

use std::fs;

use tlmbench_decode::whole;

#[cfg(target_os = "linux")]
mod disk;

/// The names in `dir`.
fn names(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    v.sort();
    v
}

#[cfg(target_os = "linux")]
#[test]
fn another_persons_file_in_a_shared_folder_is_written_over() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, chown};
    // the CI machine's user is root, who may replace anyone's files unless it gives up the right to
    let without_it = |program: &str| {
        let mut c = std::process::Command::new("setpriv");
        c.args(["--bounding-set=-fowner,-dac_override", program]);
        c
    };
    if !disk::alone("another_persons_file_in_a_shared_folder_is_written_over", without_it) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("shared");
    let file = folder.join("layout.json");
    fs::create_dir(&folder).unwrap();
    fs::write(&file, "theirs, and longer than the new one").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o666)).unwrap();
    // everybody may add files, and only a file's owner may replace or delete it
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o1777)).unwrap();
    chown(&file, Some(1), None).unwrap();
    chown(&folder, Some(2), None).unwrap();
    assert!(fs::remove_file(&file).is_err());

    whole::write(&file, "mine").unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "mine");
    assert_eq!(file.metadata().unwrap().uid(), 1, "still their file");
    assert_eq!(names(&folder), ["layout.json"], "no temporary file is left");
    whole::write(&folder.join("new.json"), "mine too").unwrap();
    assert_eq!(names(&folder), ["layout.json", "new.json"]);

    // the folder can be deleted again
    chown(&folder, Some(0), None).unwrap();
}

/// The same on Windows, as a network drive can be set up: the right to add and to write, and none to delete, for what is
/// made there too.
#[cfg(windows)]
#[test]
fn a_file_that_may_be_changed_but_not_deleted_is_written_over() {
    // an administrator's right to restore files deletes any, and the shell that starts CI's tests turns it on
    without_privileges();
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("shared");
    let file = folder.join("layout.json");
    fs::create_dir(&folder).unwrap();
    fs::write(&file, "theirs, and longer than the new one").unwrap();
    let icacls = |what: &std::path::Path, args: [&str; 2]| {
        let o = std::process::Command::new("icacls").arg(what).args(args).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
    };
    icacls(&folder, ["/deny", "*S-1-1-0:(OI)(DE,DC)"]);
    icacls(&file, ["/deny", "*S-1-1-0:(DE)"]);
    assert!(fs::remove_file(&file).is_err());

    let new = folder.join("new.json");
    let done = [whole::write(&file, "mine"), whole::write(&new, "one"), whole::write(&new, "two")];
    let text = [&file, &new].map(|f| fs::read_to_string(f).unwrap_or_default());
    let left = names(&folder);
    // the folder can be deleted again
    icacls(&folder, ["/remove:d", "*S-1-1-0"]);
    icacls(&file, ["/remove:d", "*S-1-1-0"]);
    assert!(done.iter().all(|d| d.is_ok()), "{done:?}");
    assert_eq!(text, ["mine", "two"]);
    assert_eq!(left, ["layout.json", "new.json"], "no temporary file is left");
}

#[cfg(windows)]
fn without_privileges() {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::{AdjustTokenPrivileges, TOKEN_ADJUST_PRIVILEGES};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let mut token = std::ptr::null_mut();
    // SAFETY: `token` is writable, holds this process's token after the first call, and is closed once. The second call
    // only turns privileges off, so it takes no list of them and gives none back.
    unsafe {
        assert_ne!(OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut token), 0);
        let off = AdjustTokenPrivileges(token, 1, std::ptr::null(), 0, std::ptr::null_mut(), std::ptr::null_mut());
        CloseHandle(token);
        assert_ne!(off, 0);
    }
}

#[cfg(unix)]
#[test]
fn a_link_to_a_file_that_is_not_there_yet_makes_it() {
    let dir = tempfile::tempdir().unwrap();
    let link = dir.path().join("link.txt");
    std::os::unix::fs::symlink("file.txt", &link).unwrap();
    whole::write(&link, "one").unwrap();
    whole::write(&link, "two").unwrap();
    assert!(link.is_symlink());
    assert_eq!(fs::read_to_string(dir.path().join("file.txt")).unwrap(), "two");
    assert_eq!(names(dir.path()), ["file.txt", "link.txt"]);
}
