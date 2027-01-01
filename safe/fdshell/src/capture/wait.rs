// mutants: --test-lib

use error_stack::{Report, ResultExt};

use crate::error::capture::CaptureError;
use sys::{
    LocalFd, SyscallError,
    poll::{POLLIN, PollFd},
};

/// The monotonic deadline `grace_us` from now.
pub(super) fn deadline(grace_us: u64) -> Result<u64, Report<CaptureError>> {
    Ok(sys::clock::monotonic_us().change_context(CaptureError::ReceiveFailed)? + grace_us)
}

/// Wait until `fd` has data or `deadline` passes; `true` when data is ready.
///
/// `poll` only waits for data: a closed peer is the caller's `Closed` arm,
/// not a `POLLHUP` short-circuit here.
pub(super) fn wait_for_more(fd: &LocalFd, deadline: u64) -> Result<bool, Report<CaptureError>> {
    wait_with_poll(fd, deadline, sys::poll::poll)
}

fn wait_with_poll(
    fd: &LocalFd,
    deadline: u64,
    poll_fn: fn(&mut [PollFd], i32) -> Result<usize, SyscallError>,
) -> Result<bool, Report<CaptureError>> {
    let mut fds = [PollFd::new(fd.as_raw(), POLLIN)];
    loop {
        match poll_fn(&mut fds, remaining_ms(deadline)?) {
            Ok(0) => return Ok(false),
            Ok(_) => return Ok(true),
            // A handled signal answers EINTR: re-poll with the time left.
            Err(err) if err.errno() == sys::errno::EINTR => continue,
            Err(err) => {
                return Err(Report::new(err).change_context(CaptureError::ReceiveFailed));
            }
        }
    }
}

/// Milliseconds left before `deadline`; never negative, so the poll stays legal.
fn remaining_ms(deadline: u64) -> Result<i32, Report<CaptureError>> {
    let now = sys::clock::monotonic_us().change_context(CaptureError::ReceiveFailed)?;
    Ok((deadline.saturating_sub(now) / 1000) as i32)
}

#[cfg(test)]
mod tests;
