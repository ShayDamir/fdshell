// mutants: --include-test fdshell --include-test history

//! `HISTFILE`: the startup read and the exit write — the only syscalls this task
//! makes, and the only file I/O in the module. Measured against bash 5.3.9 on this
//! host (2026-11-25), one rule per measurement:
//!
//! * **Nothing is written per command**: a session that `cat`ed its own `HISTFILE`
//!   mid-run saw only what the startup read had put there. The file is written **at
//!   exit**, and the `EXIT` trap runs **first** — its `cat` answered the old content —
//!   so the callers call the trap, then this.
//! * With `histappend` **off** (the default, measured) the file's content is
//!   **replaced** by the list; with it **on**, the file keeps its own content and only
//!   **the entries added during this session** are appended (measured on a
//!   pre-populated file, and on a `HISTFILE` assigned mid-session, where every entry is
//!   new and the pre-existing lines stayed).
//! * bash is **silent** about every file failure — an unwritable file, a directory, a
//!   missing path — so nothing here reports anything: the write is best-effort and no
//!   error variant is due (the plan's "if a report is due").
//! * A file bash **creates** gets mode **0600**; an existing file keeps its own mode
//!   (measured both).
//! * The cap keeps the newest lines of what it writes — `0` answers nothing, a negative
//!   or unparseable value answers no cap, and unset means the caller's `HISTSIZE` bound
//!   (`cap_of`).
//! * A file whose name was not `HISTFILE` at startup is left alone unless `histappend`
//!   is on (measured: the default leaves it untouched), and bash creates no file when it
//!   has nothing to write (measured with `HISTSIZE=0`, which records nothing at all).
//! * The cap counts **entries**; bash counts file **lines**, and the two differ only for
//!   an entry that holds a newline — which fdshell stores verbatim (README).

use alloc::collections::VecDeque;
use alloc::sync::Arc;
use alloc::vec::Vec;

use sys::fcntl::{O_APPEND, O_CLOEXEC, O_CREAT, O_TRUNC, O_WRONLY};
use sys::openat2::{OpenHow, open, openat2};
use sys::{AtFd, ExportedCStr, ShortCStr, SyscallError};

use crate::history::policy::Bound;

/// The mode bash gives a `HISTFILE` it creates.
const MODE: u64 = 0o600;

/// The chunk size of a read-to-EOF loop (`fd_read`'s).
const CHUNK: usize = 4096;

/// The startup read: the file's lines, oldest first, bounded — in the order the file holds
/// them, which is the order they were submitted. A file that cannot be opened or read seeds
/// an empty list, in bash's silence (measured).
pub(crate) fn read_lines(path: &ExportedCStr, bound: &Bound) -> VecDeque<ShortCStr> {
    let Some(text) = read_all(path) else {
        return VecDeque::new();
    };
    entries(Arc::new(text), bound)
}

/// The reading's rules, kept separate from the syscall so they stay pinnable in-process: one entry per line, a line the
/// file left empty is no entry, and the bound drops the oldest end (measured, `file`). Each line is a view of the
/// shared buffer, so a NUL drops only its own line.
pub(crate) fn entries(arc: Arc<Vec<u8>>, bound: &Bound) -> VecDeque<ShortCStr> {
    let mut list = VecDeque::new();
    let mut offset = 0;
    for line in arc.split(|byte| *byte == b'\n') {
        let range = offset..offset + line.len();
        offset += line.len() + 1;
        if !line.is_empty()
            && let Ok(entry) = ShortCStr::from_arc_range(Arc::clone(&arc), range)
        {
            list.push_back(entry);
        }
    }
    bound.trim(&mut list);
    list
}

/// The entries this write hands over: with `histappend` on, only the ones added during
/// this session (`from` is where the startup read ended); with the default, the whole
/// list.
pub(crate) fn to_write(append: bool, list: &VecDeque<ShortCStr>, from: usize) -> Vec<ShortCStr> {
    if append {
        return list.iter().skip(from).cloned().collect();
    }
    list.iter().cloned().collect()
}

/// Whether the exit write touches the filesystem at all, measured: a file whose name was
/// not `HISTFILE` at startup is left alone unless `histappend` is on (the default leaves
/// it untouched), and nothing to write means no syscall — bash created no file when it had
/// recorded nothing at all (`HISTSIZE=0`). `seen` is the file bash knew at startup.
pub(crate) fn should_write(append: bool, seen: bool, lines: &[ShortCStr]) -> bool {
    if !append && !seen {
        return false;
    }
    !lines.is_empty()
}

/// The payload: every entry verbatim plus the newline every measurement shows on every
/// line, capped to the newest `cap` of them.
pub(crate) fn payload(cap: &Bound, lines: &[ShortCStr]) -> Vec<u8> {
    let mut out = Vec::new();
    for line in kept(cap, lines) {
        let Ok(bytes) = line.as_bytes() else {
            continue;
        };
        out.extend_from_slice(bytes);
        out.push(b'\n');
    }
    out
}

/// The newest `cap` entries of `lines`.
fn kept<'a>(cap: &Bound, lines: &'a [ShortCStr]) -> &'a [ShortCStr] {
    let Bound::Keep(keep) = cap else {
        return lines;
    };
    let start = lines.len().saturating_sub(*keep);
    lines.get(start..).unwrap_or(lines)
}

/// The open flags the two write shapes get, summed as `redirect::direction` sums them (a `|`
/// over disjoint bits is an equivalent mutant): `histappend` appends to the file, the default
/// replaces its content, and `O_CLOEXEC` is the sys crate's own rule (STYLE §5.2).
fn flags(append: bool) -> i32 {
    let shape = if append { O_APPEND } else { O_TRUNC };
    O_WRONLY + O_CREAT + shape
}

/// The write's two syscalls: the open with the flags the rules chose, then the payload in
/// one write. The exit write ignores the answer (bash's silence, measured); the explicit
/// `history -w`/`-a` flags answer it with rc 1 (measured), so the failure travels.
pub(crate) fn write(path: &ExportedCStr, append: bool, payload: &[u8]) -> Result<(), SyscallError> {
    let fd = openat2(AtFd::cwd(), path, &OpenHow::new(flags(append) as u64, MODE))?;
    fd.write_all(payload)
}

/// The read's syscalls: the whole file, or nothing at all. `O_CLOEXEC` is the only
/// flag it needs (STYLE §5.2), so the call names it alone — summing it with the zero
/// `O_RDONLY` is a `+` that carries no rule (LESSONS: "An `O_RDONLY` (== 0) flag is
/// inert and makes a `|` flag expression unkillable").
pub(crate) fn read_all(path: &ExportedCStr) -> Option<Vec<u8>> {
    let fd = open(path, O_CLOEXEC).ok()?;
    let mut out = Vec::new();
    let mut buf = [0u8; CHUNK];
    loop {
        let Ok(read) = fd.read(&mut buf) else {
            return None;
        };
        if read == 0 {
            break;
        }
        out.extend_from_slice(buf.get(..read)?);
    }
    Some(out)
}

#[cfg(test)]
mod tests;
