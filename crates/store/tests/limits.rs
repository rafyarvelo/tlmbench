//! The cache's limits (owner, Dec 1): the cap and keep-newest the app writes to `limits.json`, read by every store
//! that opens the cache root, and how trimming and Clear cache keep to them.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use tlmbench_store::{Limits, Store};

/// A decoded entry of `kind` named `name`, `kb` KB, made from the source with fingerprint `fp`, opened `ago` seconds ago.
fn entry(cache: &Path, kind: &str, name: &str, fp: &str, kb: usize, ago: u64) -> PathBuf {
    let dir = cache.join(kind).join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("data.bin"), vec![0u8; kb * 1024]).unwrap();
    fs::write(dir.join("opened"), fp).unwrap();
    let f = File::options().write(true).open(dir.join("opened")).unwrap();
    f.set_modified(SystemTime::now() - Duration::from_secs(ago)).unwrap();
    dir
}

const FP_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const FP_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const FP_C: &str = "cccccccccccccccccccccccccccccccc";

/// Three closed files' caches: `big` is the newest (a plugin decode and its packet index, together over the cap),
/// then `mid`, then `old`.
fn three(cache: &Path) -> (Vec<PathBuf>, PathBuf, PathBuf) {
    let big = vec![
        entry(cache, "plugin", "10000000000000000000000000000000", FP_A, 64, 10),
        entry(cache, "packets", "11000000000000000000000000000000", FP_A, 8, 11),
    ];
    let mid = entry(cache, "plugin", "20000000000000000000000000000000", FP_B, 8, 100);
    let old = entry(cache, "plugin", "30000000000000000000000000000000", FP_C, 8, 1000);
    (big, mid, old)
}

#[test]
fn keep_newest_keeps_the_newest_files_cache_over_the_cap_and_removes_older_ones() {
    let cache = tempfile::tempdir().unwrap();
    let (big, mid, old) = three(cache.path());
    let store = Store::new(Some(cache.path()));
    assert!(store.limits().keep_newest, "on by default");
    store.set_limits(Limits { cap: 16 * 1024, min_free: 0, keep_newest: true });
    let mut removed = store.evict().unwrap();
    removed.sort();
    assert_eq!(removed, vec![mid, old], "everything older goes first");
    assert!(big.iter().all(|d| d.is_dir()), "the newest file's every entry stays, though alone over the cap");
}

#[test]
fn keep_newest_off_removes_a_closed_newest_entry_over_the_cap() {
    let cache = tempfile::tempdir().unwrap();
    let (big, mid, old) = three(cache.path());
    let store = Store::new(Some(cache.path()));
    store.set_limits(Limits { cap: 16 * 1024, min_free: 0, keep_newest: false });
    let removed = store.evict().unwrap();
    assert!(removed.contains(&old) && removed.contains(&mid), "{removed:?}");
    assert!(big.iter().all(|d| !d.is_dir()), "truly under the cap: the newest goes too");
    assert_eq!(store.entries().unwrap().len(), 0);
}

#[test]
fn entries_in_use_are_never_removed_either_way() {
    let data = tempfile::tempdir().unwrap();
    let path = data.path().join("a.csv");
    fs::write(&path, "t,x\n0,1\n1,2\n2,3\n").unwrap();
    for keep_newest in [true, false] {
        let cache = tempfile::tempdir().unwrap();
        let store = Store::new(Some(cache.path()));
        let opened = store.open(&path, None).unwrap();
        let fp = tlmbench_decode::cache::fingerprint(&path).unwrap();
        // the open file's decode is the oldest entry; a closed one is the newest
        let ours = entry(cache.path(), "plugin", "40000000000000000000000000000000", &fp, 8, 5000);
        let newest = entry(cache.path(), "plugin", "50000000000000000000000000000000", FP_B, 8, 1);
        // newer than the open file's own column cache, which opening it just touched
        let f = File::options().write(true).open(newest.join("opened")).unwrap();
        f.set_modified(SystemTime::now() + Duration::from_secs(3600)).unwrap();
        store.set_limits(Limits { cap: 0, min_free: u64::MAX, keep_newest });
        store.evict().unwrap();
        assert!(ours.is_dir(), "in use: kept (keep_newest {keep_newest})");
        assert_eq!(newest.is_dir(), keep_newest, "the closed newest stays only with keep_newest");
        // Clear cache ignores keep-newest: only what is open stays
        store.clear().unwrap();
        assert!(ours.is_dir() && !newest.is_dir(), "Clear cache keeps only the open file's cache");
        drop(opened);
    }
}

#[test]
fn clear_removes_a_closed_newest_entry_with_keep_newest_on() {
    let cache = tempfile::tempdir().unwrap();
    let (big, mid, old) = three(cache.path());
    let store = Store::new(Some(cache.path()));
    assert!(store.limits().keep_newest);
    let removed = store.clear().unwrap();
    assert_eq!(removed.len(), 4);
    assert!(big.iter().chain([&mid, &old]).all(|d| !d.is_dir()));
}

#[test]
fn the_limits_file_is_read_and_a_missing_or_bad_one_gives_the_defaults() {
    let cache = tempfile::tempdir().unwrap();
    assert_eq!(Store::new(Some(cache.path())).limits(), Limits::default(), "no file");
    assert_eq!(Limits::default(), Limits { cap: 20 << 30, min_free: 10 << 30, keep_newest: true });

    fs::write(cache.path().join(Limits::FILE), r#"{"cap_gb": 50, "keep_newest": false}"#).unwrap();
    let store = Store::new(Some(cache.path()));
    assert_eq!(store.limits(), Limits { cap: 50 << 30, min_free: 10 << 30, keep_newest: false });

    fs::write(cache.path().join(Limits::FILE), r#"{"cap_gb": 0.01, "keep_newest": true}"#).unwrap();
    assert_eq!(Store::new(Some(cache.path())).limits().cap, 1 << 30, "at least 1 GB");

    for bad in ["not json", r#"{"cap_gb": "ten"}"#, r#"{"keep_newest": false}"#, ""] {
        fs::write(cache.path().join(Limits::FILE), bad).unwrap();
        assert_eq!(Store::new(Some(cache.path())).limits(), Limits::default(), "{bad:?}");
    }
}

#[test]
fn save_limits_writes_the_file_for_every_store_and_reaches_the_stores_clones() {
    let cache = tempfile::tempdir().unwrap();
    let store = Store::new(Some(cache.path()));
    let clone = store.clone();
    let want = Limits { cap: 35 << 30, keep_newest: false, ..Limits::default() };
    store.save_limits(want).unwrap();
    assert_eq!(clone.limits(), want, "a recording's clone of the store trims by the new limits");
    assert_eq!(Store::new(Some(cache.path())).limits(), want, "another process (the CLI, Python) reads them");
    assert!(!cache.path().join(format!("{}.tmp", Limits::FILE)).exists());
}
