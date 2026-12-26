//! `tlmbench plugins` listings and `--check` for each kind of plugin (R6c.3).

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

fn out_of(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err_of(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

#[test]
fn a_plugins_folder_with_nothing_in_it_says_where_to_put_plugins() {
    let dir = tempfile::tempdir().unwrap();
    let o = tlmbench(&["plugins", "--plugins", s(dir.path())]);
    assert!(o.status.success(), "{}", err_of(&o));
    assert_eq!(out_of(&o).trim(), format!("No plugins. Put .wasm files in {}", dir.path().display()));
}

#[test]
fn the_list_names_each_kind_what_failed_and_which_plugins_came_from_a_config_folder() {
    let dir = tempfile::tempdir().unwrap();
    let (own, config) = (dir.path().join("own"), dir.path().join("shared/.tlmbench"));
    std::fs::create_dir_all(&own).unwrap();
    std::fs::create_dir_all(config.join("plugins")).unwrap();
    std::fs::copy(build("template-decoder", "my_decoder.wasm"), own.join("my_decoder.wasm")).unwrap();
    std::fs::copy(build("template-estimator", "my_estimator.wasm"), own.join("my_estimator.wasm")).unwrap();
    std::fs::copy(build("template-payload", "my_payload.wasm"), config.join("plugins/my_payload.wasm")).unwrap();
    std::fs::write(own.join("junk.wasm"), b"not a component").unwrap();
    let o = tlmbench(&["plugins", "--plugins", s(&own), "--config", s(&config)]);
    assert!(o.status.success(), "{}", err_of(&o));
    let t = out_of(&o);
    let row =
        |file: &str| t.lines().find(|l| l.starts_with(file)).unwrap_or_else(|| panic!("{file} in {t}")).to_owned();
    let cols = |l: &str| l.split_whitespace().take(5).map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(cols(&row("my_decoder.wasm")), ["my_decoder.wasm", "0.1.0", "wasm", "decoder", "loaded"]);
    assert_eq!(cols(&row("my_estimator.wasm")), ["my_estimator.wasm", "0.1.0", "wasm", "alignment", "loaded"]);
    assert!(row("my_payload.wasm").contains(" payload ") && row("my_payload.wasm").ends_with("[from --config]"), "{t}");
    let junk = row("junk.wasm");
    assert!(junk.contains(" ? ") && junk.contains("failed: ") && junk.contains("not a plugin component"), "{junk}");
    let j: serde_json::Value =
        serde_json::from_slice(&tlmbench(&["plugins", "--json", "--plugins", s(&own), "--config", s(&config)]).stdout)
            .unwrap();
    let shared = j.as_array().unwrap().iter().find(|x| x["file"] == "my_payload.wasm").unwrap();
    assert_eq!(
        (shared["shared"].as_bool(), shared["kind"].as_str(), shared["status"]["state"].as_str()),
        (Some(true), Some("payload"), Some("loaded"))
    );
}

#[test]
fn check_of_an_estimator_names_it_as_an_alignment_plugin_and_has_no_file_to_decode() {
    let wasm = build("template-estimator", "my_estimator.wasm");
    let o = tlmbench(&["plugins", "--check", s(&wasm)]);
    assert!(o.status.success(), "{}", err_of(&o));
    let t = out_of(&o);
    assert_eq!(
        t.lines().collect::<Vec<_>>(),
        [
            format!("peak 0.1.0 (alignment), {}", wasm.display()).as_str(),
            "  Lines files up on the moment a channel peaks"
        ]
    );
}

#[test]
fn check_of_a_decoder_without_a_file_asks_for_one_and_with_an_empty_one_finds_no_samples() {
    let dir = tempfile::tempdir().unwrap();
    let wasm = build("template-decoder", "my_decoder.wasm");
    let t = out_of(&tlmbench(&["plugins", "--check", s(&wasm)]));
    assert!(t.contains("demo 0.1.0 (decoder), ") && t.contains("  Give a file to see what it decodes.\n"), "{t}");
    // a DEMO file with a header and no records
    let mut empty = b"DEMO".to_vec();
    empty.extend(0u32.to_le_bytes());
    let f = dir.path().join("empty.demo");
    std::fs::write(&f, empty).unwrap();
    let o = tlmbench(&["plugins", "--check", s(&wasm), s(&f), "--cache", s(&dir.path().join("cache"))]);
    assert!(o.status.success(), "{}", err_of(&o));
    let t = out_of(&o);
    assert!(t.contains("claims this file: by name yes, by sniff yes") && t.contains("decoded 0 samples in "), "{t}");
    assert!(t.trim_end().ends_with("  no samples"), "{t}");
    // a file the plugin doesn't read
    let bad = dir.path().join("bad.demo");
    std::fs::write(&bad, b"NOPE and more bytes").unwrap();
    let o = tlmbench(&["plugins", "--check", s(&wasm), s(&bad), "--cache", s(&dir.path().join("cache"))]);
    assert_eq!(o.status.code(), Some(2));
    assert!(out_of(&o).contains("claims this file: by name yes, by sniff no"), "{}", out_of(&o));
    assert!(err_of(&o).contains("not a DEMO file"), "{}", err_of(&o));
}

const STATUS: &str = r#"
schema = 1
[packets]
sync = "EB90"
header_size = 6
length = { offset = 2, type = "u16" }
id = { offset = 4, type = "u8" }

[[packet_types]]
id = 2
name = "status"
plugin = "demo-payload"
params = { temp_scale = 0.5 }
"#;

#[test]
fn check_of_a_payload_plugin_asks_for_a_descriptor_and_with_one_lists_what_it_decodes() {
    use tlmbench_decode::descriptor::Descriptor;
    use tlmbench_decode::packets::encode_packet;
    let dir = tempfile::tempdir().unwrap();
    let wasm = build("template-payload", "my_payload.wasm");
    let t = out_of(&tlmbench(&["plugins", "--check", s(&wasm)]));
    assert!(
        t.contains("demo-payload 0.1.0 (payload), ") && t.contains("  The template's made-up status packets"),
        "{t}"
    );
    assert!(
        t.contains(
            "Give a file and the --descriptor that names it (plugin = \"demo-payload\") to see what it decodes."
        ),
        "{t}"
    );
    let d = Descriptor::parse(STATUS).unwrap();
    let p = d.packets.as_ref().unwrap();
    let mut data = Vec::new();
    for k in 0..20u64 {
        let mut payload = (k * 4000 + 500).to_le_bytes().to_vec();
        payload.extend(((k as u16) & 0x0f).to_le_bytes());
        payload.extend((100 + k as i16).to_le_bytes());
        data.extend(encode_packet(p, false, &[0, 0, 0, 0, 2, 0], &payload).unwrap());
    }
    let (bin, toml) = (dir.path().join("rover.bin"), dir.path().join("rover.toml"));
    std::fs::write(&bin, data).unwrap();
    std::fs::write(&toml, STATUS).unwrap();
    let cache = dir.path().join("cache");
    let o = tlmbench(&["plugins", "--check", s(&wasm), s(&bin), "--descriptor", s(&toml), "--cache", s(&cache)]);
    assert!(o.status.success(), "{}{}", out_of(&o), err_of(&o));
    let t = out_of(&o);
    assert!(t.contains("  decoded in ") && t.contains(" s (cached: a second run is instant)"), "{t}");
    assert!(t.contains("  status: 20 samples\n"), "{t}");
    assert!(t.contains("    channel mode ") && t.contains("    channel temp ") && t.contains("°C"), "{t}");
    assert!(t.contains("    time 500000 .. 76500000 ns\n"), "{t}");
    assert!(t.contains("    note: ") && t.contains("demo-payload"), "{t}");
    // a type name the descriptor doesn't have
    let o = tlmbench(&[
        "plugins",
        "--check",
        s(&wasm),
        s(&bin),
        "--descriptor",
        s(&toml),
        "--type",
        "nope",
        "--cache",
        s(&cache),
    ]);
    assert_eq!(o.status.code(), Some(2), "{}", err_of(&o));
}
