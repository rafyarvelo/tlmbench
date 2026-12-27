//! HDF5 files are read by a second process of the program (`tlmbench_decode::reader`): what a file does to the HDF5
//! library happens there. Each failure here is a real one, in a real reader started by the real `tlmbench`; the ones no
//! harmless file can cause are asked for with `TLMBENCH_READER_FAULT`, which only a debug build knows.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_tlmbench");

struct Bench {
    dir: tempfile::TempDir,
}

impl Bench {
    /// A folder with `good.h5` (`time`, `v`) and `good.csv` in `data/`, and room for a cache.
    fn new() -> Self {
        Self::at(tempfile::tempdir().unwrap())
    }

    fn at(dir: tempfile::TempDir) -> Self {
        std::fs::create_dir(dir.path().join("data")).unwrap();
        let b = Self { dir };
        let f = hdf5::File::create(b.data("good.h5")).unwrap();
        let t: Vec<f64> = (0..100).map(|i| f64::from(i) * 0.5).collect();
        f.new_dataset_builder().with_data(&t).create("time").unwrap();
        f.new_dataset_builder().with_data(&t).create("v").unwrap();
        std::fs::write(b.data("good.csv"), "time,v\n0,1\n1,2\n").unwrap();
        b
    }

    fn data(&self, name: &str) -> PathBuf {
        self.dir.path().join("data").join(name)
    }

    fn cache(&self) -> PathBuf {
        self.dir.path().join("cache")
    }

    fn command(&self, args: &[&str], files: &[&Path], env: &[(&str, &str)]) -> Command {
        let mut c = Command::new(BIN);
        c.args(args).args(files).arg("--cache").arg(self.cache()).envs(env.iter().copied());
        // the library leaves a file it writes open to programs started meanwhile (by a test beside this one), with its lock
        c.env("HDF5_USE_FILE_LOCKING", "FALSE");
        c
    }

    fn run(&self, args: &[&str], files: &[&Path], env: &[(&str, &str)]) -> Output {
        self.command(args, files, env).output().unwrap()
    }

    /// Everything in the cache's `hdf5` folder.
    fn entries(&self) -> Vec<PathBuf> {
        let dir = std::fs::read_dir(self.cache().join("hdf5"));
        dir.into_iter().flatten().map(|e| e.unwrap().path()).collect()
    }
}

/// A folder where people keep files: on macOS that is what is out of the reader's reach, so one in the home folder, not
/// the temporary one.
fn among_peoples_files() -> tempfile::TempDir {
    let home = std::env::var_os("HOME").filter(|_| cfg!(target_os = "macos"));
    home.map_or_else(tempfile::tempdir, tempfile::tempdir_in).unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// Whatever ends the reader, the file is an error that names it and says why, nothing of it stays in the cache, and the
/// files after it on the same command line are read; the same file opens once the reader is well again.
#[test]
fn a_reader_that_fails_fails_its_file_and_nothing_else() {
    let b = Bench::new();
    let (h5, csv) = (b.data("good.h5"), b.data("good.csv"));
    let stopped = "the HDF5 library stopped while reading it";
    for (fault, why) in [
        ("segfault", stopped),
        ("abort", stopped),
        ("overflow", stopped),
        ("panic", stopped),
        ("silent", "the reader's answer can't be read"),
        ("garbage", "the reader's answer can't be read"),
        ("spin", "gave up reading it"),
    ] {
        let env = [("TLMBENCH_READER_FAULT", fault), ("TLMBENCH_READER_SECONDS", "1")];
        let o = b.run(&["info"], &[&h5, &csv], &env);
        let (out, err) = (text(&o.stdout), text(&o.stderr));
        assert_eq!(o.status.code(), Some(2), "{fault}: {err}");
        assert!(err.contains("good.h5: HDF5: ") && err.contains(why), "{fault}: {err}");
        assert!(out.contains("good.csv") && out.contains("Samples   2"), "{fault}: {out}");
        assert!(b.entries().is_empty(), "{fault} left {:?}", b.entries());
        // the import dialog's reading goes the same way
        let o = b.run(&["inspect"], &[&h5], &env);
        assert!(!o.status.success() && text(&o.stderr).contains(why), "{fault}: {}", text(&o.stderr));
    }
    let o = b.run(&["info"], &[&h5], &[]);
    assert!(o.status.success() && text(&o.stdout).contains("Samples   100"), "{}", text(&o.stderr));
    assert_eq!(b.entries().len(), 1);
}

/// What the import dialog shows comes from the reader whole: names, units, lengths, and first values that JSON has no
/// word for.
#[test]
fn an_inspection_crosses_whole() {
    let b = Bench::new();
    let path = b.data("odd.h5");
    let f = hdf5::File::create(&path).unwrap();
    f.new_dataset_builder().with_data(&[0.0f64, 0.5, 1.0]).create("time [ms]").unwrap();
    f.new_dataset_builder().with_data(&[f64::NAN, f64::NEG_INFINITY, 0.1]).create("v").unwrap();
    f.new_dataset_builder().with_data(&[7u8]).create("gain").unwrap();
    f.close().unwrap();
    let o = b.run(&["inspect"], &[&path], &[]);
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {}", text(&o.stderr)));
    let col = |name: &str| v["columns"].as_array().unwrap().iter().position(|c| c["name"] == name).unwrap();
    let (time, odd, gain) = (col("time"), col("v"), col("gain"));
    assert_eq!((&v["columns"][time]["unit"], &v["columns"][gain]["len"]), (&"ms".into(), &1.into()));
    let first: Vec<&str> = (0..3).map(|r| v["preview"][r][odd].as_str().unwrap()).collect();
    assert_eq!(first, ["NaN", "-inf", "0.1"]);
    assert_eq!((v["rate_hz"].as_f64(), v["format"].as_str()), (Some(2000.0), Some("HDF5")));
}

/// A file that isn't HDF5 after its first bytes is an error in the library's words, from the dialog's reading as from
/// opening.
#[test]
fn a_file_the_library_refuses_says_why() {
    let b = Bench::new();
    let path = b.data("cut.h5");
    std::fs::write(&path, &std::fs::read(b.data("good.h5")).unwrap()[..200]).unwrap();
    for args in [["info"], ["inspect"]] {
        let o = b.run(&args, &[&path], &[]);
        assert!(!o.status.success() && text(&o.stderr).contains("cut.h5: HDF5: H5Fopen()"), "{}", text(&o.stderr));
    }
}

/// Damage inside an array's data, in a file whose structure is whole: the open fails with the library's reason, instead of
/// showing other values.
#[test]
fn damaged_values_are_an_error_not_other_values() {
    let b = Bench::new();
    let path = b.data("hurt.h5");
    let f = hdf5::File::create(&path).unwrap();
    f.new_dataset_builder().deflate(6).with_data(&[3.0f64; 1000]).chunk(1000).create("v").unwrap();
    f.close().unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    // zlib's two-byte header at level 6, then the data
    let at = bytes.windows(2).rposition(|w| w == [0x78, 0x9C]).expect("the compressed values");
    bytes[at + 2..at + 8].fill(0xFF);
    std::fs::write(&path, bytes).unwrap();
    let o = b.run(&["info"], &[&path], &[]);
    assert!(text(&o.stderr).contains("hurt.h5: HDF5: H5Dread()"), "{}{}", text(&o.stdout), text(&o.stderr));
    assert!(b.entries().is_empty(), "{:?}", b.entries());
}

/// An array compressed in a way the library doesn't have (SZIP, Blosc, LZF…) names itself and says what to do; the library
/// doesn't go looking for native code to read it with.
#[test]
fn an_unknown_compression_says_what_to_do() {
    let b = Bench::new();
    let path = b.data("szip.h5");
    // the library's oldest format: the newer ones have a checksum over what is changed below
    let f = hdf5::File::with_options().with_fapl(|p| p.libver_earliest()).create(&path).unwrap();
    f.new_dataset_builder().deflate(6).with_data(&[3.0f64; 1000]).chunk(500).create("v").unwrap();
    f.close().unwrap();
    // in the file: the filter's number (1 is gzip, 4 is SZIP), three more 16-bit words, its name
    let mut bytes = std::fs::read(&path).unwrap();
    let at = bytes.windows(8).position(|w| w == b"deflate\0").expect("the filter in the file") - 8;
    assert_eq!(bytes[at..at + 2], [1, 0]);
    bytes[at] = 4;
    std::fs::write(&path, bytes).unwrap();
    let o = b.run(&["info"], &[&path], &[]);
    let why = "HDF5: v is compressed in a way TelemetryBench doesn't read. Save it with gzip.";
    assert!(text(&o.stderr).contains(why), "{}", text(&o.stderr));
}

/// A harmless file of a few KB that says it holds 35 trillion values: no memory holds them, which ended the whole
/// program in 1.0.1.
#[test]
fn a_file_larger_than_any_memory_fails_alone() {
    let b = Bench::new();
    let path = b.data("vast.h5");
    let f = hdf5::File::create(&path).unwrap();
    for name in ["time", "v"] {
        f.new_dataset::<f64>().chunk(1024).shape(1usize << 45).create(name).unwrap();
    }
    f.close().unwrap();
    assert!(std::fs::metadata(&path).unwrap().len() < 100_000);
    let o = b.run(&["info"], &[&path, &b.data("good.h5")], &[]);
    let (out, err) = (text(&o.stdout), text(&o.stderr));
    assert_eq!(o.status.code(), Some(2), "{err}");
    assert!(err.contains("vast.h5: HDF5: ") && err.contains("needs more memory than this computer has"), "{err}");
    assert!(out.contains("Samples   100"), "{out}");
}

/// What a reader taken over by a file could still reach: the file and the cache entry it fills. Nothing on the network,
/// no other program, no file elsewhere, nothing written beside the data.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn the_reader_reaches_the_file_and_its_cache_entry_only() {
    let b = Bench::new();
    let outside = among_peoples_files();
    std::fs::write(outside.path().join("there"), b"private").unwrap();
    let env = [("TLMBENCH_READER_FAULT", "escape"), ("TLMBENCH_READER_OUTSIDE", outside.path().to_str().unwrap())];
    let o = b.run(&["info"], &[&b.data("good.h5")], &env);
    assert_eq!(text(&o.stderr).trim(), "tlmbench: reader: can still: read the file, write the entry");
    assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 1);
    assert_eq!(std::fs::read_dir(b.dir.path().join("data")).unwrap().count(), 2);
}

/// Nor can it have the system open an app for it, which would run without the reader's limits. The app is a script that
/// leaves a file, and lies where the reader may read; asked before the limits are taken, the system opens it.
#[cfg(target_os = "macos")]
#[test]
fn the_reader_cannot_have_an_app_opened() {
    use std::os::unix::fs::PermissionsExt;
    let b = Bench::new();
    let ask = |name: &str, fault: &str| {
        let opened = b.data(&format!("{name} was opened"));
        let app = b.data(&format!("{name}.app"));
        let contents = app.join("Contents");
        std::fs::create_dir_all(contents.join("MacOS")).unwrap();
        let info = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>\
             <key>CFBundleExecutable</key><string>run</string><key>CFBundlePackageType</key><string>APPL</string>\
             <key>CFBundleIdentifier</key><string>dev.tlmbench.test.{name}</string>\
             <key>LSUIElement</key><true/></dict></plist>"
        );
        std::fs::write(contents.join("Info.plist"), info).unwrap();
        let run = contents.join("MacOS/run");
        std::fs::write(&run, format!("#!/bin/sh\ntouch '{}'\n", opened.display())).unwrap();
        std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
        let env = [("TLMBENCH_READER_FAULT", fault), ("TLMBENCH_READER_APP", app.to_str().unwrap())];
        let o = b.run(&["info"], &[&b.data("good.h5")], &env);
        (text(&o.stderr), opened)
    };
    let within = |seconds: u64, file: &Path| {
        let started = std::time::Instant::now();
        while !file.exists() && started.elapsed().as_secs() < seconds {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        file.exists()
    };
    let (said, opened) = ask("free", "open an app first");
    assert!(said.contains("the system said 0"), "{said}");
    assert!(within(30, &opened), "the app runs when nothing is given up");
    let (said, opened) = ask("confined", "open an app");
    assert!(said.contains("the system said ") && !said.contains("the system said 0"), "{said}");
    assert!(!within(3, &opened), "the app ran");
}

/// A recording that links to a dataset in another file of its folder still reads it, also when it is opened through a
/// link to it from somewhere else.
#[test]
fn a_link_to_a_file_in_the_same_folder_is_read() {
    let b = Bench::new();
    let path = b.data("main.h5");
    let f = hdf5::File::create(&path).unwrap();
    f.link_external("good.h5", "/time", "time").unwrap();
    f.link_external("good.h5", "/v", "linked").unwrap();
    f.close().unwrap();
    #[cfg(unix)]
    let ways = {
        let elsewhere = b.dir.path().join("elsewhere.h5");
        std::os::unix::fs::symlink(&path, &elsewhere).unwrap();
        [path, elsewhere]
    };
    #[cfg(not(unix))]
    let ways = [path];
    for p in &ways {
        let o = b.run(&["info"], &[p], &[]);
        assert!(text(&o.stdout).contains("linked"), "{p:?}: {}{}", text(&o.stdout), text(&o.stderr));
        let _ = std::fs::remove_dir_all(b.cache());
    }
}

/// A recording whose values are in a file elsewhere, where the reader may not look, says so and is never shown as zeros;
/// skipped, the rest opens, and the values are read once the file has moved to the recording's folder. (On Windows the reader
/// may look anywhere, so there they are read.)
#[test]
fn values_in_a_file_elsewhere_are_never_zeros() {
    let b = Bench::at(among_peoples_files());
    std::fs::create_dir(b.dir.path().join("raw")).unwrap();
    let away = b.dir.path().join("raw/src.h5");
    std::fs::copy(b.data("good.h5"), &away).unwrap();
    let path = b.data("main.h5");
    let stats = |env: &[(&str, &str)]| {
        let o = b.run(&["query", "stats"], &[&path], env);
        (text(&o.stdout), text(&o.stderr))
    };
    for from in ["../raw/src.h5", away.to_str().unwrap()] {
        let f = hdf5::File::create(&path).unwrap();
        f.link_external("good.h5", "/time", "time").unwrap();
        let v = f.new_dataset_builder().empty::<f64>().shape(100);
        v.virtual_map(from, "/v", 100, 0..100, 100, 0..100).create("v").unwrap();
        f.close().unwrap();
        let (out, err) = stats(&[]);
        if cfg!(windows) {
            assert!(out.contains("v,100,0,0,49.5"), "{out}{err}");
            continue;
        }
        let why = format!(
            "main.h5: HDF5: v takes its values from {from}, which is outside this file's folder, where TelemetryBench \
             doesn't read. To open the rest, skip it in the import settings."
        );
        assert!(err.contains(&why) && !out.contains("v,100"), "{out}{err}");
        assert!(b.entries().is_empty(), "{:?}", b.entries());
    }
    // as the message says
    let skip = b.dir.path().join("skip.json");
    std::fs::write(&skip, r#"{"columns":[{"source":"v","kind":"skip"}]}"#).unwrap();
    let o = b.run(&["query", "stats", "--profile", skip.to_str().unwrap()], &[&path], &[]);
    let out = text(&o.stdout);
    assert!(out.contains("time,100,0,0,49.5") && !out.contains("v,100"), "{out}{}", text(&o.stderr));
    // below the recording's folder, where HDF5's own setting says to look: then beside it, where the library looks by itself
    std::fs::create_dir(b.data("parts")).unwrap();
    std::fs::rename(&away, b.data("parts/src.h5")).unwrap();
    for parts in ["${ORIGIN}/parts", b.data("parts").to_str().unwrap()] {
        let (out, err) = stats(&[("HDF5_VDS_PREFIX", parts)]);
        assert!(out.contains("v,100,0,0,49.5"), "{out}{err}");
        std::fs::remove_dir_all(b.cache()).unwrap();
    }
    std::fs::rename(b.data("parts/src.h5"), b.data("src.h5")).unwrap();
    let (out, err) = stats(&[]);
    assert!(out.contains("v,100,0,0,49.5"), "{out}{err}");
}

/// Two days' folders with files of the same names, and a recording that names the other day's by its whole path: the
/// reader may not open that one, and its own day's is not taken for it, for a virtual array and for a link. Once the
/// other day's folder is gone, the one beside the recording is where the library looks. (On Windows the right one is
/// read.)
#[test]
fn a_file_of_the_same_name_is_not_taken_for_the_right_one() {
    let b = Bench::at(among_peoples_files());
    let day0 = b.dir.path().join("day0");
    std::fs::create_dir(&day0).unwrap();
    std::fs::copy(b.data("good.h5"), day0.join("raw.h5")).unwrap();
    let f = hdf5::File::create(b.data("raw.h5")).unwrap();
    f.new_dataset_builder().with_data(&[-7.0f64; 100]).create("v").unwrap();
    f.close().unwrap();
    let right = day0.join("raw.h5").to_string_lossy().into_owned();
    let (array, link) = (b.data("array.h5"), b.data("link.h5"));
    for path in [&array, &link] {
        std::fs::copy(b.data("good.h5"), path).unwrap();
        let f = hdf5::File::append(path).unwrap();
        if path == &array {
            let far = f.new_dataset_builder().empty::<f64>().shape(100);
            far.virtual_map(&right, "/v", 100, 0..100, 100, 0..100).create("far").unwrap();
        } else {
            f.link_external(&right, "/v", "far").unwrap();
        }
        f.close().unwrap();
    }
    let run = |args: &[&str], path: &Path| {
        let o = b.run(args, &[path], &[]);
        (text(&o.stdout), text(&o.stderr))
    };
    let why = format!("{right}, which is outside this file's folder, where TelemetryBench doesn't read");
    let (out, err) = run(&["query", "stats"], &array);
    if cfg!(windows) {
        assert!(out.contains("far,100,0,0,49.5"), "{out}{err}");
    } else {
        assert!(err.contains(&format!("far takes its values from {why}")) && !out.contains("far"), "{out}{err}");
        assert!(b.entries().is_empty(), "{:?}", b.entries());
    }
    let (out, err) = run(&["query", "stats"], &link);
    assert!(out.contains("v,100,0,0,49.5") && out.contains("far,") == cfg!(windows), "{out}{err}");
    let (out, err) = run(&["info"], &link);
    assert!(out.contains(&format!("far (a link to {why})")) != cfg!(windows), "{out}{err}");

    std::fs::remove_dir_all(b.cache()).unwrap();
    std::fs::remove_dir_all(&day0).unwrap();
    for path in [&array, &link] {
        let (out, err) = run(&["query", "stats"], path);
        assert!(out.contains("far,100,-7,0,-7,0"), "{out}{err}");
    }
}

/// `v` in `f`: a virtual array of as many blocks of `n` values as there are files `part-0.h5`, `part-1.h5`, …, `v` in each.
/// The crate has no unlimited selection, so the library's own calls.
#[cfg(unix)]
fn numbered(f: &hdf5::File, n: u64) {
    use hdf5_sys::{h5d::*, h5p::*, h5s::*, h5t::H5T_NATIVE_DOUBLE};
    hdf5::sync::sync(|| {
        // SAFETY: one dimension throughout, so each size passed points at one value; every name ends in NUL.
        unsafe {
            let whole = H5Screate_simple(1, &0, &H5S_UNLIMITED);
            assert!(H5Sselect_hyperslab(whole, H5S_SELECT_SET, &0, &n, &H5S_UNLIMITED, &n) >= 0);
            let (block, plan) = (H5Screate_simple(1, &n, std::ptr::null()), H5Pcreate(*H5P_CLS_DATASET_CREATE));
            assert!(H5Pset_virtual(plan, whole, c"part-%b.h5".as_ptr(), c"v".as_ptr(), block) >= 0);
            let ds = H5Dcreate2(f.id(), c"v".as_ptr(), *H5T_NATIVE_DOUBLE, whole, 0, plan, 0);
            assert!(ds >= 0);
            H5Dclose(ds);
            H5Pclose(plan);
            H5Sclose(block);
            H5Sclose(whole);
        }
    });
}

/// An array of numbered files ends at the first number that isn't there. One that is there, as a link to a file in another
/// folder, is an error: the recording would end too soon without a word.
#[cfg(unix)]
#[test]
fn a_numbered_file_out_of_reach_is_an_error_not_the_end() {
    let b = Bench::at(among_peoples_files());
    let far = b.dir.path().join("far.h5");
    for n in 0..3 {
        let f = hdf5::File::create(b.data(&format!("part-{n}.h5"))).unwrap();
        f.new_dataset_builder().with_data(&[f64::from(n); 25]).create("v").unwrap();
        f.close().unwrap();
    }
    let path = b.data("main.h5");
    numbered(&hdf5::File::create(&path).unwrap(), 25);
    let stats = || {
        let o = b.run(&["query", "stats"], &[&path], &[]);
        (text(&o.stdout), text(&o.stderr))
    };
    let (out, err) = stats();
    assert!(out.contains("v,75,0,0,2"), "{out}{err}");
    std::fs::remove_dir_all(b.cache()).unwrap();
    std::fs::rename(b.data("part-1.h5"), &far).unwrap();
    std::os::unix::fs::symlink(&far, b.data("part-1.h5")).unwrap();
    let (out, err) = stats();
    assert!(err.contains("v takes its values from part-1.h5, which is outside this file's folder"), "{out}{err}");
}

/// A recording read by a path from a folder that the reader can't look into (macOS), through a link to it, with a link
/// to a file beside the real one and an array of numbered files: the search for them comes past the current folder. It is
/// read, and its cache entry is good the next time.
#[cfg(unix)]
#[test]
fn a_path_from_a_folder_out_of_reach_leads_to_the_files_beside_the_recording() {
    let b = Bench::at(among_peoples_files());
    let path = b.data("main.h5");
    let f = hdf5::File::create(&path).unwrap();
    f.link_external("good.h5", "/time", "linked").unwrap();
    numbered(&f, 100);
    f.close().unwrap();
    std::fs::copy(b.data("good.h5"), b.data("part-0.h5")).unwrap();
    std::os::unix::fs::symlink("data/main.h5", b.dir.path().join("elsewhere.h5")).unwrap();
    for given in ["data/main.h5", "elsewhere.h5"] {
        let mut was = None;
        for _ in 0..2 {
            let o =
                b.command(&["query", "stats"], &[Path::new(given)], &[]).current_dir(b.dir.path()).output().unwrap();
            let (out, err) = (text(&o.stdout), text(&o.stderr));
            assert!(out.contains("linked,100,0,0,49.5") && out.contains("v,100,0,0,49.5"), "{given}: {out}{err}");
            let [entry] = &b.entries()[..] else { panic!("{:?}", b.entries()) };
            let made = std::fs::metadata(entry.join("t.i64")).or_else(|_| std::fs::metadata(entry.join("c0.f64")));
            let made = made.unwrap().modified().unwrap();
            assert_eq!(*was.get_or_insert(made), made, "{given}: decoded again");
        }
        std::fs::remove_dir_all(b.cache()).unwrap();
    }
}

/// A program whose current folder is gone, or can't be asked for, still reads a recording with other files: that folder
/// is only one more place to look for them. (On macOS 15 the reader can't ask for one that is out of its reach: such
/// a recording was refused there, since the list of places had a path that wasn't whole.)
#[cfg(unix)]
#[test]
fn a_recording_with_other_files_needs_no_current_folder() {
    let b = Bench::new();
    let path = b.data("main.h5");
    let f = hdf5::File::create(&path).unwrap();
    f.link_external("good.h5", "/time", "linked").unwrap();
    numbered(&f, 100);
    f.close().unwrap();
    std::fs::copy(b.data("good.h5"), b.data("part-0.h5")).unwrap();
    let elsewhere = b.dir.path().join("elsewhere.h5");
    std::os::unix::fs::symlink(&path, &elsewhere).unwrap();
    for p in [&path, &elsewhere] {
        let gone = b.dir.path().join("gone");
        std::fs::create_dir(&gone).unwrap();
        let run = b.command(&["query", "stats"], &[p], &[]);
        let mut sh = Command::new("sh");
        sh.args(["-c", r#"rmdir "$0" && exec "$@""#]).arg(&gone).arg(run.get_program()).args(run.get_args());
        let o = sh.env("HDF5_USE_FILE_LOCKING", "FALSE").current_dir(&gone).output().unwrap();
        let (out, err) = (text(&o.stdout), text(&o.stderr));
        assert!(out.contains("linked,100,0,0,49.5") && out.contains("v,100,0,0,49.5"), "{p:?}: {out}{err}");
        let _ = std::fs::remove_dir_all(b.cache());
    }
}

/// When a file that holds an array's values changes, everything made from it follows: the values, the statistics from the
/// summaries, a derived channel and a check's result, all kept in the cache from before. Zeros that 1.0.1 kept for a
/// missing file are not shown either.
#[test]
fn everything_kept_follows_a_file_the_values_come_from() {
    let b = Bench::new();
    let part = |x: f64| {
        let f = hdf5::File::create(b.data("raw.h5")).unwrap();
        f.new_dataset_builder().with_data(&[x; 1000]).create("v").unwrap();
        f.close().unwrap();
    };
    let path = b.data("main.h5");
    let f = hdf5::File::create(&path).unwrap();
    let v = f.new_dataset_builder().empty::<f64>().shape(1000);
    v.virtual_map("raw.h5", "/v", 1000, 0..1000, 1000, 0..1000).create("v").unwrap();
    f.close().unwrap();
    let set = b.dir.path().join("set.toml");
    std::fs::write(&set, "schema = 1\nname = \"Set\"\n[[check]]\nname = \"low\"\nexpect = \"max(v) < 5\"\n").unwrap();
    for (x, code) in [(2.0, 0), (9.0, 1), (3.0, 0)] {
        part(x);
        for _ in 0..2 {
            let o = b.run(&["query", "stats"], &[&path], &[]);
            assert!(text(&o.stdout).contains(&format!("v,1000,{x},0,{x},0,{x},0")), "{x}: {}", text(&o.stdout));
            let o = b.run(&["derive", "--expr", "max(v) * 2"], &[&path], &[]);
            assert_eq!(text(&o.stdout).trim(), (x * 2.0).to_string(), "{}", text(&o.stderr));
            let o = b.run(&["check", "--set", "Set", "--sets-from", set.to_str().unwrap()], &[&path], &[]);
            assert_eq!(o.status.code(), Some(code), "{x}: {}{}", text(&o.stdout), text(&o.stderr));
        }
    }
    assert_eq!(b.entries().len(), 1);

    // the entry as 1.0.1 made it with the file missing
    std::fs::remove_file(b.data("raw.h5")).unwrap();
    let entry = &b.entries()[0];
    std::fs::write(entry.join("c0.f64"), [0u8; 8000]).unwrap();
    let mut m: serde_json::Value =
        serde_json::from_slice(&std::fs::read(entry.join("manifest.json")).unwrap()).unwrap();
    m.as_object_mut().unwrap().remove("outside").unwrap();
    std::fs::write(entry.join("manifest.json"), m.to_string()).unwrap();
    let o = b.run(&["query", "stats"], &[&path], &[]);
    assert!(text(&o.stderr).contains("v takes its values from raw.h5, which isn't there"), "{}", text(&o.stdout));
}

/// An array kept as the bytes of a plain file, where HDF5's own setting says to look: read when they are all there, an
/// error when the file was cut short.
#[test]
fn bytes_in_a_plain_file_beside_the_recording_are_all_there_or_an_error() {
    let b = Bench::new();
    let path = b.data("main.h5");
    let f = hdf5::File::create(&path).unwrap();
    f.new_dataset_builder().empty::<f64>().shape(100).external("v.bin", 0, 0).create("v").unwrap();
    f.close().unwrap();
    let bytes: Vec<u8> = (0..100).flat_map(|i| f64::from(i).to_ne_bytes()).collect();
    let stats = |n: usize| {
        std::fs::write(b.data("v.bin"), &bytes[..n]).unwrap();
        let o = b.run(&["query", "stats"], &[&path], &[("HDF5_EXTFILE_PREFIX", "${ORIGIN}")]);
        (text(&o.stdout), text(&o.stderr))
    };
    let (out, err) = stats(480);
    assert!(err.contains("main.h5: HDF5: v takes its values from v.bin, which is cut short"), "{out}{err}");
    let (out, err) = stats(800);
    assert!(out.contains("v,100,0,0,99"), "{out}{err}");
}

/// A link to a file elsewhere can't be followed either: it is listed with why, and the recording's own arrays open. (On
/// Windows it is followed.)
#[test]
fn a_link_to_a_file_elsewhere_is_listed_with_why() {
    let b = Bench::at(among_peoples_files());
    std::fs::create_dir(b.dir.path().join("raw")).unwrap();
    std::fs::copy(b.data("good.h5"), b.dir.path().join("raw/src.h5")).unwrap();
    let path = b.data("main.h5");
    std::fs::copy(b.data("good.h5"), &path).unwrap();
    let f = hdf5::File::append(&path).unwrap();
    f.link_external("../raw/src.h5", "/v", "far").unwrap();
    f.close().unwrap();
    let o = b.run(&["info"], &[&path], &[]);
    let out = text(&o.stdout);
    let why = "far (a link to ../raw/src.h5, which is outside this file's folder, where TelemetryBench doesn't read)";
    assert!(out.contains("Samples   100") && out.contains(why) != cfg!(windows), "{out}{}", text(&o.stderr));
}

/// A link to a file in the folder that its owner locked: listed with why, and nothing else is lost. (Root reads it all the
/// same, so the command runs without that right of root's: Linux's `setpriv`.)
#[cfg(target_os = "linux")]
#[test]
fn a_link_to_a_locked_file_is_listed_with_why() {
    use std::os::unix::fs::PermissionsExt;
    let b = Bench::new();
    let path = b.data("main.h5");
    std::fs::copy(b.data("good.h5"), &path).unwrap();
    let f = hdf5::File::append(&path).unwrap();
    f.link_external("good.h5", "/v", "far").unwrap();
    f.close().unwrap();
    std::fs::set_permissions(b.data("good.h5"), std::fs::Permissions::from_mode(0o000)).unwrap();
    let run = b.command(&["info"], &[&path], &[]);
    let mut c = Command::new("setpriv");
    c.arg("--bounding-set=-dac_override,-dac_read_search").arg(BIN).args(run.get_args());
    let o = c.env("HDF5_USE_FILE_LOCKING", "FALSE").output().unwrap();
    let out = text(&o.stdout);
    let why = "far (a link to good.h5, which can't be opened)";
    assert!(out.contains("Samples   100") && out.contains(why), "{out}{}", text(&o.stderr));
}

/// A file named without its folder, from the folder it is in.
#[test]
fn a_file_in_the_current_folder_opens_by_its_name() {
    let b = Bench::new();
    let mut c = b.command(&["info"], &[Path::new("good.h5")], &[]);
    let o = c.current_dir(b.dir.path().join("data")).output().unwrap();
    assert!(text(&o.stdout).contains("Samples   100"), "{}", text(&o.stderr));
}

/// The reader stops when the program that asked is gone, so quitting in the middle of a long file leaves nothing running.
#[cfg(unix)]
#[test]
fn a_reader_stops_with_the_program_that_asked() {
    use std::time::{Duration, Instant};
    let b = Bench::new();
    let env = [("TLMBENCH_READER_FAULT", "spin"), ("TLMBENCH_READER_SECONDS", "60")];
    let mut c = b.command(&["info"], &[&b.data("good.h5")], &env);
    let mut parent = c.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let started = Instant::now();
    let readers = || readers_of(&b.data("good.h5"));
    while readers() == 0 {
        assert!(started.elapsed() < Duration::from_secs(20), "no reader started");
        std::thread::sleep(Duration::from_millis(20));
    }
    parent.kill().unwrap();
    parent.wait().unwrap();
    let killed = Instant::now();
    while readers() > 0 {
        assert!(killed.elapsed() < Duration::from_secs(20), "the reader is still running");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// How many readers of `file` are running.
#[cfg(unix)]
fn readers_of(file: &Path) -> usize {
    let o = Command::new("ps").args(["-axww", "-o", "args="]).output().unwrap();
    text(&o.stdout).lines().filter(|l| l.contains("__read-hdf5") && l.contains(file.to_str().unwrap())).count()
}

/// A program replaced by an update while it runs would start a reader of another version: that one says so, rather than
/// answer in words this one may not know.
#[test]
fn a_reader_of_another_version_says_so() {
    use std::io::Write;
    let b = Bench::new();
    let mut c = Command::new(BIN);
    c.arg("__read-hdf5").arg(b.data("good.h5")).stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = c.spawn().unwrap();
    child.stdin.as_mut().unwrap().write_all(b"{\"version\":\"0.0.1\",\"asks\":\"something new\"}\n").unwrap();
    let o = child.wait_with_output().unwrap();
    assert_eq!((o.status.code(), o.stdout.len()), (Some(72), 0));
}

/// Started by hand, or by something that doesn't speak to it, the reader ends without reading anything.
#[test]
fn a_reader_nobody_asked_ends() {
    use std::io::Write;
    let b = Bench::new();
    let file = b.data("good.h5");
    for (args, said) in [
        (vec![], &b""[..]),
        (vec![file.as_path()], b""),
        (vec![file.as_path()], b"hello\n"),
        (vec![file.as_path()], b"\xff\xfe\n"),
        (vec![file.as_path()], concat!("{\"version\":\"", env!("CARGO_PKG_VERSION"), "\"}\n").as_bytes()),
    ] {
        let mut child = Command::new(BIN)
            .arg("__read-hdf5")
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.as_mut().unwrap().write_all(said);
        let o = child.wait_with_output().unwrap();
        assert_eq!((o.status.code(), o.stdout.len()), (Some(2), 0), "{args:?} {}", text(said));
    }
}
