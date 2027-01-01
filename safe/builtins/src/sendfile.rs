// mutants: --test-lib
//! `sendfile` builtin — zero-copy send of bytes between two `%var` fds.
//!
//! `sendfile %in %out [COUNT]` sends bytes with `sendfile(2)`: the
//! kernel copies without routing bytes through userspace, and no path is
//! re-opened. The kernel uses and advances the input fd's current
//! position, and the input must be a regular file. A short return is
//! normal, so `sendfile_exec` loops; with an explicit `COUNT` that means
//! "up to `COUNT`", and the printed total is authoritative. An
//! `O_NONBLOCK` destination answers `EAGAIN` when it would block; that
//! is done with the bytes sent so far, not an error. Prints the number
//! of bytes sent.

pub mod parse;

use error_stack::Report;
use sys::LocalFd;

use crate::error::BuiltinError;

pub fn sendfile_exec(
    cfg: &parse::SendfileConfig,
    in_fd: &LocalFd,
    out_fd: &LocalFd,
) -> Result<usize, Report<BuiltinError>> {
    crate::transfer::transfer(cfg.count, &mut |want| in_fd.sendfile_to(out_fd, want))
}

#[cfg(test)]
mod tests;
