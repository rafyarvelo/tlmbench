//! Builds the plugin crates under `plugins/` for the tests (they need the wasm32-wasip2 target, which
//! rust-toolchain.toml installs). Each crate has a target folder of its own, so this never touches the workspace's.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

static BUILDING: Mutex<()> = Mutex::new(());

/// Builds the plugin and returns a copy of `artifact` (relative to its folder) of this process's own. nextest runs each
/// test in a process of its own, and another process's `cargo build`, even one with nothing to do, may link the
/// output again while this one loads it ("no such file" from dlopen, Dec 14): a lock file shared by the processes
/// keeps builds and copies apart, and the copy is never touched again.
fn built(name: &str, extra: &[&str], artifact: &str) -> PathBuf {
    let _g = BUILDING.lock().unwrap_or_else(|e| e.into_inner());
    // an example's name is a path
    let key = name.replace(['/', '.'], "-");
    let lock =
        std::fs::File::create(std::env::temp_dir().join(format!("tlmbench-tests-{key}.lock"))).expect("lock file");
    lock.lock().expect("lock");
    let from = run(name, extra).join(artifact);
    let dir = std::env::temp_dir().join(format!("tlmbench-tests-{}", std::process::id())).join(&key);
    std::fs::create_dir_all(&dir).expect("a folder for the copies");
    let to = dir.join(Path::new(artifact).file_name().expect("a file name"));
    std::fs::copy(&from, &to).unwrap_or_else(|e| panic!("copying {}: {e}", from.display()));
    to
}

fn run(name: &str, extra: &[&str]) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins").join(name);
    let out = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .args(["build", "--release", "--quiet"])
        .args(extra)
        .current_dir(&dir)
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("RUSTFLAGS")
        .env_remove("RUSTC_WRAPPER") // `just coverage`'s: it measures by crate name, and a plugin may share one with a test
        .output()
        .expect("cargo runs");
    assert!(out.status.success(), "building {name}: {}", String::from_utf8_lossy(&out.stderr));
    dir
}

/// A WASM plugin: `plugins/<name>/target/wasm32-wasip2/release/<wasm>`.
pub fn build(name: &str, wasm: &str) -> PathBuf {
    built(name, &["--target", "wasm32-wasip2"], &format!("target/wasm32-wasip2/release/{wasm}"))
}

/// A native plugin for this machine: `plugins/<name>/target/release/<lib>`.
pub fn build_native(name: &str, lib: &str) -> PathBuf {
    let file = format!("{}{lib}{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
    built(name, &[], &format!("target/release/{file}"))
}
