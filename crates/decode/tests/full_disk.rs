//! A disk that fills up while a file is written or a cache entry is built: an error that says so, nothing half-made left
//! behind, and the same call works once there is room. Linux only (see `disk`); GitHub's Linux job runs it.
#![cfg(target_os = "linux")]

mod disk;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use disk::{FULL, own_process, with_room};
use tlmbench_decode::profile::{ImportProfile, RateChoice};
use tlmbench_decode::{OpenOptions, open, whole};

/// Every file under `dir`, by its path there.
fn all(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if e.path().is_dir() {
            out.extend(all(&e.path()).into_iter().map(|f| format!("{name}/{f}")));
        } else {
            out.push(name);
        }
    }
    out.sort();
    out
}

#[test]
fn a_file_is_written_whole_or_stays_as_it_was() {
    if !own_process("a_file_is_written_whole_or_stays_as_it_was") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let at = |n: &str| dir.path().join(n);
    std::fs::write(at("old.txt"), "mine").unwrap();
    std::fs::set_permissions(at("old.txt"), std::fs::Permissions::from_mode(0o640)).unwrap();
    std::os::unix::fs::symlink("old.txt", at("link.txt")).unwrap();
    let new = "n".repeat(5000);
    for name in ["old.txt", "link.txt", "new.txt"] {
        let e = with_room(4096, || whole::write(&at(name), &new)).unwrap_err();
        assert!(e.to_string().contains(FULL), "{name}: {e}");
    }
    assert_eq!(std::fs::read_to_string(at("old.txt")).unwrap(), "mine");
    assert_eq!(all(dir.path()), ["link.txt", "old.txt"], "nothing half-written, and no temporary file");
    // with room: through the link, which stays one, and with the permissions the file had
    whole::write(&at("link.txt"), &new).unwrap();
    assert!(at("link.txt").symlink_metadata().unwrap().is_symlink());
    assert_eq!(std::fs::read_to_string(at("old.txt")).unwrap(), new);
    assert_eq!(at("old.txt").metadata().unwrap().permissions().mode() & 0o777, 0o640);
    // the real thing, where the system has a device that is always full
    let e = whole::write(Path::new("/dev/full"), "x").unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::StorageFull);
    assert!(whole::write(&at("no/such/folder.txt"), "x").is_err());
}

#[test]
fn a_cache_entry_that_does_not_fit_leaves_nothing_and_is_built_once_there_is_room() {
    if !own_process("a_cache_entry_that_does_not_fit_leaves_nothing_and_is_built_once_there_is_room") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let write = |name: &str, bytes: Vec<u8>| {
        let p = dir.path().join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    };
    let rows = |quote: &str| {
        let mut t = String::from("time,speed,mode\n");
        for i in 0..4000 {
            t.push_str(&format!("{},{}{}{quote},m{}\n", i as f64 / 100.0, quote, i % 7, i % 3));
        }
        t.into_bytes()
    };
    let wide = {
        let names: Vec<String> =
            (0..60).map(|k| format!("a channel with a long name, number {k}").replace(',', "")).collect();
        format!("time,{}\n0{}\n1{}\n", names.join(","), ",1".repeat(60), ",2".repeat(60)).into_bytes()
    };
    let resampled = ImportProfile { rate: RateChoice::Resample { hz: 500.0 }, ..Default::default() };
    // (file, its profile, how far a file may grow, its rows): the columns, a quoted file's, the resampled ones (the time
    // and the first copy fit, 20,000 samples don't), and an entry's own description, written after every column
    let cases = [
        ("plain.csv", rows(""), None, 20_000, 4000),
        ("quoted.csv", rows("\""), None, 20_000, 4000),
        ("resampled.csv", rows(""), Some(resampled), 100_000, 19_996),
        ("wide.csv", wide, None, 1000, 2),
    ];
    for (name, bytes, profile, room, samples) in cases {
        let file = write(name, bytes);
        let opts = OpenOptions { profile, cache_dir: Some(cache.clone()), ..Default::default() };
        let e = with_room(room, || open(&file, &opts)).err().unwrap_or_else(|| panic!("{name} opened")).to_string();
        assert!(e.contains(FULL), "{name}: {e}");
        assert_eq!(all(&cache), [""; 0], "{name}: nothing left of it");
        assert_eq!(open(&file, &opts).unwrap().info().samples, samples, "{name}");
        // built: it opens on a full disk too
        assert_eq!(with_room(0, || open(&file, &opts)).unwrap().info().samples, samples, "{name}");
        std::fs::remove_dir_all(&cache).unwrap();
    }
}
