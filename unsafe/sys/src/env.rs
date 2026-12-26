// mutants: -C --test -C env -- -E 'binary(env)'

//! Environment and process query wrappers — safe interfaces over libc.
//!
//! All functions use `libc` directly; no `std` dependency.

use alloc::vec::Vec;
use core::ffi::CStr;

use crate::pid::Pid;
use crate::shortcstr::ShortCStr;

mod getcwd;

pub use getcwd::{Cwd, getcwd, getcwd_into, getcwd_into_or_owned};

/// The room `cs_path` gives the system's default path: a colon list of a few
/// directories on every platform this shell runs on.
const CS_PATH_BUF: usize = 1024;

/// Return the current process ID.
pub fn getpid() -> Pid {
    // SAFETY: `getpid()` always succeeds and returns a valid PID.
    Pid::from_raw(unsafe { libc::getpid() })
}

/// Look up an environment variable by name.
///
/// Returns the value as an owned `ShortCStr`, or `None` if the variable is not set.
pub fn getenv(name: &CStr) -> Option<ShortCStr> {
    // SAFETY: `getenv` returns a pointer to the process environment; the
    // caller copies the value so no lifetime issues arise.
    let ptr = unsafe { libc::getenv(name.as_ptr()) };
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `ptr` points to a NUL-terminated C string (the environment).
    let cstr = unsafe { CStr::from_ptr(ptr) };
    Some(ShortCStr::from_cstr(cstr))
}

/// The system's default path — POSIX `CS_PATH`, `confstr(_CS_PATH)` — the
/// directory list a `command -p` search walks in place of `$PATH`. `None` when
/// the platform reports no such string, or one longer than the buffer.
pub fn cs_path() -> Option<ShortCStr> {
    let mut buf = [0u8; CS_PATH_BUF];
    // SAFETY: `buf` holds `CS_PATH_BUF` initialised bytes, which is the length
    // argument the call is given, and `confstr` writes at most that many bytes,
    // its NUL terminator included.
    let written = unsafe { libc::confstr(libc::_CS_PATH, buf.as_mut_ptr().cast(), buf.len()) };
    // `written` counts the terminator glibc writes, so the string is the prefix
    // before it; a failed call (zero) and an over-long one fall out of the slice.
    // SAFETY: `confstr` NUL-terminated what it wrote inside `buf`, so every byte
    // before that terminator is data and the prefix is NUL-free.
    ShortCStr::from_slice(buf.get(..written.checked_sub(1)?)?).ok()
}

/// Parse the C `environ` array into a `Vec` of `(key, value)` pairs.
///
/// Skips entries without an `=` sign (same as `std::env::vars()`).
pub fn environ_snapshot() -> Vec<(ShortCStr, ShortCStr)> {
    // SAFETY: `environ` is a NULL-terminated array of C strings provided by the C runtime.
    let environ_ptr = unsafe { environ };
    let mut result = Vec::new();
    if environ_ptr.is_null() {
        return result;
    }
    let mut envp = environ_ptr;
    loop {
        // SAFETY: `environ` is a NULL-terminated array; we stop at NULL.
        let entry = unsafe { *envp };
        if entry.is_null() {
            break;
        }
        // SAFETY: `entry` points to a NUL-terminated C string from the environment;
        // environ strings live for the duration of the program.
        let cstr = unsafe { CStr::from_ptr(entry) };
        let short = ShortCStr::from(cstr);
        if let Some((key, value)) = short.split_once_byte(b'=') {
            result.push((key, value));
        }
        // SAFETY: environ is a NULL-terminated array; we check for NULL above.
        envp = unsafe { envp.add(1) };
    }
    result
}

// Module-level extern block for environ (accessible from any fn in this module).
unsafe extern "C" {
    static environ: *const *const libc::c_char;
}
