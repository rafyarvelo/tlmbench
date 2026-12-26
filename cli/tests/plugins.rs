//! Plugins on the command line: `tlmbench plugins` lists them, and `info` and `convert` read a file only a plugin
//! decodes. Native plugins stay off until `--native-plugin` names them.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Builds a plugin crate under `plugins/` (needs the wasm32-wasip2 target, which rust-toolchain.toml installs).
fn build(name: &str, wasm: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins").join(name);
    let out = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .args(["build", "--release", "--target", "wasm32-wasip2", "--quiet"])
        .current_dir(&dir)
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("RUSTFLAGS")
        .env_remove("RUSTC_WRAPPER") // `just coverage`'s: it measures by crate name, and a plugin may share one with a test
        .output()
        .expect("cargo runs");
    assert!(out.status.success(), "building {name}: {}", String::from_utf8_lossy(&out.stderr));
    dir.join("target/wasm32-wasip2/release").join(wasm)
}

fn tlmbench(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tlmbench")).args(args).output().unwrap()
}

#[test]
fn a_wasm_decoder_in_the_plugins_folder_opens_its_files_and_is_listed() {
    let dir = tempfile::tempdir().unwrap();
    let plugins = dir.path().join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::copy(build("template-decoder", "my_decoder.wasm"), plugins.join("my_decoder.wasm")).unwrap();
    let gone = format!("libgone.{}", std::env::consts::DLL_EXTENSION);
    std::fs::write(plugins.join(&gone), b"never loaded").unwrap();
    let (p, cache) = (plugins.to_str().unwrap(), dir.path().join("cache"));
    let cache = cache.to_str().unwrap();

    // a DEMO file: 3 records of (µs, f32, i16)
    let mut bytes = b"DEMO".to_vec();
    bytes.extend(3u32.to_le_bytes());
    for i in 0..3u64 {
        bytes.extend((i * 500).to_le_bytes());
        bytes.extend((i as f32 + 0.5).to_le_bytes());
        bytes.extend((i as i16).to_le_bytes());
    }
    let file = dir.path().join("run.demo");
    std::fs::write(&file, bytes).unwrap();

    // without the plugin the file is unknown
    let none = tlmbench(&[
        "info",
        "--plugins",
        dir.path().join("nothing").to_str().unwrap(),
        "--cache",
        cache,
        file.to_str().unwrap(),
    ]);
    assert!(!none.status.success());

    let out = tlmbench(&["info", "--json", "--plugins", p, "--cache", cache, file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["format"], "demo (plugin)");
    assert_eq!(v["samples"], 3);
    assert_eq!(v["channels"][0]["name"], "volts");
    assert_eq!(v["duration_ns"], 1_000_000);

    let list = tlmbench(&["plugins", "--json", "--plugins", p]);
    assert!(list.status.success(), "{}", String::from_utf8_lossy(&list.stderr));
    let l: serde_json::Value = serde_json::from_slice(&list.stdout).unwrap();
    let by = |f: &str| l.as_array().unwrap().iter().find(|x| x["file"] == f).unwrap().clone();
    assert_eq!(
        (by("my_decoder.wasm")["tier"].as_str(), by("my_decoder.wasm")["version"].as_str()),
        (Some("wasm"), Some("0.1.0"))
    );
    assert_eq!(by("my_decoder.wasm")["status"]["state"], "loaded");
    assert_eq!(by("my_decoder.wasm")["files"], serde_json::json!(["*.demo"]), "the file patterns it opens");
    assert_eq!(by(&gone)["status"]["state"], "off");
    // the author's harness
    let c = tlmbench(&[
        "plugins",
        "--check",
        plugins.join("my_decoder.wasm").to_str().unwrap(),
        file.to_str().unwrap(),
        "--cache",
        cache,
    ]);
    let c = String::from_utf8_lossy(&c.stdout).to_string();
    assert!(
        c.contains("demo 0.1.0 (decoder)")
            && c.contains("by name yes, by sniff yes")
            && c.contains("decoded 3 samples"),
        "{c}"
    );
    assert!(c.contains("channel volts") && c.contains("channel status"), "{c}");
    let bad = tlmbench(&["plugins", "--check", file.to_str().unwrap()]);
    assert_eq!(bad.status.code(), Some(2), "a file that isn't a plugin");
    let text = String::from_utf8_lossy(&tlmbench(&["plugins", "--plugins", p]).stdout).to_string();
    assert!(text.contains("my_decoder.wasm") && text.contains("loaded") && text.contains("--native-plugin"), "{text}");
}

/// A plugin's own files and settings (owner, Dec 23): `--check` lists what it asks for; its definition is found beside the
/// recording (without it the file doesn't open, and the error says where it was looked for); `settings.toml` in the
/// `--plugins` folder counts; a changed definition is read at the next command, from the same cache.
#[test]
fn a_plugin_gets_the_files_and_settings_it_asks_for() {
    let dir = tempfile::tempdir().unwrap();
    let plugins = dir.path().join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::copy(build("test-asking", "asking.wasm"), plugins.join("asking.wasm")).unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let mut bytes = b"ASK1".to_vec();
    [10i16, 20, -30].iter().for_each(|v| bytes.extend(v.to_le_bytes()));
    let (file, def) = (data.join("run.ask"), data.join("run.askdef"));
    std::fs::write(&file, bytes).unwrap();
    let (p, cache) = (plugins.to_str().unwrap(), dir.path().join("cache"));
    let read = |sub: &[&str]| {
        let mut args = sub.to_vec();
        args.extend(["--plugins", p, "--cache", cache.to_str().unwrap(), file.to_str().unwrap()]);
        tlmbench(&args)
    };

    let wasm = plugins.join("asking.wasm");
    let asks = String::from_utf8_lossy(&tlmbench(&["plugins", "--check", wasm.to_str().unwrap()]).stdout).to_string();
    for want in ["file companion", "*.askdef", "optional, none chosen", "setting gain", "\"1\" (default)  Gain"] {
        assert!(asks.contains(want), "{want}: {asks}");
    }

    let none = read(&["info"]);
    let e = String::from_utf8_lossy(&none.stderr).to_string();
    assert_eq!(none.status.code(), Some(2), "{e}");
    assert!(e.contains("it needs the companion file \"*.askdef\"") && e.contains(data.to_str().unwrap()), "{e}");

    let info = || {
        let out = read(&["info", "--json"]);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
    };
    std::fs::write(&def, "volts 0.5").unwrap();
    let v = info();
    assert_eq!((&v["channels"][0]["name"], &v["channels"][0]["unit"]), (&"volts".into(), &"V".into()));
    assert!(v["notes"].to_string().contains("Read with run.askdef (9 bytes, content "), "{}", v["notes"]);

    std::fs::write(&def, "current 2").unwrap();
    std::fs::write(plugins.join("settings.toml"), "[asking]\nsettings = { unit = \"mV\", label = \" (bench)\" }\n")
        .unwrap();
    let v = info();
    assert_eq!((&v["channels"][0]["name"], &v["channels"][0]["unit"]), (&"current (bench)".into(), &"mV".into()));

    // the optional table is only ever chosen, here by a path from the plugins folder; `--check` says what counts
    std::fs::write(plugins.join("offset.bin"), 1000f64.to_le_bytes()).unwrap();
    std::fs::write(plugins.join("settings.toml"), "[asking]\nfiles = { table = \"offset.bin\" }\n").unwrap();
    let stats = String::from_utf8_lossy(&read(&["query", "stats"]).stdout).to_string();
    assert!(stats.contains("current,3,940,") && stats.contains(",1040,"), "{stats}");
    let asks = String::from_utf8_lossy(&tlmbench(&["plugins", "--check", wasm.to_str().unwrap()]).stdout).to_string();
    assert!(asks.contains("chosen: ") && asks.contains("offset.bin"), "{asks}");
    // what the folder shares for the plugin counts over it, and says so
    let shared = data.join(".tlmbench/plugin-settings");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(shared.join("asking.toml"), "schema = 1\nplugin = \"asking\"\nsettings = { gain = 10 }\n").unwrap();
    let v = info();
    assert!(v["notes"].to_string().contains("from the folder's .tlmbench/: gain"), "{}", v["notes"]);
    let stats = String::from_utf8_lossy(&read(&["query", "stats"]).stdout).to_string();
    assert!(stats.contains("current,3,400,") && stats.contains(",1400,"), "{stats}");
    // a settings file that doesn't parse: the plugin says so, rather than decode with other values
    std::fs::write(plugins.join("settings.toml"), "[asking\n").unwrap();
    let list = String::from_utf8_lossy(&tlmbench(&["plugins", "--plugins", p]).stdout).to_string();
    assert!(list.contains("failed") && list.contains("settings.toml"), "{list}");
}

/// `record --plugin` (owner, Dec 1): the CLI's Decode with. A DEMO stream over TCP, written in odd pieces, is recorded
/// raw to `source-1.demo` (the plugin's own extension), its records decoded by the plugin as they come; a name no
/// plugin has is refused with the decoders there are.
#[test]
fn record_with_a_plugin_records_the_stream_raw_and_decodes_it() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let plugins = dir.path().join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::copy(build("template-decoder", "my_decoder.wasm"), plugins.join("my_decoder.wasm")).unwrap();
    let mut sent = b"DEMO".to_vec();
    sent.extend(u32::MAX.to_le_bytes()); // still being written
    for i in 0..500u64 {
        sent.extend((i * 1000).to_le_bytes());
        sent.extend((i as f32 * 0.5).to_le_bytes());
        sent.extend((i as i16).to_le_bytes());
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let data = sent.clone();
    let server = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        for part in data.chunks(333) {
            s.write_all(part).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    });
    let out_dir = dir.path().join("sessions");
    let url = format!("tcp://127.0.0.1:{port}");
    let (p, o) = (plugins.to_str().unwrap(), out_dir.to_str().unwrap());
    let r = tlmbench(&["record", &url, "--plugin", "demo", "--plugins", p, "--out", o, "--seconds", "30", "--json"]);
    server.join().unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    let v: serde_json::Value = serde_json::from_slice(&r.stdout).unwrap();
    let file = PathBuf::from(v["file"].as_str().unwrap());
    assert_eq!(file.file_name().unwrap(), "source-1.demo");
    assert_eq!(std::fs::read(&file).unwrap(), sent, "the bytes as received");
    assert_eq!(v["health"]["records_written"], 500, "{v}");

    let bad = tlmbench(&["record", &url, "--plugin", "nope", "--plugins", p, "--out", o]);
    assert!(!bad.status.success());
    let e = String::from_utf8_lossy(&bad.stderr);
    assert!(e.contains("no decoder plugin called \"nope\" (decoders found: demo)"), "{e}");
}
