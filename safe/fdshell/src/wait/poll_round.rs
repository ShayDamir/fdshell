use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use sys::SyscallError;
use sys::poll::PollFd;

use super::round::PollEntry;
use crate::error::wait::WaitError;

/// Poll the round's descriptors, retrying a handled signal's `EINTR`, and
/// record each descriptor's `revents`.
pub(crate) fn poll_round(
    entries: &mut [PollEntry],
    timeout: i32,
) -> Result<usize, Report<WaitError>> {
    let mut fds: Vec<PollFd> = entries
        .iter()
        .map(|e| PollFd::new(e.raw, e.events))
        .collect();
    let n = poll_with_retry(&mut fds, timeout, sys::poll::poll)?;
    for (fd, e) in fds.iter().zip(entries.iter_mut()) {
        e.revents = fd.revents;
    }
    Ok(n)
}

/// Poll `fds`, re-polling after `EINTR` (handlers install without `SA_RESTART`,
/// so a caught signal interrupts the poll). A finite timeout is converted
/// once into a monotonic deadline, so an interrupt cannot extend the `after`
/// arms; `-1` stays `-1` on every attempt. `timeout` is `-1` or `>= 0`
/// (`round::build`).
fn poll_with_retry(
    fds: &mut [PollFd],
    timeout: i32,
    poll_fn: fn(&mut [PollFd], i32) -> Result<usize, SyscallError>,
) -> Result<usize, Report<WaitError>> {
    let deadline = if timeout == -1 {
        None
    } else {
        Some(
            sys::clock::monotonic_us().change_context(WaitError::Poll)?
                + (timeout.max(0) as u64) * 1000,
        )
    };
    loop {
        let ms = match deadline {
            Some(deadline) => remaining_ms(deadline)?,
            None => -1,
        };
        match poll_fn(fds, ms) {
            Ok(n) => return Ok(n),
            // A handled signal answers EINTR: re-poll with the time left.
            Err(err) if err.errno() == sys::errno::EINTR => continue,
            Err(err) => return Err(Report::new(err).change_context(WaitError::Poll)),
        }
    }
}

/// Milliseconds left before `deadline`; never negative, so the poll stays legal.
fn remaining_ms(deadline: u64) -> Result<i32, Report<WaitError>> {
    let now = sys::clock::monotonic_us().change_context(WaitError::Poll)?;
    Ok((deadline.saturating_sub(now) / 1000) as i32)
}

#[cfg(test)]
mod tests;
