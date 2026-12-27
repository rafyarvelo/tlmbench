//! A disk that fills up, for a test, with nothing filled: the system refuses to let a file grow past a size the test
//! sets (`RLIMIT_FSIZE`, with its signal ignored, as a real full disk sends none), and lets it again when there is room.
//! The write that doesn't fit fails partway, as on a disk with that much left. It needs no root. Linux only (`prlimit`).

// each test uses some of it
#![allow(dead_code)]

use std::process::Command;

/// What the system says of a write that didn't fit ("No space left on device" when it is the disk).
pub const FULL: &str = "File too large";

const CHILD: &str = "TLMBENCH_TEST_OWN_PROCESS";

/// The limit is a process's, so a test that sets one runs in a process of its own: `if !own_process("its name") { return }`
/// runs it again there, alone, and gives true only in that one.
pub fn own_process(test: &str) -> bool {
    alone(test, ignoring_the_signal)
}

/// [`own_process`] started as `how` says from the test program's path: with a variable of the environment set, or without
/// one of root's rights.
pub fn alone(test: &str, how: impl FnOnce(&str) -> Command) -> bool {
    if std::env::var_os(CHILD).is_some() {
        return true;
    }
    let exe = std::env::current_exe().unwrap();
    let o = how(exe.to_str().unwrap()).args([test, "--exact", "--nocapture"]).env(CHILD, "1").output().unwrap();
    let text = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success() && text.contains("1 passed"), "{text}");
    false
}

/// `program` without the right root has to read and write whatever a file's permissions say, so that a folder that is
/// locked is locked for it too. It stays the same user: its files, the coverage it writes included, are its own.
pub fn held_to_permissions(program: &str) -> Command {
    let mut c = Command::new("setpriv");
    c.args(["--bounding-set=-dac_override,-dac_read_search", program]);
    c
}

/// `program`, started so that a write past the limit fails instead of ending it.
pub fn ignoring_the_signal(program: &str) -> Command {
    let mut c = Command::new("bash");
    c.args(["-c", "trap '' XFSZ; exec \"$0\" \"$@\"", program]);
    c
}

/// No file of process `pid` can grow past `bytes` from now on (None: as far as they like).
pub fn room_of(pid: u32, bytes: Option<u64>) {
    let soft = bytes.map_or("unlimited".into(), |b| b.to_string());
    let o = Command::new("prlimit").args([format!("--pid={pid}"), format!("--fsize={soft}:")]).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

/// [`room_of`] this process while `f` runs.
pub fn with_room<T>(bytes: u64, f: impl FnOnce() -> T) -> T {
    struct Free;
    impl Drop for Free {
        fn drop(&mut self) {
            room_of(std::process::id(), None);
        }
    }
    let _free = Free;
    room_of(std::process::id(), Some(bytes));
    f()
}
