//! The viewer's core: `tlmbench-core` compiled to WASM, with the data an export holds (or a file opened in the page)
//! in memory. One entry point, [`call`]: a command name, JSON arguments and an optional binary payload in; a one-byte
//! kind (0 JSON, 1 binary, 2 an error message) and the reply out. The commands answer as the app's Tauri commands do
//! (`view`, `values_at`, `stats`, `rows`), so the UI's code runs unchanged over it.
//!
//! No wasm-bindgen: the ABI is `alloc`, `call` and `reply_len`, and `js/core.ts` is the whole glue.

#![allow(clippy::chunks_exact_to_as_chunks)]

mod checks;
mod data;
mod derive;
mod group;
mod import;
mod ops;
mod table;

// The CSV reader is the decoder's own source, so a file opened in the page reads exactly as it does in the app.
// MAT v5/v7 files, read by the decoder's own pure-Rust reader (v7.3 is HDF5: the app only)
#[path = "../../decode/src/arrays.rs"]
#[allow(dead_code)]
mod arrays;
#[path = "../../decode/src/backwards.rs"]
#[allow(dead_code)]
mod backwards;
#[path = "../../decode/src/csv.rs"]
#[allow(dead_code)]
mod csv;
#[path = "../../decode/src/descriptor.rs"]
#[allow(dead_code)]
mod descriptor;
#[path = "../../decode/src/error.rs"]
#[allow(dead_code)]
mod error;
// framing, checksums and decompression of packet files, as the app reads them (pure Rust codecs, zstd through the shim)
#[path = "../../decode/src/packets_core.rs"]
#[allow(dead_code)]
mod packets_core;
// the descriptor form's preview, as the app shows it (it reads packets through `crate::packets`)
#[path = "../../decode/src/preview.rs"]
#[allow(dead_code)]
mod preview;
mod packets {
    pub(crate) use crate::packets_core::head_packets;

    /// The app's `encode_packet` for plain payloads (the page doesn't compress), for the preview's tests.
    #[cfg(test)]
    pub(crate) fn encode_packet(
        p: &crate::descriptor::Packets,
        big: bool,
        header: &[u8],
        payload: &[u8],
    ) -> crate::Result<Vec<u8>> {
        assert_eq!(p.compression, crate::descriptor::Compression::None, "the page's tests frame plain payloads");
        crate::packets_core::frame_packet(p, big, header, payload)
    }
}
// a folder's `.tlmbench/` as the app reads it (categories, widgets, icons), over the texts the page read from its handle
#[path = "../../store/src/config_core.rs"]
#[allow(dead_code)]
mod config_core;
// rules and checks, run by the app's own code (its events too), so a set's verdicts are the app's
#[path = "../../store/src/checks_core.rs"]
#[allow(dead_code)]
mod checks_core;
// how one file is lined up with another: the app's own methods, so the page finds the same maps
#[path = "../../store/src/align_core.rs"]
#[allow(dead_code)]
mod align_core;
#[path = "../../store/src/events_core.rs"]
#[allow(dead_code)]
mod events_core;
#[path = "../../decode/src/plugin_settings.rs"]
#[allow(dead_code)]
mod plugin_settings;
#[path = "../../decode/src/profile.rs"]
#[allow(dead_code)]
mod profile;
#[path = "../../decode/src/reference.rs"]
#[allow(dead_code)]
mod reference;
#[path = "../../decode/src/strided.rs"]
#[allow(dead_code)]
mod strided;

#[allow(unused_imports)]
pub(crate) use error::{Error, Result};

use std::cell::RefCell;

use serde_json::Value;

thread_local! {
    static STATE: RefCell<data::State> = RefCell::new(data::State::default());
    static REPLY: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Memory for the page to write arguments into.
#[unsafe(no_mangle)]
pub extern "C" fn alloc(n: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(n.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `p` and `n` are an earlier `alloc(n)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dealloc(p: *mut u8, n: usize) {
    drop(unsafe { Vec::from_raw_parts(p, 0, n.max(1)) });
}

/// The length of the last reply.
#[unsafe(no_mangle)]
pub extern "C" fn reply_len() -> usize {
    REPLY.with(|r| r.borrow().len())
}

/// Runs a command. Returns a pointer to the reply (`reply_len()` bytes, valid until the next call).
///
/// # Safety
/// Each pointer is an `alloc`ed buffer of the given length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call(
    cmd: *const u8,
    cmd_len: usize,
    args: *const u8,
    args_len: usize,
    bin: *const u8,
    bin_len: usize,
) -> *const u8 {
    let (cmd, args, bin) = unsafe {
        (
            std::slice::from_raw_parts(cmd, cmd_len),
            std::slice::from_raw_parts(args, args_len),
            std::slice::from_raw_parts(bin, bin_len),
        )
    };
    let out = match run(cmd, args, bin) {
        Ok(Reply::Json(v)) => [vec![0u8], serde_json::to_vec(&v).unwrap_or_default()].concat(),
        Ok(Reply::Bytes(b)) => [vec![1u8], b].concat(),
        Err(e) => [vec![2u8], e.into_bytes()].concat(),
    };
    REPLY.with(|r| {
        *r.borrow_mut() = out;
        r.borrow().as_ptr()
    })
}

pub enum Reply {
    Json(Value),
    Bytes(Vec<u8>),
}

fn run(cmd: &[u8], args: &[u8], bin: &[u8]) -> Result<Reply, String> {
    let cmd = std::str::from_utf8(cmd).map_err(|e| e.to_string())?;
    let args: Value =
        if args.is_empty() { Value::Null } else { serde_json::from_slice(args).map_err(|e| format!("{cmd}: {e}"))? };
    STATE.with(|s| ops::dispatch(&mut s.borrow_mut(), cmd, &args, bin))
}

/// The same entry for tests and native callers.
pub fn call_native(cmd: &str, args: &Value, bin: &[u8]) -> Result<Reply, String> {
    STATE.with(|s| ops::dispatch(&mut s.borrow_mut(), cmd, args, bin))
}
