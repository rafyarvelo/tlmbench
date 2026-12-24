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

/// Compiles `source` as a native plugin of its own (a library built by the `rustc` that builds the tests).
fn compile(dir: &std::path::Path, name: &str, source: &str) -> std::path::PathBuf {
    let from = dir.join(format!("{name}.rs"));
    let to = dir.join(format!("{}{name}{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX));
    std::fs::write(&from, source).unwrap();
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let out = std::process::Command::new(rustc)
        .args(["--edition", "2024", "--crate-type", "cdylib", "-o"])
        .args([&to, &from])
        .env_remove("RUSTFLAGS")
        .output()
        .expect("rustc runs");
    assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
    to
}

#[test]
fn a_native_plugin_for_another_interface_or_with_a_part_missing_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let abi = |v: u32| format!("#[unsafe(no_mangle)] pub extern \"C\" fn tlm_abi() -> u32 {{ {v} }}\n");
    let e = NativeDecoder::load(&compile(dir.path(), "newer", &abi(99))).unwrap_err();
    assert!(e.contains("built for plugin interface 99"), "{e}");
    let e = NativeDecoder::load(&compile(dir.path(), "bare", &abi(1))).unwrap_err();
    assert!(e.contains("missing tlm_describe"), "{e}");
    let describe = "#[unsafe(no_mangle)] pub extern \"C\" fn tlm_describe(_: *mut [usize; 8]) {}\n";
    let e = NativeDecoder::load(&compile(dir.path(), "half", &(abi(1) + describe))).unwrap_err();
    assert!(e.contains("missing tlm_sniff"), "{e}");
}

/// A plugin that leaves out what it may (its name, its version, its reasons) and does what the file's first byte says:
/// a digit is its one channel's type, `x` a type there is none of, `!` a file it won't open, `?` a read that fails.
const TERSE: &str = r#"
use std::ffi::c_void;
#[repr(C)] pub struct Str { p: *const u8, n: usize }
#[repr(C)] pub struct Channel { name: Str, unit: Str, dtype: u8 }
#[repr(C)] pub struct Schema { channels: *const Channel, n: usize, timed: u8 }
#[repr(C)] pub struct Chunk { rows: usize, time: *const i64, columns: *const *const c_void }
struct Session { channel: [Channel; 1], fails: bool, given: bool, data: [u64; 2], cols: [*const c_void; 1] }
const NONE: Str = Str { p: std::ptr::null(), n: 0 };
#[unsafe(no_mangle)] pub extern "C" fn tlm_abi() -> u32 { 1 }
#[unsafe(no_mangle)] pub unsafe extern "C" fn tlm_describe(_: *mut [usize; 8]) {}
#[unsafe(no_mangle)] pub extern "C" fn tlm_sniff(_: *const u8, _: usize, _: Str) -> i32 { 0 }
#[unsafe(no_mangle)] pub unsafe extern "C" fn tlm_open(path: Str, schema: *mut Schema, _: *mut Str) -> *mut c_void {
    let path = String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(path.p, path.n) }).into_owned();
    let first = std::fs::read(path).ok().and_then(|b| b.first().copied()).unwrap_or(b'!');
    if first == b'!' { return std::ptr::null_mut(); }
    let dtype = match first { b'0'..=b'9' => first - b'0', b'x' => 77, _ => 4 };
    let s = Box::leak(Box::new(Session {
        channel: [Channel { name: Str { p: b"v".as_ptr(), n: 1 }, unit: NONE, dtype }],
        fails: first == b'?', given: false, data: [0x0807060504030201; 2], cols: [std::ptr::null()],
    }));
    unsafe { *schema = Schema { channels: s.channel.as_ptr(), n: 1, timed: 0 } };
    s as *mut Session as *mut c_void
}
#[unsafe(no_mangle)] pub unsafe extern "C" fn tlm_next(s: *mut c_void, _: u32, out: *mut Chunk, _: *mut Str) -> i32 {
    let s = unsafe { &mut *(s as *mut Session) };
    if s.fails { return -1; }
    if std::mem::replace(&mut s.given, true) { return 0; }
    s.cols = [s.data.as_ptr() as *const c_void];
    unsafe { *out = Chunk { rows: 2, time: std::ptr::null(), columns: s.cols.as_ptr() } };
    1
}
#[unsafe(no_mangle)] pub unsafe extern "C" fn tlm_close(s: *mut c_void) { drop(unsafe { Box::from_raw(s as *mut Session) }) }
"#;

#[test]
fn a_native_plugin_that_says_little_still_reads_every_type_and_its_failures_have_words() {
    let dir = tempfile::tempdir().unwrap();
    let p = NativeDecoder::load(&compile(dir.path(), "terse", TERSE)).unwrap();
    // unnamed: called by its file, and version 0
    assert_eq!((p.info().name.as_str(), p.info().version.as_str()), ("terse", "0"));
    assert!(!p.follows_growth());
    let open = |first: &str| {
        let file = dir.path().join("data");
        std::fs::write(&file, first).unwrap();
        p.open(&file, &Lent::default())
    };
    let types = [
        DType::I8,
        DType::I16,
        DType::I32,
        DType::I64,
        DType::U8,
        DType::U16,
        DType::U32,
        DType::U64,
        DType::F32,
        DType::F64,
    ];
    for (code, dtype) in types.into_iter().enumerate() {
        let mut s = open(&code.to_string()).unwrap();
        assert!(!s.schema().timed);
        assert_eq!((s.schema().channels[0].dtype, &s.schema().channels[0].unit), (dtype, &None));
        let c = s.next(10).unwrap().unwrap();
        let two = 2 * dtype.size() as usize;
        let bytes: Vec<u8> = [1, 2, 3, 4, 5, 6, 7, 8].repeat(2);
        assert_eq!((c.rows, c.time.len(), &c.columns[0][..]), (2, 0, &bytes[..two]), "{dtype:?}");
        assert!(s.next(10).unwrap().is_none());
    }
    assert_eq!(open("x").err().unwrap(), "channel 0 has the unknown type 77");
    assert_eq!(open("!").err().unwrap(), "the plugin could not open the file");
    assert_eq!(open("?").unwrap().next(10).err().unwrap(), "the plugin failed");
}
