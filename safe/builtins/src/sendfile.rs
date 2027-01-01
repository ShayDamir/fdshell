// mutants: --test-lib
//! `sendfile` builtin — zero-copy send of bytes between two `%var` fds.
//!
//! `sendfile %in %out [COUNT]` sends bytes with `sendfile(2)`: the
//! kernel copies without routing bytes through userspace, and no path is
//! re-opened. The kernel uses and advances the input fd's current
//! position, and the input must be a regular file. A short return is
//! normal, so `sendfile_exec` loops; with an explicit `COUNT` that means
//! "up to `COUNT`", and the printed total is authoritative. Prints the
//! number of bytes sent.

pub mod parse;

use error_stack::{Report, ResultExt};
use sys::LocalFd;

use crate::error::BuiltinError;

const CHUNK: usize = 64 * 1024;

pub fn sendfile_exec(
    cfg: &parse::SendfileConfig,
    in_fd: &LocalFd,
    out_fd: &LocalFd,
) -> Result<usize, Report<BuiltinError>> {
    let mut total = 0usize;
    loop {
        let want = next_want(cfg.count, total);
        if want == 0 {
            break;
        }
        let sent = in_fd
            .sendfile_to(out_fd, want)
            .change_context(BuiltinError::Syscall)?;
        if sent == 0 {
            break;
        }
        total += sent;
    }
    Ok(total)
}

/// Bytes to request next: the remaining `COUNT` (capped at `CHUNK`),
/// or a full `CHUNK` when `COUNT` is omitted. `0` only for an explicit
/// `COUNT` already reached.
fn next_want(target: Option<u64>, total: usize) -> usize {
    match target {
        Some(t) => core::cmp::min(t.saturating_sub(total as u64), CHUNK as u64) as usize,
        None => CHUNK,
    }
}

#[cfg(test)]
mod tests;
