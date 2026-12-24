//! The native test decoder through `NativeDecoder` on its own: what it says about itself, its refusals and its chunks.

use tlmbench_decode::companion::Lent;
use tlmbench_decode::descriptor::DType;
use tlmbench_decode::plugin::{DecoderPlugin, Tier};
use tlmbench_plugin::NativeDecoder;

mod common;

fn plugin() -> NativeDecoder {
    NativeDecoder::load(&common::build_native("test-native", "test_native")).unwrap()
}

fn nat(values: &[f64]) -> Vec<u8> {
    let mut b = b"NAT1".to_vec();
    for v in values {
        b.extend(v.to_le_bytes());
    }
    b
}

#[test]
fn a_native_plugin_says_what_it_is_and_sniffs_its_files() {
    let p = plugin();
    let i = p.info();
    assert_eq!((i.name.as_str(), i.version.as_str(), i.tier), ("native-test", "0.2.0", Tier::Native));
    assert_eq!(i.description.as_deref(), Some("A native test decoder"));
    assert_eq!(i.files, ["*.nat"]);
    assert_eq!(format!("{p:?}"), "NativeDecoder(native-test)");
    assert!(p.sniff(b"NAT1\0\0\0\0", "x.dat"));
    assert!(!p.sniff(b"NAT2", "x.nat"));
    assert!(!p.sniff(b"", "x.nat"));
}

#[test]
fn a_native_plugin_that_is_not_one_is_refused_with_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join(format!("gone{}", std::env::consts::DLL_SUFFIX));
    let e = NativeDecoder::load(&missing).unwrap_err();
    assert!(e.starts_with(&missing.display().to_string()), "{e}");
    // a library every process has, which is no plugin
    #[cfg(target_os = "macos")]
    let system = "/usr/lib/libSystem.B.dylib";
    #[cfg(target_os = "linux")]
    let system = "libc.so.6";
    #[cfg(windows)]
    let system = "kernel32.dll";
    let e = NativeDecoder::load(std::path::Path::new(system)).unwrap_err();
    assert!(e.contains("not a tlmbench plugin (no tlm_abi)"), "{e}");
}

#[test]
fn a_native_session_reads_a_file_in_chunks_and_a_file_it_cannot_read_gives_the_plugins_reason() {
    let p = plugin();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.nat");
    std::fs::write(&file, nat(&[1.5, 2.5, 3.5, 4.5])).unwrap();
    let mut s = p.open(&file, &Lent::default()).unwrap();
    assert!(s.schema().timed);
    let c = &s.schema().channels;
    assert_eq!((c.len(), c[0].name.as_str(), c[0].unit.as_deref(), c[0].dtype), (1, "v", Some("m"), DType::F64));
    // the plugin gives three rows at most, whatever is asked
    let a = s.next(100).unwrap().unwrap();
    assert_eq!((a.rows, a.time), (3, vec![0, 1_000_000, 2_000_000]));
    assert_eq!(a.columns[0], [1.5f64, 2.5, 3.5].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
    // and fewer when asked for fewer
    let b = s.next(1).unwrap().unwrap();
    assert_eq!((b.rows, b.time), (1, vec![3_000_000]));
    assert_eq!(b.columns[0], 4.5f64.to_le_bytes());
    assert!(s.next(100).unwrap().is_none());

    // an empty NAT1 file opens and has no rows
    let empty = dir.path().join("empty.nat");
    std::fs::write(&empty, nat(&[])).unwrap();
    assert!(p.open(&empty, &Lent::default()).unwrap().next(10).unwrap().is_none());
    // not a NAT1 file, and not a file
    let bad = dir.path().join("bad.nat");
    std::fs::write(&bad, b"NOPE").unwrap();
    assert_eq!(p.open(&bad, &Lent::default()).err().unwrap(), "not a NAT1 file");
    assert_eq!(p.open(&dir.path().join("gone.nat"), &Lent::default()).err().unwrap(), "not a NAT1 file");
}

#[test]
fn a_native_plugin_that_says_it_follows_growth_reads_what_was_added() {
    use std::io::Write;
    let p = plugin();
    assert!(p.follows_growth());
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("live.nat");
    let mut f = std::fs::File::create(&file).unwrap();
    f.write_all(&nat(&[1.0])).unwrap();
    f.write_all(&2.0f64.to_le_bytes()[..3]).unwrap();
    f.flush().unwrap();
    let mut s = p.open(&file, &Lent::default()).unwrap();
    assert_eq!(s.next(10).unwrap().unwrap().rows, 1);
    assert!(s.next(10).unwrap().is_none());
    // the value cut short is whole now, and another came
    f.write_all(&2.0f64.to_le_bytes()[3..]).unwrap();
    f.write_all(&3.0f64.to_le_bytes()).unwrap();
    f.flush().unwrap();
    s.grown();
    let c = s.next(10).unwrap().unwrap();
    assert_eq!((c.rows, c.time), (2, vec![1_000_000, 2_000_000]));
    assert_eq!(c.columns[0], [2.0f64, 3.0].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
    assert!(s.next(10).unwrap().is_none());
}
