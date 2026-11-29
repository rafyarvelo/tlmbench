//! Golden output (D-test-04): `convert`, `check` and `derive` on the recordings in `tests/golden/flights`, compared
//! byte for byte with the files stored in `tests/golden/expected`. The Python bindings' tests compare with the same
//! files. After a change meant to alter the output, `TLMBENCH_BLESS=1 cargo nextest run --workspace golden` writes them
//! again; read the diff before committing it.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn golden() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

/// The command line, run in the folder of recordings so paths come out as the names given.
fn run(cache: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tlmbench"))
        .args(args)
        .arg("--cache")
        .arg(cache)
        .current_dir(golden().join("flights"))
        .env_remove("TLMBENCH_CACHE")
        .env("NO_COLOR", "1")
        .output()
        .unwrap()
}

fn ok(cache: &Path, args: &[&str]) -> Vec<u8> {
    let out = run(cache, args);
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

/// Compares `got` with the stored file `name` (or stores it, with `TLMBENCH_BLESS`); returns a mismatch to report.
fn same(name: &str, got: &[u8]) -> Option<String> {
    let path = golden().join("expected").join(name);
    if std::env::var_os("TLMBENCH_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, got).unwrap();
        return None;
    }
    let want = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e} (TLMBENCH_BLESS=1 writes it)", path.display()));
    if want == got {
        return None;
    }
    let at = want.iter().zip(got).position(|(a, b)| a != b).unwrap_or(want.len().min(got.len()));
    let show = |b: &[u8]| String::from_utf8_lossy(&b[at.saturating_sub(40)..(at + 40).min(b.len())]).into_owned();
    Some(format!(
        "{name}: differs at byte {at} of {} (got {} bytes)\n  want …{}…\n  got  …{}…",
        want.len(),
        got.len(),
        show(&want),
        show(got)
    ))
}

fn all_same(cases: Vec<(String, Vec<u8>)>) {
    let bad: Vec<String> = cases.iter().filter_map(|(n, b)| same(n, b)).collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn convert_matches_the_stored_files() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    let mut cases = Vec::new();
    for to in ["csv", "parquet"] {
        let out = tmp.path().join(to);
        ok(&cache, &["convert", "--to", to, "--out", out.to_str().unwrap(), "good.csv"]);
        for f in [format!("good.{to}"), "good.channels.csv".into()] {
            cases.push((format!("convert/{to}/{f}"), std::fs::read(out.join(&f)).unwrap()));
        }
    }
    // a channel picked by pattern, a span, and a derived column
    let out = tmp.path().join("some");
    let args = [
        "convert",
        "--to",
        "csv",
        "--out",
        out.to_str().unwrap(),
        "-c",
        "battery*,Power",
        "--from",
        "2",
        "--until",
        "4",
    ];
    ok(&cache, &[&args[..], &["--expr", "Power=battery_v * current_a", "bad.csv"]].concat());
    for f in ["bad.csv", "bad.channels.csv"] {
        cases.push((format!("convert/some/{f}"), std::fs::read(out.join(f)).unwrap()));
    }
    all_same(cases);
}

#[test]
fn check_matches_the_stored_report() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    let out = tmp.path().join("report");
    let o = run(
        &cache,
        &[
            "check",
            "good.csv",
            "bad.csv",
            "--set",
            "Acceptance",
            "--report",
            "junit,csv,json",
            "--out",
            out.to_str().unwrap(),
        ],
    );
    assert_eq!(o.status.code(), Some(2), "{}", String::from_utf8_lossy(&o.stderr));
    let mut cases = vec![("check/stdout.txt".to_string(), o.stdout), ("check/stderr.txt".to_string(), o.stderr)];
    for f in ["junit.xml", "results.csv", "results.json"] {
        cases.push((format!("check/{f}"), std::fs::read(out.join(f)).unwrap()));
    }
    all_same(cases);
}

#[test]
fn derive_matches_the_stored_output() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    all_same(vec![
        ("derive/power.csv".into(), ok(&cache, &["derive", "good.csv", "--expr", "battery_v * current_a"])),
        (
            "derive/span.csv".into(),
            ok(&cache, &["derive", "bad.csv", "--expr", "delta(battery_v)", "--from", "4.5", "--until", "10.5"]),
        ),
        ("derive/number.txt".into(), ok(&cache, &["derive", "bad.csv", "--expr", "max(current_a)"])),
    ]);
}
