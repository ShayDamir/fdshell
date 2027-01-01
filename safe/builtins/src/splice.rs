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
use sys::LocalFd;

use crate::error::BuiltinError;

pub fn splice_exec(
    cfg: &parse::SpliceConfig,
    in_fd: &LocalFd,
    out_fd: &LocalFd,
) -> Result<usize, Report<BuiltinError>> {
    crate::transfer::transfer(cfg.count, &mut |want| {
        in_fd.splice_to(out_fd, want, cfg.flags)
    })
}

#[cfg(test)]
mod tests;
