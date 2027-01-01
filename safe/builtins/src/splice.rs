// mutants: --test-lib
//! `splice` builtin — zero-copy move of bytes between two `%var` fds.
//!
//! `splice %in %out [COUNT] [--flags FLAG]...` moves bytes with
//! `splice(2)`: at least one end must be a pipe, no path is re-opened,
//! and the kernel uses and advances each fd's current position. A
//! short return is normal (a pipe fills or drains), so `splice_exec`
//! loops; with an explicit `COUNT` that means "up to `COUNT`", and the
//! printed total is authoritative. A `0` return is EOF (no writers on a
//! pipe input). In nonblocking mode — `SPLICE_F_NONBLOCK` or an
//! `O_NONBLOCK` fd — the kernel answers `EAGAIN` instead of `0` when it
//! would block, which is likewise treated as done with the bytes moved
//! so far. Prints the number of bytes moved.

pub mod parse;

use error_stack::Report;
use sys::{LocalFd, SyscallError};

use crate::error::BuiltinError;

const CHUNK: usize = 64 * 1024;

pub fn splice_exec(
    cfg: &parse::SpliceConfig,
    in_fd: &LocalFd,
    out_fd: &LocalFd,
) -> Result<usize, Report<BuiltinError>> {
    let mut total = 0usize;
    loop {
        let want = next_want(cfg.count, total);
        if want == 0 {
            break;
        }
        match in_fd.splice_to(out_fd, want, cfg.flags) {
            Ok(moved) => {
                if moved == 0 {
                    break;
                }
                total += moved;
            }
            // Nonblocking (`SPLICE_F_NONBLOCK` or an `O_NONBLOCK` fd)
            // answers `EAGAIN` when it would block, not `0`: done for
            // this pass, with whatever has already moved.
            Err(SyscallError::EAGAIN(_)) => break,
            Err(e) => {
                return Err(Report::new(e).change_context(BuiltinError::Syscall));
            }
        }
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
