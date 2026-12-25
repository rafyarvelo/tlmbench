//! What the plugin host does at its edges: plugins that don't load, a file a decoder refuses, every type a payload
//! plugin is asked for, the estimator's calls on their own, and loading a file of any world (R6c.3).

use std::time::Duration;

use tlmbench_core::timemap::TimeMap;
use tlmbench_decode::companion::Lent;
use tlmbench_decode::descriptor::DType;
use tlmbench_decode::payload::PayloadPlugin;
use tlmbench_decode::plugin::DecoderPlugin;
use tlmbench_plugin::{Limits, Loaded, Status, WasmDecoder, WasmEstimator, WasmPayload, install, load_wasm};
use tlmbench_store::align::{EstimatorPlugin, Series};

mod common;
use common::build;

/// A component with nothing in it: valid, and it implements no world.
const EMPTY_COMPONENT: [u8; 8] = [0x00, 0x61, 0x73, 0x6d, 0x0d, 0x00, 0x01, 0x00];

fn tiny_memory() -> Limits {
    Limits { cpu: Duration::from_secs(5), memory: 1 }
}

#[test]
fn each_kind_of_plugin_file_loads_as_its_own_kind_and_names_itself_when_printed() {
    let dec = load_wasm(&build("template-decoder", "my_decoder.wasm")).unwrap();
    let est = load_wasm(&build("template-estimator", "my_estimator.wasm")).unwrap();
    let pay = load_wasm(&build("template-payload", "my_payload.wasm")).unwrap();
    assert!(matches!(&dec, Loaded::Decoder(d) if d.info().name == "demo"));
    assert!(matches!(&est, Loaded::Estimator(e) if e.info().name == "peak"));
    assert!(matches!(&pay, Loaded::Payload(p) if p.info().name == "demo-payload"));
    assert_eq!(format!("{dec:?}"), "Decoder(WasmDecoder(demo))");
    assert_eq!(format!("{est:?}"), "Estimator(WasmEstimator(peak))");
    assert_eq!(format!("{pay:?}"), "Payload(WasmPayload(demo-payload))");
}

#[test]
fn a_file_that_is_no_plugin_is_refused_with_its_path_and_a_reason() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("gone.wasm");
    let e = load_wasm(&missing).unwrap_err();
    assert!(e.starts_with(&missing.display().to_string()) && e.contains("(os error 2)"), "{e}");
    let junk = dir.path().join("junk.wasm");
    std::fs::write(&junk, b"not a component").unwrap();
    for e in [
        load_wasm(&junk).unwrap_err(),
        WasmDecoder::load(&junk).unwrap_err(),
        WasmEstimator::load(&junk).unwrap_err(),
        WasmPayload::load(&junk).unwrap_err(),
    ] {
        assert!(e.contains("junk.wasm") && e.contains("not a plugin component"), "{e}");
    }
    // a valid component that exports no world
    let empty = dir.path().join("empty.wasm");
    std::fs::write(&empty, EMPTY_COMPONENT).unwrap();
    let e = load_wasm(&empty).unwrap_err();
    assert!(e.contains("empty.wasm") && e.contains("implements no decoder, estimator or payload world"), "{e}");
}

#[test]
fn a_plugin_that_cannot_start_within_its_memory_is_refused_at_load() {
    for (what, e) in [
        ("decoder", WasmDecoder::load_with(&build("template-decoder", "my_decoder.wasm"), tiny_memory()).unwrap_err()),
        (
            "estimator",
            WasmEstimator::load_with(&build("template-estimator", "my_estimator.wasm"), tiny_memory()).unwrap_err(),
        ),
        ("payload", WasmPayload::load_with(&build("template-payload", "my_payload.wasm"), tiny_memory()).unwrap_err()),
    ] {
        assert!(e.starts_with("starting "), "{what}: {e}");
    }
}

#[test]
fn a_decoder_sniffs_by_its_format_and_refuses_a_file_it_cannot_read() {
    let p = WasmDecoder::load(&build("template-decoder", "my_decoder.wasm")).unwrap();
    assert_eq!(format!("{p:?}"), "WasmDecoder(demo)");
    assert!(p.sniff(b"DEMO\x01\0\0\0", "a.bin"));
    assert!(!p.sniff(b"OTHER", "a.demo"));
    // the instance that sniffs is kept: asking again still answers
    assert!(p.sniff(b"DEMO", "b"));
    let dir = tempfile::tempdir().unwrap();
    // a file that isn't there
    let gone = dir.path().join("gone.demo");
    let e = p.open(&gone, &Lent::default()).err().unwrap();
    assert!(e.contains("gone.demo") && e.contains("(os error 2)"), "{e}");
    // a file that isn't a DEMO file: the plugin's own reason
    let bad = dir.path().join("bad.demo");
    std::fs::write(&bad, b"NOPE and more bytes").unwrap();
    let e = p.open(&bad, &Lent::default()).err().unwrap();
    assert_eq!(e, "can't read this file: not a DEMO file");
    // an empty file has nothing to read either
    let empty = dir.path().join("empty.demo");
    std::fs::write(&empty, b"").unwrap();
    assert_eq!(p.open(&empty, &Lent::default()).err().unwrap(), "can't read this file: not a DEMO file");
}

#[test]
fn a_decoder_session_gives_its_schema_then_chunks_then_nothing() {
    let p = WasmDecoder::load(&build("template-decoder", "my_decoder.wasm")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.demo");
    let mut b = b"DEMO".to_vec();
    b.extend(5u32.to_le_bytes());
    for i in 0..5u64 {
        b.extend((i * 1000).to_le_bytes());
        b.extend((i as f32).to_le_bytes());
        b.extend((i as i16).to_le_bytes());
    }
    std::fs::write(&file, b).unwrap();
    let mut s = p.open(&file, &Lent::default()).unwrap();
    let schema = s.schema().clone();
    assert!(schema.timed);
    assert_eq!(
        schema.channels.iter().map(|c| (c.name.as_str(), c.dtype)).collect::<Vec<_>>(),
        [("volts", DType::F32), ("status", DType::I16)]
    );
    assert_eq!(schema.channels[0].unit.as_deref(), Some("V"));
    assert_eq!(schema.channels[1].unit, None);
    let first = s.next(3).unwrap().unwrap();
    assert_eq!((first.rows, first.time.clone()), (3, vec![0, 1_000_000, 2_000_000]));
    assert_eq!(first.columns[1], [0, 0, 1, 0, 2, 0]);
    let second = s.next(3).unwrap().unwrap();
    assert_eq!((second.rows, second.time), (2, vec![3_000_000, 4_000_000]));
    assert_eq!(second.columns[0], [3.0f32.to_le_bytes(), 4.0f32.to_le_bytes()].concat());
    assert!(s.next(3).unwrap().is_none());
}

fn series(name: &str, peak_at: i64) -> Series {
    let t: Vec<i64> = (0..100).map(|i| i * 1_000_000).collect();
    let v = t.iter().map(|&t| -((t - peak_at) as f64).abs()).collect();
    Series { name: name.into(), t, v }
}

#[test]
fn an_estimator_names_its_needs_and_returns_its_knots_and_its_notes_and_its_own_errors() {
    let p = WasmEstimator::load(&build("template-estimator", "my_estimator.wasm")).unwrap();
    assert_eq!(format!("{p:?}"), "WasmEstimator(peak)");
    assert_eq!(p.name(), "peak");
    assert_eq!(p.info().description.as_deref(), Some("Lines files up on the moment a channel peaks"));
    assert!(p.info().files.is_empty());
    assert_eq!(p.needs(r#"{"channel":"accel"}"#).unwrap(), ["accel"]);
    assert_eq!(p.needs("{}").unwrap_err(), "give the channel to match on: {\"channel\": \"name\"}");
    assert!(p.needs("not json").unwrap_err().contains("the parameters are not JSON"));

    let hint = TimeMap { knots: vec![(0, 5_000_000), (10, 15_000_000)] };
    let got = p.estimate(&[series("a", 40_000_000)], &[series("a", 25_000_000)], &hint, r#"{"channel":"a"}"#).unwrap();
    assert_eq!(got.knots, vec![(25_000_000, 40_000_000)]);
    assert_eq!((got.quality, got.note.as_deref()), (1.0, Some("Peaks of a matched")));
    assert!(got.residuals.is_empty());
    // a channel neither file has: the plugin's own error comes back as it wrote it
    let e = p.estimate(&[series("a", 0)], &[series("a", 0)], &TimeMap::identity(), r#"{"channel":"z"}"#).unwrap_err();
    assert_eq!(e, "no samples of z to find a peak in");
}

#[test]
fn a_payload_plugin_gives_its_schema_decodes_packets_and_fields_and_says_why_not() {
    let plugin = WasmPayload::load(&build("template-payload", "my_payload.wasm")).unwrap();
    assert_eq!(format!("{plugin:?}"), "WasmPayload(demo-payload)");
    assert!(plugin.info().files.is_empty());
    let mut s = plugin.session(&Lent::default()).unwrap();
    let schema = s.packet_schema("status", "{}").unwrap();
    assert!(schema.timed);
    assert_eq!(
        schema.channels.iter().map(|c| (c.name.as_str(), c.unit.as_deref(), c.dtype)).collect::<Vec<_>>(),
        [("mode", None, DType::U8), ("fault", None, DType::U8), ("temp", Some("°C"), DType::F32)]
    );
    // two packets and one too short to hold a reading, which gives no row
    let packet = |us: u64, word: u16, temp: i16| {
        let mut p = us.to_le_bytes().to_vec();
        p.extend(word.to_le_bytes());
        p.extend(temp.to_le_bytes());
        (vec![0u8; 6], p)
    };
    let packets = [packet(1500, 0x8003, 215), (vec![0; 6], vec![1, 2, 3]), packet(2500, 2, -10)];
    let rows = s.decode_packets("status", r#"{"temp_scale":0.5}"#, &packets).unwrap();
    assert_eq!((rows.rows, rows.time.clone()), (2, vec![1_500_000, 2_500_000]));
    assert_eq!((&rows.columns[0], &rows.columns[1]), (&vec![3, 2], &vec![1, 0]));
    assert_eq!(rows.columns[2], [107.5f32.to_le_bytes(), (-5.0f32).to_le_bytes()].concat());

    // a field of 3-byte big-endian integers, in each type the plugin gives
    let data = [0xff, 0xff, 0xfe, 0, 1, 0];
    let f64s = s.decode_field("pos", r#"{"scale":2}"#, DType::F64, 3, 2, &data).unwrap();
    assert_eq!(f64s, [(-4.0f64).to_le_bytes(), 512.0f64.to_le_bytes()].concat());
    let f32s = s.decode_field("pos", "{}", DType::F32, 3, 2, &data).unwrap();
    assert_eq!(f32s, [(-2.0f32).to_le_bytes(), 256.0f32.to_le_bytes()].concat());
    let i64s = s.decode_field("pos", "{}", DType::I64, 3, 2, &data).unwrap();
    assert_eq!(i64s, [(-2i64).to_le_bytes(), 256i64.to_le_bytes()].concat());
    let i32s = s.decode_field("pos", "{}", DType::I32, 3, 2, &data).unwrap();
    assert_eq!(i32s, [(-2i32).to_le_bytes(), 256i32.to_le_bytes()].concat());
    // every other type is the plugin's refusal, whichever it is
    for dt in [DType::I8, DType::I16, DType::U8, DType::U16, DType::U32, DType::U64] {
        let e = s.decode_field("pos", "{}", dt, 3, 2, &data).unwrap_err();
        assert_eq!(e, "can't decode this field: this field gives f64, f32, i64 or i32 values", "{dt:?}");
    }
    // a size it can't pack
    let e = s.decode_field("pos", "{}", DType::F64, 0, 1, &data).unwrap_err();
    assert_eq!(e, "can't decode this field: a packed integer is 1 to 8 bytes, not 0");
    let e = s.decode_field("pos", "{}", DType::F64, 9, 1, &data).unwrap_err();
    assert!(e.ends_with("not 9"), "{e}");
}

#[test]
fn the_plugins_folder_lists_a_component_with_no_world_and_a_library_that_is_no_plugin_as_failed() {
    let dir = tempfile::tempdir().unwrap();
    let junk = format!("libjunk.{}", std::env::consts::DLL_EXTENSION);
    std::fs::write(dir.path().join("empty.wasm"), EMPTY_COMPONENT).unwrap();
    std::fs::write(dir.path().join(&junk), b"not a library").unwrap();
    let got = install(Some(dir.path()), &[], &[], std::slice::from_ref(&junk)).found;
    install(None, &[], &[], &[]);
    let by = |file: &str| got.iter().find(|f| f.file == file).unwrap();
    assert_eq!(by("empty.wasm").status, Status::Failed("it implements no decoder, estimator or payload world".into()));
    // turned on, it is opened, and the system says why it can't be
    assert!(matches!(&by(&junk).status, Status::Failed(w) if w.contains("libjunk")), "{:?}", by(&junk).status);
}
