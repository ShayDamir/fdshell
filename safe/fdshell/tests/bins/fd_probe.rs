// mutants: -C --test fdcontract -- -E 'binary(fdcontract)'

//! The third-party child of the fd hand-off contract (README "The fd hand-off
//! contract for prompt decorators"), i.e. a program that "knows the protocol" and is
//! **not** fdshell — the shape README's decisions name for the env and argv forms.
//! It reports what only a receiver can see: the number it was handed, whether that
//! number is a live descriptor **in its own fd table**, whether the close-on-exec bit
//! is set on it, and work done relative to it.
//!
//! Arguments: `[--fd=<n> | --dirfd=<n> | <n>] [close]`; with no number it reads the
//! injected `FDSHELL_DIRFD`. One lower-case label per fact, so the rows assert with
//! `contains`: `arg <word exactly as received>`, `env <n>`, `fd <n> <live|ebadf>`,
//! `cloexec <yes|no>`, `ino <n>`, `ent <name>` per directory entry, `fd0 <n>` (the
//! descriptor a redirect handed the child), `closed`.
//!
//! Sibling of `exec_ok.rs`/`env_print.rs`/`arg_print.rs`: `build.rs` compiles it with
//! plain `rustc` and no dependencies, so the few `extern "C"` declarations below are
//! legitimate — STYLE §5.1/§7.1 bind the three crates, not a test helper. The rows are
//! `safe/fdshell/tests/fdcontract.rs`.

use std::fs::File;
use std::io::Write;
use std::mem;
use std::os::fd::FromRawFd;
use std::os::unix::fs::MetadataExt;

unsafe extern "C" {
    fn fcntl(fd: i32, cmd: i32) -> i32;
    fn close(fd: i32) -> i32;
    fn getdents64(fd: i32, buf: *mut u8, count: usize) -> isize;
}

/// `F_GETFD`, and the one bit of it the contract cares about (STYLE §5.12).
const F_GETFD: i32 = 1;
const FD_CLOEXEC: i32 = 1;

/// The argv word's number: the glued spellings the decorator parses, or a bare word.
fn number(word: &str) -> Option<i32> {
    let digits = word
        .strip_prefix("--fd=")
        .or_else(|| word.strip_prefix("--dirfd="))
        .unwrap_or(word);
    digits.parse::<i32>().ok()
}

/// One `ent` line per `getdents64` entry — the entry **set**, never the order, which
/// is filesystem-dependent (LESSONS: "A script decorator adopts a handed fd by a
/// relative `openat2`, not by `import_fd` (task #671)"). Record layout: `d_reclen` at
/// 16, `d_type` at 18, `d_name` at 19 — the same offsets `unsafe/sys/src/getdents64.rs`
/// uses; records are delimited by each record's own `d_reclen`.
fn list(n: i32) {
    let mut buf = vec![0u8; 8192];
    // SAFETY: `buf` is writable memory of exactly the length passed to it; a bad fd
    // answers -1/EBADF, which the `len <= 0` arm reports.
    let len = unsafe { getdents64(n, buf.as_mut_ptr(), buf.len()) };
    if len <= 0 {
        println!("getdents64 {len}");
        return;
    }
    let mut off = 0usize;
    while off + 19 <= len as usize {
        let reclen = u16::from_ne_bytes([buf[off + 16], buf[off + 17]]) as usize;
        // `d_name` starts at 19, so a record shorter than the fixed fields cannot be read;
        // the guard is what makes the slice below provably in bounds (`reclen == 0`, the end
        // of the scan, is one of its cases).
        if reclen < 19 {
            break;
        }
        let end = off + reclen;
        let raw = &buf[off + 19..end];
        let name = match raw.iter().position(|b| *b == 0) {
            Some(k) => &raw[..k],
            None => raw,
        };
        println!("ent {}", String::from_utf8_lossy(name));
        off = end;
    }
}

/// The descriptor's own facts, as only the process owning the fd table can see them:
/// `fcntl` answers `EBADF` for a number that never crossed the `exec()`, and `fstat`
/// and `getdents64` are work done **relative to** the number.
fn report(n: i32) {
    // SAFETY: `F_GETFD` takes no argument pointer; a number that is not a descriptor in
    // this process answers -1/EBADF, which the `flags < 0` arm reports.
    let flags = unsafe { fcntl(n, F_GETFD) };
    if flags < 0 {
        println!("fd {n} ebadf");
        return;
    }
    println!("fd {n} live");
    println!(
        "cloexec {}",
        if flags & FD_CLOEXEC != 0 { "yes" } else { "no" }
    );
    // SAFETY: the fd is live here (`fcntl` answered above) and is *not* owned by the
    // helper — the `mem::forget` below keeps `File`'s drop from closing it.
    let owned = unsafe { File::from_raw_fd(n) };
    if let Ok(md) = owned.metadata() {
        println!("ino {}", md.ino());
    }
    mem::forget(owned);
    list(n);
}

/// The descriptor the child was **handed** by a redirection: what a policed redirect
/// target lands on, seen from inside the child. `err` when fd 0 is not stat-able.
fn fd0() {
    // SAFETY: fd 0 is *not* owned by the helper — the `mem::forget` below keeps `File`'s
    // drop from closing it; a number that is not a descriptor only makes `metadata()`
    // answer `Err`, which the `err` arm reports.
    let owned = unsafe { File::from_raw_fd(0) };
    match owned.metadata() {
        Ok(md) => println!("fd0 {}", md.ino()),
        Err(_) => println!("fd0 err"),
    }
    mem::forget(owned);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    for word in &args {
        println!("arg {word}");
    }
    let n = match args.first().map(String::as_str).and_then(number) {
        Some(n) => n,
        None => match std::env::var("FDSHELL_DIRFD")
            .ok()
            .and_then(|v| v.parse().ok())
        {
            Some(n) => {
                println!("env {n}");
                n
            }
            None => -1,
        },
    };
    report(n);
    fd0();
    std::io::stdout().flush().ok();
    if args.iter().any(|a| a == "close") {
        // SAFETY: the receiver owns the descriptor it was handed (STYLE §5.13), so closing
        // it is this process's business; a number that is not one of its own descriptors
        // safely answers -1/EBADF, which is what the printed number reports.
        println!("closed {}", unsafe { close(n) });
        std::io::stdout().flush().ok();
    }
}
