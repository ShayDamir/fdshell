//! The fatal-expansion tag (task #798): a forked launch child whose
//! argument substitution fails on a nounset / `:?` leaf sends one memfd
//! tagged `fatal` over its dedicated report socket (task #842), instead
//! of `$_`. The parent's `postlaunch::finish_cmd` reads the first message:
//! `fatal` ends the run with status 1 (the child already printed the
//! report), `$_` is the ordinary last-word handoff. No sentinel exit code
//! exists — `_exit` truncates to 0..=255, all of which are legitimate
//! statuses — and a pipeline stage / subshell child dies with the fork
//! instead, so no tag is needed there.

// mutants: --include-test fdshell --include-test set_opts

use alloc::vec::Vec;
use core::ffi::CStr;
use error_stack::{Report, ResultExt, ensure};

use crate::error::child_process::ChildProcessError;
use crate::error::launch::LaunchError;
use crate::fd_read::Decision;
use sys::Pid;
use sys::ShortCStr;

const TAG: &[u8] = b"fatal";
const TAG_CSTR: &CStr = c"fatal";

/// Send the fatal tag as an empty memfd over the report socket.
// #[gamma::skip(try.propagate_to_unwrap, reason = "memfd_create and send_fd cannot fail in a test; no failure is injectable", tag = "equivalent")]
pub(crate) fn send(sock: &sys::LocalFd) -> Result<(), Report<ChildProcessError>> {
    let mem = sys::memfd::memfd_create().change_context(ChildProcessError::LastArgSend)?;
    sock.send_fd(&mem, TAG_CSTR)
        .change_context(ChildProcessError::LastArgSend)
}

/// The first message on a launch child's report socket.
pub(crate) enum First {
    Fatal,
    Word(ShortCStr),
}

/// Read the first message: `Ok(None)` when the child exited without
/// sending one, `Fatal` for the fatal tag, `Word` for the `$_` handoff.
// #[gamma::skip(try.propagate_to_unwrap, reason = "lseek to offset 0 on a fresh memfd cannot fail in a test; read_all fails only on an fd error no test can inject", tag = "unreachable")]
pub(crate) fn first(
    sock: &sys::LocalFd,
    child_pid: Pid,
) -> Result<Option<First>, Report<LaunchError>> {
    // #[gamma::skip(literal.int_increment, reason = "recv_fd overwrites the whole buffer before the tag is read", tag = "equivalent")]
    let mut tag_buf = [0u8; sys::shellfd::TAG_MAX];
    let (fd, tag) = match sock.recv_fd(&mut tag_buf, child_pid) {
        Ok(v) => v,
        Err(e) => {
            if matches!(e.current_context(), sys::RecvFdError::Closed) {
                return Ok(None);
            }
            return Err(e).change_context(LaunchError::LastArg);
        }
    };
    if tag.to_bytes() == TAG {
        return Ok(Some(First::Fatal));
    }
    ensure!(
        tag.to_bytes() == crate::last_arg::TAG_BYTES,
        LaunchError::Never
    );
    fd.lseek(0, sys::fcntl::SEEK_SET)
        .change_context(LaunchError::LastArg)?;
    ShortCStr::from_vec(read_all(&fd)?)
        .map(First::Word)
        .map(Some)
        .change_context(LaunchError::LastArg)
}

// #[gamma::skip(try.propagate_to_unwrap, reason = "read_to_end fails only on an fd error no test can inject, and the on_never arm it guards is unreachable", tag = "unreachable")]
fn read_all(fd: &sys::LocalFd) -> Result<Vec<u8>, Report<LaunchError>> {
    let mut data = Vec::new();
    crate::fd_read::read_to_end(
        &mut |buf| fd.read(buf),
        &mut |chunk| {
            data.extend_from_slice(chunk);
            Decision::Resume
        },
        &|err| Decision::Report(Report::new(*err).change_context(LaunchError::LastArg)),
        &|| Decision::Report(Report::new(LaunchError::Never)),
    )?;
    Ok(data)
}

#[cfg(test)]
mod tests;
