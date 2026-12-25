//! Any bytes as an HDF5 (or MAT v7.3) file, listed as the import dialog does and decoded into a throwaway cache: what the
//! reader process runs (`crates/decode/src/reader.rs`), here in the fuzzer's own so that it sees what the library does.
//! Errors are fine; panics, hangs and memory errors are not. The app survives those (the reader is there for that), so a
//! find in the HDF5 C library is for its maintainers, privately, and one in `hdf.rs` for us.
//!
//! The C library is only watched when it is built for it: `just fuzz decode hdf5` does that.
#![no_main]

use libfuzzer_sys::{Corpus, fuzz_target};
use tlmbench_core::Recording;

/// More values than this in all is a file for the reader's limits, not for the fuzzer's memory.
const MOST: usize = 1 << 16;

fn values(g: &hdf5::Group, depth: usize) -> usize {
    let names = g.member_names().unwrap_or_default();
    names.iter().fold(0usize, |n, name| {
        n.saturating_add(match (g.group(name), g.dataset(name)) {
            (Ok(sub), _) if depth < 8 => values(&sub, depth + 1),
            (Ok(_), _) => MOST,
            (_, Ok(ds)) => ds.shape().iter().fold(1usize, |a, &b| a.saturating_mul(b)),
            _ => 0,
        })
    })
}

fuzz_target!(|data: &[u8]| -> Corpus {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("f.h5");
    std::fs::write(&path, data).unwrap();
    match hdf5::File::open(&path) {
        Ok(f) if values(&f, 0) < MOST => {}
        _ => return Corpus::Reject,
    }
    let mat = tlmbench_decode::arrays::looks_like_mat73(data);
    let _ = tlmbench_decode::hdf::inspect_file(&path);
    if let Ok(r) = tlmbench_decode::hdf::open_hdf5(&path, &tmp.path().join("cache"), mat, None) {
        let info = r.info();
        assert!(info.t_first <= info.t_last);
    }
    Corpus::Keep
});
