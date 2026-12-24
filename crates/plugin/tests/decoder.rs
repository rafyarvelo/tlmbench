//! WASM decoder plugins: the template decodes a file through the whole path (plugin, cache, recording), and a
//! plugin that misbehaves is stopped by the sandbox.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tlmbench_decode::companion::Lent;
use tlmbench_decode::plugin::{DecoderPlugin, Tier, set_plugins};
use tlmbench_decode::{OpenOptions, open};
use tlmbench_plugin::{Limits, WasmDecoder};

mod common;
use common::build;

fn demo_file(dir: &Path, rows: u32) -> PathBuf {
    let mut b = b"DEMO".to_vec();
    b.extend(rows.to_le_bytes());
    for i in 0..rows {
        b.extend((i as u64 * 1000).to_le_bytes()); // µs
        b.extend((i as f32 * 0.25).to_le_bytes());
        b.extend(((i % 7) as i16 - 3).to_le_bytes());
    }
    let p = dir.join("run.demo");
    std::fs::write(&p, b).unwrap();
    p
}

// the plugin list is process-wide
static ONE: Mutex<()> = Mutex::new(());

#[test]
fn the_template_decodes_a_file_through_the_whole_path() {
    let _g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let wasm = build("template-decoder", "my_decoder.wasm");
    let p = WasmDecoder::load(&wasm).unwrap();
    assert_eq!((p.info().name.as_str(), p.info().tier), ("demo", Tier::Wasm));
    assert_eq!(p.info().files, vec!["*.demo".to_string()]);
    let plugin: Arc<dyn DecoderPlugin> = Arc::new(p);
    set_plugins(vec![plugin]);
    let dir = tempfile::tempdir().unwrap();
    let file = demo_file(dir.path(), 150_000); // more than one chunk
    let opts = OpenOptions { cache_dir: Some(dir.path().join("cache")), ..Default::default() };
    let rec = open(&file, &opts).unwrap();
    let info = rec.info();
    assert_eq!(info.format, "demo (plugin)");
    assert_eq!(info.samples, 150_000);
    assert_eq!(info.channels.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["volts", "status"]);
    assert_eq!(info.channels[0].unit.as_deref(), Some("V"));
    assert_eq!(info.t_last, Some(149_999 * 1_000_000));
    assert_eq!(rec.value_at(0, 100_001, &Default::default()), 100_001.0 * 0.25);
    assert_eq!(rec.value_at(1, 10, &Default::default()), 0.0);
    // a file cut short opens with the records it has
    let cut = dir.path().join("cut.demo");
    let bytes = std::fs::read(&file).unwrap();
    std::fs::write(&cut, &bytes[..8 + 14 * 10 + 5]).unwrap();
    assert_eq!(open(&cut, &opts).unwrap().info().samples, 10);
    set_plugins(vec![]);
}

fn hostile(limits: Limits) -> Arc<dyn DecoderPlugin> {
    Arc::new(WasmDecoder::load_with(&build("test-hostile", "hostile.wasm"), limits).unwrap())
}

fn open_as(mode: &str, limits: Limits) -> Result<usize, String> {
    open_with_text(&format!("{mode} and some more bytes"), limits)
}

fn open_with_text(text: &str, limits: Limits) -> Result<usize, String> {
    let _g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    set_plugins(vec![hostile(limits)]);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("x.dat");
    std::fs::write(&file, text).unwrap();
    let opts = OpenOptions { cache_dir: Some(dir.path().join("cache")), ..Default::default() };
    let r = open(&file, &opts).map(|r| r.info().samples).map_err(|e| e.to_string());
    set_plugins(vec![]);
    r
}

#[test]
fn a_well_behaved_run_of_the_test_plugin_works() {
    assert_eq!(open_as("OKAY", Limits::DECODER), Ok(1));
}

#[test]
fn a_plugin_that_never_returns_is_stopped() {
    // building the plugin (a cold CI machine takes many seconds) is not what is timed
    build("test-hostile", "hostile.wasm");
    let started = std::time::Instant::now();
    let e = open_as("LOOP", Limits { cpu: std::time::Duration::from_millis(300), ..Limits::DECODER }).unwrap_err();
    assert!(e.contains("ran past its time limit"), "{e}");
    // the limit is 0.3 s; a loop that wasn't stopped would never finish
    assert!(started.elapsed().as_secs() < 20, "stopped promptly: {:?}", started.elapsed());
}

#[test]
fn a_plugin_that_wants_too_much_memory_is_stopped() {
    let e = open_as("MEMO", Limits { memory: 64 << 20, ..Limits::DECODER }).unwrap_err();
    assert!(e.contains("more memory") || e.contains("failed"), "{e}");
}

#[test]
fn a_plugin_cannot_read_files_or_the_clock() {
    let e = open_as("FILE", Limits::DECODER).unwrap_err();
    assert!(e.contains("no file access"), "{e}");
    // the clock stands still: the same answer every time, and not today's date
    assert_eq!(open_as("TIME", Limits::DECODER), Ok(1));
}

#[test]
fn a_chunk_that_does_not_match_its_schema_is_an_error_naming_the_plugin() {
    let e = open_as("BADC", Limits::DECODER).unwrap_err();
    assert!(e.contains("hostile") && e.contains("8 bytes for 2 rows"), "{e}");
}

// R6's hostile-plugin review (Nov 23, wasmtime 50.0.3)

#[test]
fn a_plugin_cannot_reach_the_network() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let e = open_with_text(&format!("SOCK {port} and more"), Limits::DECODER).unwrap_err();
    assert!(e.contains("no network"), "{e}");
    assert!(listener.accept().is_err(), "nothing connected to the listener");
}

#[test]
fn a_plugin_sees_no_environment_arguments_or_folders() {
    // SAFETY: a variable the app's own environment has, which the plugin must not see; set before any thread reads it
    unsafe { std::env::set_var("TLMBENCH_SECRET_FOR_THE_TEST", "x") };
    assert_eq!(open_as("ENVS", Limits::DECODER), Ok(1));
}

#[test]
fn a_plugin_that_recurses_without_end_fails_and_the_next_file_opens() {
    let e = open_as("DEEP", Limits::DECODER).unwrap_err();
    assert!(e.contains("hostile") && e.contains("failed"), "{e}");
    assert_eq!(open_as("OKAY", Limits::DECODER), Ok(1));
}

#[test]
fn a_chunk_of_more_rows_than_asked_for_is_refused() {
    let e = open_as("ROWS", Limits::DECODER).unwrap_err();
    assert!(e.contains("65537 rows") && e.contains("65536"), "{e}");
}

#[test]
fn a_growing_decoder_follows_a_file_still_being_written_and_a_decoder_does_not_say_it_can() {
    use std::io::Write;
    let template = WasmDecoder::load(&build("template-decoder", "my_decoder.wasm")).unwrap();
    assert!(template.follows_growth());
    // built for the `decoder` world alone: it still loads, and doesn't follow growth
    assert!(!hostile(Limits::DECODER).follows_growth());

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("live.demo");
    let record = |i: u32| {
        let mut b = (i as u64 * 1000).to_le_bytes().to_vec();
        b.extend((i as f32 * 0.25).to_le_bytes());
        b.extend((i as i16).to_le_bytes());
        b
    };
    // still being written: an open-ended count, two records and a third cut short
    let mut f = std::fs::File::create(&path).unwrap();
    let mut head = b"DEMO".to_vec();
    head.extend(u32::MAX.to_le_bytes());
    f.write_all(&head).unwrap();
    f.write_all(&[record(0), record(1)].concat()).unwrap();
    f.write_all(&record(2)[..5]).unwrap();
    f.flush().unwrap();
    let mut s = template.open(&path, &Lent::default()).unwrap();
    let a = s.next(100).unwrap().unwrap();
    assert_eq!((a.rows, a.time.clone()), (2, vec![0, 1_000_000]));
    assert!(s.next(100).unwrap().is_none());
    // the rest of the third record and a fourth arrive: the length it sees grows once told
    f.write_all(&[&record(2)[5..], &record(3)[..]].concat()).unwrap();
    f.flush().unwrap();
    assert!(s.next(100).unwrap().is_none(), "the length it sees grows only when told");
    s.grown();
    let b = s.next(100).unwrap().unwrap();
    assert_eq!((b.rows, b.time.clone()), (2, vec![2_000_000, 3_000_000]));
    assert_eq!(b.columns[0], [0.5f32, 0.75].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
    s.grown();
    assert!(s.next(100).unwrap().is_none());
}
