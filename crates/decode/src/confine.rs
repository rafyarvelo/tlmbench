//! What the HDF5 reader ([`crate::reader`]) gives up before it looks at a file, so that a file that takes the library
//! over can do little with it. Each system offers something else, and each limit is taken where it is there: the second
//! process by itself already keeps a crash away from the program that asked, so a missing limit is no reason to refuse
//! a file.
//!
//! | | Linux | macOS | Windows |
//! | --- | --- | --- | --- |
//! | No network | seccomp (and Landlock) | sandbox | not limited |
//! | No other program | seccomp | sandbox | job object |
//! | Can't have the system open an app or a document | seccomp | sandbox | not limited |
//! | No signal to another process, nor its limits changed | seccomp | not limited | not limited |
//! | Reads only the file's folder and the cache entry | Landlock | sandbox: of people's folders and other disks | not limited |
//! | Writes only the cache entry | Landlock | sandbox | not limited |
//! | Processor time by the file's size | yes | yes | its own clock, then a job object |
//! | Memory: what the computer has | yes | not limited | not limited |
//! | No crash report or dialog | yes | yes | yes |
//!
//! The file's folder, not only the file, because an HDF5 file can link to others beside it.

use std::path::Path;

/// The exit code of a reader that used up its processor time.
pub(crate) const TOO_LONG: i32 = 71;

/// The exit code of a reader stopped by a fault (Unix; Windows gives the fault's own code).
#[cfg(unix)]
const FAULT: i32 = 70;

/// Processor time for a file: two minutes and 5 s per MB. Decoding runs at 100 MB/s and more, so only a file that makes
/// the library go round in circles gets there, and even that one ends while the person may still be waiting; time spent
/// waiting for a slow disk or share doesn't count.
fn seconds(path: &Path) -> u64 {
    #[cfg(debug_assertions)]
    if let Some(s) = std::env::var("TLMBENCH_READER_SECONDS").ok().and_then(|s| s.parse().ok()) {
        return s;
    }
    120 + std::fs::metadata(path).map_or(0, |m| m.len() >> 20) * 5
}

/// Limits this process to reading the file at `path` (and its folder) and writing in `dir`, for good.
pub(crate) fn enter(path: &Path, dir: Option<&Path>) {
    let seconds = seconds(path);
    imp::quiet_and_bounded(seconds);
    // a link's target may be in another folder: the library reads that one
    let real = path.canonicalize();
    let folder = |p: &Path| Some(p.parent()?.to_owned()).map(|d| if d.as_os_str().is_empty() { ".".into() } else { d });
    let mut read: Vec<_> = [folder(path), real.ok().as_deref().and_then(folder)].into_iter().flatten().collect();
    read.dedup();
    imp::confine(&read, dir);
}

/// For the tests: whether this process can still signal another or see its limits (Linux; the others don't limit that).
#[cfg(debug_assertions)]
pub(crate) fn touches_another() -> bool {
    #[cfg(target_os = "linux")]
    return imp::touches_another();
    #[cfg(not(target_os = "linux"))]
    false
}

/// For the tests: whether the system opens an app when this process asks (macOS).
#[cfg(all(debug_assertions, target_os = "macos"))]
pub(crate) use imp::open_app;

/// For the tests: whether this process may still have more processes than it has.
#[cfg(debug_assertions)]
pub(crate) fn more_processes() -> bool {
    #[cfg(unix)]
    {
        let mut l = libc::rlimit { rlim_cur: 1, rlim_max: 1 };
        // SAFETY: a place for the answer.
        unsafe { libc::getrlimit(libc::RLIMIT_NPROC, &mut l) };
        l.rlim_max != 0
    }
    #[cfg(not(unix))]
    false
}

/// No new processes, once the reader has the threads it needs.
pub(crate) fn no_more_processes() {
    #[cfg(unix)]
    imp::limit(libc::RLIMIT_NPROC, 0, 0);
}

#[cfg(unix)]
mod unix {
    use super::{FAULT, TOO_LONG};

    extern "C" fn stopped(signal: libc::c_int) {
        // SAFETY: _exit may be called from a signal handler.
        unsafe { libc::_exit(if signal == libc::SIGXCPU { TOO_LONG } else { FAULT }) }
    }

    #[cfg(target_os = "linux")]
    type Resource = libc::__rlimit_resource_t;
    #[cfg(not(target_os = "linux"))]
    type Resource = libc::c_int;

    pub fn limit(what: Resource, soft: u64, hard: u64) {
        let l = libc::rlimit { rlim_cur: soft as libc::rlim_t, rlim_max: hard as libc::rlim_t };
        // SAFETY: `l` is a valid rlimit. A limit that can't be set stays as it was.
        unsafe { libc::setrlimit(what, &l) };
    }

    /// Closes what the program that started this one had open and didn't keep to itself (the HDF5 library does that with
    /// an export being written, for one): only the three standard streams stay.
    fn close_inherited() {
        // SAFETY: called before this process has opened anything of its own, so no descriptor closed here is in use.
        unsafe {
            for fd in 3..libc::getdtablesize().clamp(256, 1 << 16) {
                libc::close(fd);
            }
        }
    }

    /// A fault ends the process with an exit code instead of a signal: no crash report, no core file, no "quit
    /// unexpectedly" dialog for a program that is still running. And a bound on the time it may take.
    pub fn quiet_and_bounded(seconds: u64) {
        close_inherited();
        limit(libc::RLIMIT_CORE, 0, 0);
        use libc::{SIGABRT, SIGBUS, SIGFPE, SIGILL, SIGSEGV, SIGSYS, SIGTRAP, SIGXCPU};
        for s in [SIGABRT, SIGBUS, SIGFPE, SIGILL, SIGSEGV, SIGSYS, SIGTRAP, SIGXCPU] {
            // SAFETY: a zeroed sigaction is valid; the handler only calls _exit. SA_ONSTACK: Rust gave the main thread a
            // stack of its own for signals, so running out of the ordinary one is handled too.
            unsafe {
                let mut a: libc::sigaction = std::mem::zeroed();
                a.sa_sigaction = stopped as extern "C" fn(libc::c_int) as usize;
                a.sa_flags = libc::SA_ONSTACK;
                libc::sigemptyset(&mut a.sa_mask);
                libc::sigaction(s, &a, std::ptr::null_mut());
            }
        }
        limit(libc::RLIMIT_CPU, seconds, seconds + 5);
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::{Path, PathBuf};

    pub use super::unix::{limit, quiet_and_bounded};

    pub fn confine(read: &[PathBuf], dir: Option<&Path>) {
        // as much memory as the computer has, swap included: past it the system would stop programs to find more
        // SAFETY: sysinfo fills a zeroed struct.
        let memory = unsafe {
            let mut i: libc::sysinfo = std::mem::zeroed();
            (libc::sysinfo(&mut i) == 0).then(|| (i.totalram as u64 + i.totalswap as u64) * u64::from(i.mem_unit))
        };
        if let Some(m) = memory {
            limit(libc::RLIMIT_AS, m, m);
        }
        // SAFETY: plain arguments. Without this neither limit below may be taken by an ordinary user.
        unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) };
        files(read, dir);
        calls();
    }

    /// All that a version of Landlock can refuse: ways to use files, to reach the network, and to reach other processes
    /// (none: the kernel hasn't got it, or has it off). Asking an older version for more than this fails as a whole.
    fn refusable(abi: libc::c_long) -> Option<(u64, u64, u64)> {
        let files = match abi {
            ..=0 => return None,
            1 => 13,
            2 => 14,
            3 | 4 => 15,
            _ => 16,
        };
        Some(((1 << files) - 1, if abi >= 4 { 0b11 } else { 0 }, if abi >= 6 { 0b11 } else { 0 }))
    }

    /// Landlock (Linux 5.13 and later; the kernel's `landlock.h`): files are out of reach but for these folders.
    fn files(read: &[PathBuf], dir: Option<&Path>) -> Option<()> {
        #[repr(C)]
        struct Ruleset {
            fs: u64,
            net: u64,
            scoped: u64,
        }
        #[repr(C, packed)]
        struct Beneath {
            allowed: u64,
            fd: i32,
        }
        const VERSION: u32 = 1;
        const RULE_PATH_BENEATH: i32 = 1;
        const WRITE_FILE: u64 = 1 << 1;
        const READ_FILE: u64 = 1 << 2;
        const READ_DIR: u64 = 1 << 3;
        const REMOVE_FILE: u64 = 1 << 5;
        const MAKE_REG: u64 = 1 << 8;
        const TRUNCATE: u64 = 1 << 14;
        let nothing = std::ptr::null::<Ruleset>();
        // SAFETY: asks for the version; no memory is passed.
        let abi = unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, nothing, 0usize, VERSION) };
        let (fs, net, scoped) = refusable(abi)?;
        let rules = Ruleset { fs, net, scoped };
        // SAFETY: `rules` is the kernel's struct, with fields it doesn't know yet zero; the descriptor is new and ours.
        let set = unsafe {
            let fd = libc::syscall(libc::SYS_landlock_create_ruleset, &rules, size_of::<Ruleset>(), 0u32);
            (fd >= 0).then(|| OwnedFd::from_raw_fd(fd as i32))?
        };
        let allow = |folder: &Path, allowed: u64| {
            let at = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_PATH | libc::O_DIRECTORY).open(folder);
            let Ok(at) = at else { return };
            let rule = Beneath { allowed: allowed & fs, fd: at.as_raw_fd() };
            // SAFETY: `rule` is the kernel's struct for this kind of rule, and both descriptors are open.
            unsafe { libc::syscall(libc::SYS_landlock_add_rule, set.as_raw_fd(), RULE_PATH_BENEATH, &rule, 0u32) };
        };
        for folder in read {
            allow(folder, READ_FILE | READ_DIR);
        }
        if let Some(d) = dir {
            allow(d, READ_FILE | READ_DIR | WRITE_FILE | TRUNCATE | MAKE_REG | REMOVE_FILE);
        }
        // SAFETY: the descriptor is a ruleset.
        unsafe { libc::syscall(libc::SYS_landlock_restrict_self, set.as_raw_fd(), 0u32) };
        Some(())
    }

    /// A seccomp filter that answers "not permitted" to the calls that reach the network, start a program, look into
    /// another process, signal it or change its limits, or open the kernel's rarer interfaces. This process may still
    /// signal itself (`abort` does) and lower its own limits ([`super::no_more_processes`] comes after this).
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    fn calls() {
        use libc::*;
        // offsets in the kernel's seccomp_data: the call's number, then the architecture
        const NUMBER: u32 = 0;
        const ARCH: u32 = 4;
        const FIRST: u32 = 16; // the first argument's lower half, on a little-endian machine: a process number's 32 bits
        #[cfg(target_arch = "x86_64")]
        const THIS: u32 = 0xC000_003E;
        #[cfg(target_arch = "aarch64")]
        const THIS: u32 = 0xC000_00B7;
        #[rustfmt::skip]
        let refused = [
            SYS_socket, SYS_socketpair, SYS_connect, SYS_bind, SYS_listen, SYS_accept, SYS_accept4,
            SYS_execve, SYS_execveat,
            SYS_ptrace, SYS_process_vm_readv, SYS_process_vm_writev, SYS_pidfd_open, SYS_pidfd_getfd, SYS_kill,
            SYS_tkill, SYS_rt_sigqueueinfo, SYS_rt_tgsigqueueinfo, SYS_pidfd_send_signal,
            SYS_io_uring_setup, SYS_bpf, SYS_perf_event_open, SYS_userfaultfd, SYS_keyctl, SYS_add_key,
            SYS_request_key, SYS_unshare, SYS_setns, SYS_mount,
        ];
        let stmt = |code: u32, k: u32| sock_filter { code: code as u16, jt: 0, jf: 0, k };
        let jump = |code: u32, k: u32, jt: u8, jf: u8| sock_filter { code: (BPF_JMP | code | BPF_K) as u16, jt, jf, k };
        let answer = |a: u32| stmt(BPF_RET | BPF_K, a);
        let load = |at: u32| stmt(BPF_LD | BPF_W | BPF_ABS, at);
        let mut f = vec![load(ARCH), jump(BPF_JEQ, THIS, 1, 0), answer(SECCOMP_RET_KILL_PROCESS), load(NUMBER)];
        // x86-64's second set of numbers for the same calls (x32)
        #[cfg(target_arch = "x86_64")]
        f.extend([jump(BPF_JGE, 0x4000_0000, 0, 1), answer(SECCOMP_RET_KILL_PROCESS)]);
        for call in refused {
            f.extend([jump(BPF_JEQ, call as u32, 0, 1), answer(SECCOMP_RET_ERRNO | EPERM as u32)]);
        }
        // for this process only: to these two it is its number, or 0
        // SAFETY: getpid takes nothing and always succeeds.
        let own = unsafe { getpid() } as u32;
        for (call, me) in [(SYS_tgkill, own), (SYS_prlimit64, 0)] {
            f.extend([jump(BPF_JEQ, call as u32, 0, 3), load(FIRST), jump(BPF_JEQ, me, 1, 0)]);
            f.extend([answer(SECCOMP_RET_ERRNO | EPERM as u32), load(NUMBER)]);
        }
        f.push(answer(SECCOMP_RET_ALLOW));
        let program = sock_fprog { len: f.len() as u16, filter: f.as_mut_ptr() };
        // SAFETY: `program` points at `f`, which outlives the call; the kernel copies and checks it.
        unsafe { prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &program) };
    }

    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    fn calls() {}

    /// Whether any call that signals the process that started this one, or reads its limits, isn't refused. Tried with
    /// signal 0, which reaches nobody.
    #[cfg(debug_assertions)]
    pub fn touches_another() -> bool {
        use libc::*;
        let mut info = [0i32; 32]; // the kernel's siginfo_t
        info[2] = SI_QUEUE;
        let info = info.as_ptr();
        // SAFETY: signal 0 isn't delivered, `info` is as long as the kernel reads, and no limit is given or asked for.
        unsafe {
            let p = getppid();
            let refused = |r: c_long| r == -1 && *__errno_location() == EPERM;
            ![
                refused(syscall(SYS_kill, p, 0)),
                refused(syscall(SYS_tkill, p, 0)),
                refused(syscall(SYS_tgkill, p, p, 0)),
                refused(syscall(SYS_rt_sigqueueinfo, p, 0, info)),
                refused(syscall(SYS_rt_tgsigqueueinfo, p, p, 0, info)),
                refused(syscall(SYS_pidfd_send_signal, -1, 0, 0usize, 0)),
                refused(syscall(SYS_prlimit64, p, RLIMIT_NOFILE, 0usize, 0usize)),
            ]
            .iter()
            .all(|r| *r)
        }
    }

    #[cfg(test)]
    mod tests {
        /// Each version of Landlock is asked for what its documentation lists and no more (kernel `landlock.rst`).
        #[test]
        fn each_landlock_is_asked_for_what_it_knows() {
            let of = |abi| super::refusable(abi);
            // not in the kernel (an error), or off
            assert_eq!((of(-1), of(0)), (None, None));
            // 1: thirteen; 2: moving between folders; 3: truncating; 4: TCP; 5: devices; 6: other processes
            assert_eq!(of(1), Some((0x1FFF, 0, 0)));
            assert_eq!(of(2), Some((0x3FFF, 0, 0)));
            assert_eq!(of(3), Some((0x7FFF, 0, 0)));
            assert_eq!(of(4), Some((0x7FFF, 3, 0)));
            assert_eq!(of(5), Some((0xFFFF, 3, 0)));
            assert_eq!(of(6), Some((0xFFFF, 3, 3)));
            assert_eq!(of(99), of(6));
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::{CString, c_char, c_int};
    use std::path::{Path, PathBuf};

    pub use super::unix::{limit, quiet_and_bounded};

    unsafe extern "C" {
        /// `sandbox.h`, in the system library: marked as deprecated since 10.8, and what browsers confine their own
        /// processes with.
        fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
    }

    /// What asks another program, which has no such limits, to do something for this one: the system's services by name,
    /// among them the one that opens apps and documents, and Apple events. The reader needs none of them.
    const ASK_NOBODY: &str = "(deny mach-lookup)(deny lsopen)(deny appleevent-send)";
    /// And handing launchd a job to run.
    const NO_JOBS: &str = "(deny job-creation)";

    /// The system's sandbox, with a profile that starts from everything and takes away: a later line wins. A macOS that
    /// didn't know one of the rules would refuse the whole profile, so the rest is then taken without it.
    pub fn confine(read: &[PathBuf], dir: Option<&Path>) {
        let files = profile(read, dir);
        for profile in [format!("{files}{ASK_NOBODY}{NO_JOBS}"), format!("{files}{ASK_NOBODY}"), files] {
            let Ok(profile) = CString::new(profile) else { return };
            let mut error = std::ptr::null_mut();
            // SAFETY: a NUL-terminated profile and a place for the message, which is left (the process is short-lived).
            if unsafe { sandbox_init(profile.as_ptr(), 0, &mut error) } == 0 {
                return;
            }
        }
    }

    /// Asks the system to open the app at `app`; its answer, 0 when it did.
    #[cfg(debug_assertions)]
    pub fn open_app(app: &Path) -> i32 {
        use std::ffi::c_void;
        use std::os::unix::ffi::OsStrExt;
        type Url = unsafe extern "C" fn(*const c_void, *const u8, isize, u8) -> *const c_void;
        type Open = unsafe extern "C" fn(*const c_void, *mut *const c_void) -> i32;
        let path = app.as_os_str().as_bytes();
        // SAFETY: two functions of the system's frameworks, loaded for the test alone, with the types of their headers
        // (`CFURL.h`, `LSOpen.h`); `path` is read for the length given.
        unsafe {
            let find = |library: &std::ffi::CStr, name: &std::ffi::CStr| {
                let f = libc::dlsym(libc::dlopen(library.as_ptr(), libc::RTLD_NOW), name.as_ptr());
                assert!(!f.is_null(), "{name:?}");
                f
            };
            let url: Url = std::mem::transmute(find(
                c"/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation",
                c"CFURLCreateFromFileSystemRepresentation",
            ));
            let open: Open = std::mem::transmute(find(
                c"/System/Library/Frameworks/CoreServices.framework/CoreServices",
                c"LSOpenCFURLRef",
            ));
            open(url(std::ptr::null(), path.as_ptr(), path.len() as isize, 1), std::ptr::null_mut())
        }
    }

    fn profile(read: &[PathBuf], dir: Option<&Path>) -> String {
        // the sandbox knows a folder by its real path (/private/var, not /var)
        let quoted = |p: &Path| -> Option<String> {
            let p = p.canonicalize().ok()?;
            Some(p.to_str()?.replace('\\', "\\\\").replace('"', "\\\""))
        };
        let mut s = String::from(
            "(version 1)(allow default)(deny network*)(deny process-exec*)(deny process-fork)(deny file-write*)\
             (deny file-read-data (subpath \"/Users\") (subpath \"/Volumes\"))",
        );
        for p in read.iter().filter_map(|p| quoted(p)) {
            s += &format!("(allow file-read-data (subpath \"{p}\"))");
        }
        if let Some(p) = dir.and_then(quoted) {
            s += &format!("(allow file-read-data file-write* (subpath \"{p}\"))");
        }
        s
    }
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
mod imp {
    use std::path::{Path, PathBuf};

    pub use super::unix::{limit, quiet_and_bounded};

    pub fn confine(_: &[PathBuf], _: Option<&Path>) {}
}

#[cfg(windows)]
mod imp {
    use std::path::{Path, PathBuf};

    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode};
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes, TerminateProcess};

    /// The processor time this process has used, in units of 100 ns.
    fn used() -> u64 {
        let mut t = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 4];
        let [made, ended, kernel, user] = &mut t;
        // SAFETY: this process's own pseudo-handle and four places to write to.
        unsafe { GetProcessTimes(GetCurrentProcess(), made, ended, kernel, user) };
        [t[2], t[3]].iter().map(|t| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)).sum()
    }

    /// No error dialog, and an end when its time is up: by a thread of its own, whose exit code says so, and should that
    /// one not get to it, by a job that holds this one process, 5 s later (its exit code isn't the one documented).
    pub fn quiet_and_bounded(seconds: u64) {
        std::thread::spawn(move || {
            while used() < seconds * 10_000_000 {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            // SAFETY: ends this process at once, whatever the library holds.
            unsafe { TerminateProcess(GetCurrentProcess(), super::TOO_LONG as u32) };
        });
        // SAFETY: plain data and this process's own pseudo-handle; the job's handle is kept open until the process ends.
        unsafe {
            SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return;
            }
            let mut l: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            l.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS
                | JOB_OBJECT_LIMIT_PROCESS_TIME
                | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
            l.BasicLimitInformation.ActiveProcessLimit = 1;
            // in units of 100 ns
            l.BasicLimitInformation.PerProcessUserTimeLimit = ((seconds + 5) * 10_000_000) as i64;
            let size = size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const l).cast(), size);
            AssignProcessToJobObject(job, GetCurrentProcess());
        }
    }

    pub fn confine(_: &[PathBuf], _: Option<&Path>) {}
}
