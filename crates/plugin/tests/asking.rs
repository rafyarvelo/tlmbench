//! Plugins that ask for more than the recording: a companion file and settings, found and lent by the host
//! (`plugins/test-asking`, world `asking-decoder`; `examples/decoders/payload-messages`, world `asking-payload`).

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tlmbench_core::chunks::Held;
use tlmbench_core::{Recording, Viewport};
use tlmbench_decode::companion::{Choice, FieldKind};
use tlmbench_decode::plugin::DecoderPlugin;
use tlmbench_decode::{OpenOptions, open};
use tlmbench_plugin::{Status, choices, install};
use tlmbench_store::{Precision, Store};

/// The plugin lists are the process's: one test at a time.
static REGISTRY: Mutex<()> = Mutex::new(());

const N: usize = 40_000;

/// A folder of the person's plugins with the asking decoder in it, a data folder with an `.ask` file, and a cache.
struct Bench {
    dir: tempfile::TempDir,
    file: PathBuf,
}

impl Bench {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        for d in ["plugins", "data", "cache"] {
            std::fs::create_dir(dir.path().join(d)).unwrap();
        }
        let wasm = common::build("test-asking", "asking.wasm");
        std::fs::copy(wasm, dir.path().join("plugins/asking.wasm")).unwrap();
        let file = dir.path().join("data/run.ask");
        let samples = (0..N).flat_map(|i| ((i % 100) as i16).to_le_bytes());
        std::fs::write(&file, b"ASK1".iter().copied().chain(samples).collect::<Vec<u8>>()).unwrap();
        Self { dir, file }
    }
    fn at(&self, p: &str) -> PathBuf {
        self.dir.path().join(p)
    }
    fn define(&self, text: &str) {
        std::fs::write(self.at("data/run.askdef"), text).unwrap();
    }
    fn choose(&self, f: impl FnOnce(&mut Choice)) {
        let mut c = Choice::default();
        f(&mut c);
        choices::write(&self.at("plugins"), "asking", c).unwrap();
        self.load();
    }
    fn load(&self) -> tlmbench_plugin::Found {
        let mut found = install(Some(&self.at("plugins")), &[], &[], &[]).found;
        assert_eq!(found[0].status, Status::Loaded);
        found.remove(0)
    }
    fn open(&self) -> Result<Box<dyn Recording>, String> {
        let opts = OpenOptions { cache_dir: Some(self.at("cache")), ..Default::default() };
        open(&self.file, &opts).map_err(|e| e.to_string())
    }
    /// Sample 50's value (50 before any scale).
    fn value(&self) -> f64 {
        self.open().unwrap().value_at(0, 50, &Held::default())
    }
    fn entries(&self) -> usize {
        std::fs::read_dir(self.at("cache/plugin")).map_or(0, |d| d.count())
    }
}

#[test]
fn a_changed_companion_file_or_setting_decodes_again() {
    let _g = REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
    let b = Bench::new();
    let found = b.load();
    assert_eq!((found.needs.files.len(), found.needs.settings.len()), (2, 4));
    assert_eq!(found.needs.settings[2].kind, FieldKind::Choice(vec!["V".into(), "mV".into()]));
    assert_eq!(found.choice_key, "asking");

    // missing: what it is and where it was looked for
    let e = b.open().err().unwrap();
    assert!(e.contains("asking: it needs the companion file \"*.askdef\"") && e.contains("decoders"), "{e}");

    b.define("volts 0.5");
    let rec = b.open().unwrap();
    assert_eq!(rec.info().channels[0].name, "volts");
    assert!(rec.info().notes.iter().any(|n| n.starts_with("Read with run.askdef (9 bytes")), "{:?}", rec.info().notes);
    assert_eq!((b.value(), b.entries()), (25.0, 1), "opened twice, decoded once");
    // a new definition decodes the recording again; the first one's text is the first one's decode
    b.define("volts 0.25");
    assert_eq!((b.value(), b.entries()), (12.5, 2));
    b.define("volts 0.5");
    assert_eq!((b.value(), b.entries()), (25.0, 2), "nothing decoded for a definition seen before");

    // so do its settings and the file chosen for it
    b.choose(|c| drop(c.settings.insert("gain".into(), "3".into())));
    assert_eq!((b.value(), b.entries()), (75.0, 3));
    std::fs::write(b.at("table.bin"), 1000f64.to_le_bytes()).unwrap();
    b.choose(|c| {
        c.settings.insert("invert".into(), "true".into());
        c.settings.insert("unit".into(), "mV".into());
        c.files.insert("table".into(), b.at("table.bin"));
    });
    assert_eq!(b.value(), 975.0);
    assert_eq!(b.open().unwrap().info().channels[0].unit.as_deref(), Some("mV"));
    // a value it can't take isn't handed over
    b.choose(|c| drop(c.settings.insert("gain".into(), "loud".into())));
    let e = b.open().err().unwrap();
    assert!(e.contains("its setting Gain: \"loud\" is not a number"), "{e}");
}

/// What a folder shares for a plugin counts over your own for its files, is a decode of its own only when the value
/// differs, and counts no more once you set the folder's aside.
#[test]
fn a_folders_shared_settings_win_until_you_set_them_aside() {
    let _g = REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
    let b = Bench::new();
    b.load();
    b.define("volts 1");
    b.choose(|c| drop(c.settings.insert("gain".into(), "3".into())));
    assert_eq!((b.value(), b.entries()), (150.0, 1));
    let tlm = b.at("data/.tlmbench");
    std::fs::create_dir_all(tlm.join("plugin-settings")).unwrap();
    let share = |s: &str| {
        let text = format!("schema = 1\nplugin = \"asking\"\n[settings]\n{s}\n");
        std::fs::write(tlm.join("plugin-settings/asking.toml"), text).unwrap();
    };
    share("gain = 5\nlabel = \" (theirs)\"");
    let rec = b.open().unwrap();
    assert_eq!((b.value(), b.entries()), (250.0, 2));
    assert_eq!(rec.info().channels[0].name, "volts", "a personal setting isn't taken from a folder");
    assert!(
        rec.info().notes.iter().any(|n| n.ends_with("from the folder's .tlmbench/: gain \"5\"")),
        "{:?}",
        rec.info()
    );
    share("gain = 3");
    assert_eq!((b.value(), b.entries()), (150.0, 2), "your own value, whoever set it: the decode there is");
    share("gain = 5");
    b.choose(|c| {
        c.settings.insert("gain".into(), "3".into());
        c.mine = vec![tlm.clone()];
    });
    assert_eq!(b.value(), 150.0);
}

#[test]
fn a_file_its_plugin_cant_open_isnt_asked_to_be_described() {
    let _g = REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
    let b = Bench::new();
    let form = |f: &Path| tlmbench_decode::needs_descriptor(f, &b.at("cache"));
    tlmbench_decode::plugin::set_plugins(Vec::new());
    assert!(form(&b.file), "nothing claims it");
    b.load();
    // no definition: it doesn't open, and its plugin's reason is what helps
    assert!(b.open().is_err() && !form(&b.file));
    let other = b.at("data/other.bin");
    std::fs::write(&other, [0u8, 159, 1, 200, 0, 3]).unwrap();
    assert!(form(&other));
    std::fs::write(&other, "a,b\n1,2\n").unwrap();
    assert!(!form(&other), "text isn't binary");
}

#[test]
fn stats_and_the_zoomed_out_view_are_of_the_new_decode() {
    let _g = REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
    let b = Bench::new();
    b.load();
    // the pyramid is kept per decode: with the same rows and channels, only the values tell the two apart
    let highest = || {
        let o = Store::new(Some(&b.at("cache"))).open(&b.file, None).unwrap();
        o.build(&mut |_, _| {}).unwrap();
        let i = o.recording().info().clone();
        let (t0, t1) = (i.t_first.unwrap(), i.t_last.unwrap() + 1);
        let vp = Viewport { t0, t1, width_px: 40, raw_max: 0 };
        let most = |p| o.views(&[0], vp, &[4.0], p)[0].trace.y.iter().copied().fold(f32::MIN, f32::max);
        (o.stats(&[0], t0, t1).unwrap()[0].max.unwrap().0, most(Precision::Coarse), most(Precision::Exact))
    };
    b.define("volts 1");
    assert_eq!(highest(), (99.0, 99.0, 99.0));
    // turned over, so the highest samples are other ones too
    b.define("volts -2");
    assert_eq!(highest(), (0.0, 0.0, 0.0));
}

#[test]
fn a_folders_plugin_gets_no_choice_made_for_yours() {
    let _g = REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
    let b = Bench::new();
    b.define("volts 1");
    b.choose(|c| drop(c.settings.insert("gain".into(), "3".into())));
    // the same plugin from a trusted folder, which also brings a settings.toml: neither is read for it
    let shared = b.at("data/.tlmbench/plugins");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::rename(b.at("plugins/asking.wasm"), shared.join("asking.wasm")).unwrap();
    std::fs::write(shared.join(choices::FILE), "[asking]\nsettings = { gain = \"7\" }\n").unwrap();
    let own = b.at("plugins");
    let trusted = [shared.to_string_lossy().into_owned()];
    let load = || install(Some(&own), std::slice::from_ref(&shared), &trusted, &[]).found.remove(0);
    let f = load();
    assert_eq!((f.status, b.value()), (Status::Loaded, 50.0));
    let mut c = Choice::default();
    c.settings.insert("gain".into(), "2".into());
    choices::write(&own, &f.choice_key, c).unwrap();
    assert_eq!(load().choice.settings["gain"], "2");
    assert_eq!(b.value(), 100.0, "what you choose for the folder's plugin is its own");
}

#[test]
fn a_descriptor_hands_its_companion_file_to_the_example_plugin() {
    let _g = REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let wasm = common::build("../examples/decoders/payload-messages", "payload_messages.wasm");
    let p = tlmbench_plugin::WasmPayload::load(&wasm).unwrap();
    tlmbench_decode::payload::set_payload_plugins(vec![Arc::new(p)]);
    let t = tempfile::tempdir().unwrap();
    // a message in two packets, framed as the example's descriptor says
    let desc = std::fs::read_to_string(root.join("examples/decoders/descriptor/bench-messages.toml")).unwrap();
    let d = tlmbench_decode::descriptor::Descriptor::parse(&desc).unwrap();
    let whole = [&0x0101u16.to_le_bytes()[..], &7u64.to_le_bytes(), &400u16.to_le_bytes(), &[0, 0]].concat();
    let mut data = Vec::new();
    for (k, piece) in whole.chunks(7).enumerate() {
        let payload = [&[k as u8, 2], piece].concat();
        let head = [0xD5, 0xC8, 0, 0, 1, 0, 0, 0];
        data.extend(
            tlmbench_decode::packets::encode_packet(d.packets.as_ref().unwrap(), false, &head, &payload).unwrap(),
        );
    }
    let (file, toml) = (t.path().join("a.msg"), t.path().join("layouts/bench.toml"));
    std::fs::create_dir(t.path().join("layouts")).unwrap();
    std::fs::write(&file, data).unwrap();
    std::fs::write(&toml, desc).unwrap();
    let define = |at: &str, scale: &str| {
        let gps = "MESSAGE 0x0103 GPS\n  FIELD alt f32 0 1 0 m\n";
        let text = format!("MESSAGE 0x0101 ENGINE\n  FIELD rpm u16 0 {scale} 0 rpm\n{gps}");
        std::fs::write(t.path().join(at), text).unwrap();
    };
    let opts = OpenOptions { descriptor: Some(toml), cache_dir: Some(t.path().join("cache")), ..Default::default() };
    let rpm = || open(&file, &opts).map(|r| r.value_at(0, 0, &Held::default())).map_err(|e| e.to_string());
    assert!(rpm().unwrap_err().contains("messages: it needs the companion file \"*.msgdef\""));
    define("layouts/v1.msgdef", "0.25");
    assert_eq!(rpm().unwrap(), 100.0, "beside the descriptor");
    define("v2.msgdef", "0.5");
    assert_eq!(rpm().unwrap(), 200.0, "the recording's own comes first");
}

#[test]
fn plugins_built_before_ask_for_nothing_and_import_nothing_new() {
    for (name, wasm) in [("template-decoder", "my_decoder.wasm"), ("template-payload", "my_payload.wasm")] {
        let path = common::build(name, wasm);
        let bytes = std::fs::read(&path).unwrap();
        let has = |n: &[u8]| bytes.windows(n.len()).any(|w| w == n);
        assert!(!has(b"tlmbench:plugin/files@"), "{name} would not load in 1.0");
        assert!(!has(b"tlmbench:plugin/settings@"), "{name} would not load in 1.0");
    }
    let d = tlmbench_plugin::WasmDecoder::load(&common::build("template-decoder", "my_decoder.wasm")).unwrap();
    assert!(d.needs().is_empty());
}
