//! The transport of the `:=` report channel (task #153): one memfd per recorded
//! write, tagged `:=`, over the capture socket the `$_` report already uses (see
//! [`crate::last_arg`], whose `send`/`recv` pair this mirrors). The payload is the
//! `NAME\0VALUE` pair — `ShortCStr` never holds a NUL (STYLE §6.3), so the
//! separator is unique and the pair round-trips through [`decode`].

// mutants: --test-lib

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ffi::CStr;
use error_stack::{Report, ResultExt};

use sys::ShortCStr;

use crate::error::child_process::ChildProcessError;
use crate::error::launch::LaunchError;
use crate::fd_read::Decision;
use crate::last_arg::MAX_REPORT_BYTES;

use super::{TAG, Write};

/// The channel's tag, as the `CStr` the socket layer wants; it is the `:=`
/// operator whose assignment a message carries.
const TAG_CSTR: &CStr = c":=";

/// Send one recorded write as its own message: the `NAME\0VALUE` pair in a
/// memfd, tagged [`TAG`], written piece by piece (name, separator, value).
// #[gamma::skip(try.propagate_to_unwrap, reason = "memfd_create, as_bytes, write_all and send_fd cannot fail in a test; no failure is injectable", tag = "equivalent")]
pub(crate) fn send(
    sock: &sys::LocalFd,
    (name, value): &Write,
) -> Result<(), Report<ChildProcessError>> {
    let mem = sys::memfd::memfd_create().change_context(ChildProcessError::ReportSend)?;
    mem.write_all(
        name.as_bytes()
            .change_context(ChildProcessError::ReportSend)?,
    )
    .change_context(ChildProcessError::ReportSend)?;
    mem.write_all(&[0])
        .change_context(ChildProcessError::ReportSend)?;
    mem.write_all(
        value
            .as_bytes()
            .change_context(ChildProcessError::ReportSend)?,
    )
    .change_context(ChildProcessError::ReportSend)?;
    sock.send_fd(&mem, TAG_CSTR)
        .change_context(ChildProcessError::ReportSend)?;
    Ok(())
}

/// Receive one report message; `Ok(None)` ends the drain — either the peer has
/// closed (the child exited or execed, so its socket end is gone) or the message
/// carries a tag that is not ours, which the drain's caller guarantees cannot
/// happen on the tail it owns.
pub(crate) fn recv(
    sock: &sys::LocalFd,
    child_pid: sys::Pid,
) -> Result<Option<Write>, Report<LaunchError>> {
    // #[gamma::skip(literal.int_increment, reason = "recv_fd overwrites the whole buffer before the tag is read", tag = "equivalent")]
    let mut buf = [0u8; sys::shellfd::TAG_MAX];
    let (fd, tag) = match sock.recv_fd(&mut buf, child_pid) {
        Ok(pair) => pair,
        Err(err) if matches!(err.current_context(), sys::RecvFdError::Closed) => return Ok(None),
        Err(err) => return Err(err).change_context(LaunchError::ReportRecv),
    };
    if tag.to_bytes() != TAG {
        return Ok(None);
    }
    let write = read(&fd)?;
    Ok(Some(write))
}

/// Read one received message's payload back into the pair it carries. The capture
/// loop calls this on an fd it has already received and matched to the channel's
/// tag (task #153).
pub(crate) fn read(fd: &sys::LocalFd) -> Result<Write, Report<LaunchError>> {
    // The memfd's offset is shared with the sender, which left it at EOF.
    // #[gamma::skip(try.propagate_to_unwrap, reason = "lseek to offset 0 on a fresh memfd cannot fail in a test", tag = "equivalent")]
    fd.lseek(0, sys::fcntl::SEEK_SET)
        .change_context(LaunchError::ReportRecv)?;
    let mut data = Vec::new();
    crate::fd_read::read_to_end(
        &mut |buf| fd.read(buf),
        &mut |chunk| {
            if data.len() + chunk.len() > MAX_REPORT_BYTES {
                Decision::Report(Report::new(LaunchError::ReportTooLarge))
            } else {
                data.extend_from_slice(chunk);
                Decision::Resume
            }
        },
        // The socket read is reported, not resumed: as for `$_`, this is a
        // child-to-parent handoff and no signal is expected on it.
        &|err| Decision::Report(Report::new(*err).change_context(LaunchError::ReportRecv)),
        &|| Decision::Report(Report::new(LaunchError::ReportRecv)),
    )?;
    decode(&Arc::new(data)).ok_or(Report::new(LaunchError::ReportRecv))
}

/// The payload's two halves; `None` when the wire holds no separator.
fn decode(wire: &Arc<Vec<u8>>) -> Option<(ShortCStr, ShortCStr)> {
    let sep = wire.iter().position(|byte| *byte == 0)?;
    // `sep` is the first NUL, so the name half never holds one and the
    // range is always in bounds: this call cannot fail.
    // #[gamma::skip(try.propagate_to_unwrap, reason = "the name half is bounded by the first NUL, so from_arc_range cannot fail", tag = "equivalent")]
    let name = ShortCStr::from_arc_range(Arc::clone(wire), 0..sep).ok()?;
    let value = ShortCStr::from_arc_range(Arc::clone(wire), sep + 1..wire.len()).ok()?;
    Some((name, value))
}

#[cfg(test)]
mod tests;
