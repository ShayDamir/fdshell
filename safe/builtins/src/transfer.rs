// mutants: --test-lib
//! The shared chunked-transfer loop for the zero-copy builtins
//! (`splice`, `sendfile`), written once so the two copies cannot drift
//! apart — the `EAGAIN` fix of #932 had to land in both by hand.
//!
//! The kernel advances each fd's position as bytes move and `total`
//! retains what has moved, so re-issuing the same recomputed request
//! after an interruption is sound. A handled signal answers `EINTR`
//! (handlers install without `SA_RESTART`), and retrying it defers the
//! trap action until the builtin returns, at the statement boundary —
//! the same deferral as `write_all`. An `EAGAIN` from a nonblocking
//! end is done for this pass with the bytes moved so far, and a `0`
//! return is EOF. The returned `total` is authoritative.

use error_stack::Report;
use sys::SyscallError;

use crate::error::BuiltinError;

const CHUNK: usize = 64 * 1024;

/// Move up to `count` bytes (or to EOF when `count` is `None`) through
/// `step`, one request of at most `CHUNK` bytes at a time. `EINTR`
/// retries the same request, `EAGAIN` stops with the bytes moved so
/// far, and `0` stops at EOF. Any other error is reported with
/// `BuiltinError::Syscall` context.
pub(crate) fn transfer(
    count: Option<u64>,
    step: &mut dyn FnMut(usize) -> Result<usize, SyscallError>,
) -> Result<usize, Report<BuiltinError>> {
    let mut total = 0usize;
    loop {
        let want = next_want(count, total);
        if want == 0 {
            break;
        }
        match step(want) {
            Ok(moved) => {
                if moved == 0 {
                    break;
                }
                total += moved;
            }
            Err(e) if e.errno() == sys::errno::EINTR => continue,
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
