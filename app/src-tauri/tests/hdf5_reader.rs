//! The app's own executable is the process that reads its HDF5 files (`tlmbench_decode::reader`; what the reader does is
//! tested in `cli/tests/hdf5_reader.rs`): started as the reader it answers and ends, with no window.

use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn the_apps_executable_is_its_own_hdf5_reader() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("not.h5");
    std::fs::write(&file, "not HDF5").unwrap();
    let ask = |version: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_tlmbench-app"))
            .arg("__read-hdf5")
            .arg(&file)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        writeln!(stdin, r#"{{"version":"{version}","mat":false,"profile":null}}"#).unwrap();
        // kept open until the answer is in, as the app does
        let mut answer = String::new();
        std::io::Read::read_to_string(&mut child.stdout.take().unwrap(), &mut answer).unwrap();
        drop(stdin);
        (child.wait().unwrap().code(), answer)
    };
    let (code, answer) = ask(env!("CARGO_PKG_VERSION"));
    assert_eq!(code, Some(0));
    assert!(answer.starts_with(r#"{"Format":"#) && answer.contains("HDF5: "), "{answer}");
    assert_eq!(ask("0.0.1"), (Some(72), String::new()));
}
