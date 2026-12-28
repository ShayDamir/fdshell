//! `$_` reporting: a foreground child reports its last expanded word (or the
//! command name when it has no arguments) to the parent over the capture
//! socket, as a memfd tagged `$_`. The parent stores it in the `_` variable.
//! The rule itself lives here as one function ([`last_word`]), shared by every
//! surface that reports `$_`.

// mutants: --include-test fdshell --include-test last_arg

use alloc::vec::Vec;
use core::ffi::CStr;
use error_stack::{Report, ResultExt, ensure};

use crate::error::child_process::ChildProcessError;
use crate::error::launch::LaunchError;
use crate::fd_read::Decision;
use sys::Pid;
use sys::ShortCStr;

pub(crate) const TAG_BYTES: &[u8] = b"$_";
const TAG: &[u8] = TAG_BYTES;

/// The most a child-to-parent report (`$_` or `:=`) may carry: both payloads
/// are shell words, so a fixed bound keeps a direct child from forcing the
/// shell to allocate an unbounded memfd (task #843). Shared by
/// `state/report/socket.rs`, which mirrors this module's send/recv pair.
pub(crate) const MAX_REPORT_BYTES: usize = 1024 * 1024;

/// THE rule: the last word the command consumed; `fallback` (the command word)
/// only when it consumed no operand words at all. A fully quoted word that
/// expands to nothing is an (empty) field and wins over the fallback.
pub(crate) fn last_word(words: &[ShortCStr], fallback: &ShortCStr) -> ShortCStr {
    words.last().cloned().unwrap_or_else(|| fallback.clone())
}

/// The same rule behind a per-site mapping of its operands (`unset`'s name shape).
pub(crate) fn last_word_by<T>(
    words: &[T],
    map: &dyn Fn(&T) -> ShortCStr,
    fallback: &ShortCStr,
) -> ShortCStr {
    words.last().map_or_else(|| fallback.clone(), map)
}

/// Send `word` to the parent as the `$_` message.
// #[gamma::skip(try.propagate_to_unwrap, reason = "memfd_create, as_bytes, write_all and send_fd cannot fail in a test; no failure is injectable", tag = "equivalent")]
pub(crate) fn send(sock: &sys::LocalFd, word: &ShortCStr) -> Result<(), Report<ChildProcessError>> {
    let mem = sys::memfd::memfd_create().change_context(ChildProcessError::LastArgSend)?;
    let bytes = word
        .as_bytes()
        .change_context(ChildProcessError::LastArgSend)?;
    mem.write_all(bytes)
        .change_context(ChildProcessError::LastArgSend)?;
    sock.send_fd(&mem, c"$_")
        .change_context(ChildProcessError::LastArgSend)?;
    Ok(())
}

/// Receive the `$_` message from `child_pid`. `Ok(None)` when the child
/// exited without sending one (substitution failed).
pub(crate) fn recv(
    sock: &sys::LocalFd,
    child_pid: Pid,
) -> Result<Option<ShortCStr>, Report<LaunchError>> {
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
    ensure!(tag.to_bytes() == TAG, LaunchError::Never);
    // The memfd's offset is shared with the sender, which left it at EOF.
    // #[gamma::skip(try.propagate_to_unwrap, reason = "lseek to offset 0 on a fresh memfd cannot fail in a test", tag = "equivalent")]
    fd.lseek(0, sys::fcntl::SEEK_SET)
        .change_context(LaunchError::LastArg)?;
    let word = read_all(&fd)?;
    ShortCStr::from_vec(word)
        .map(Some)
        .change_context(LaunchError::LastArg)
}

/// Reserved tag: capture matching must never treat it as a user capture.
pub(crate) fn is_tag(tag: &CStr) -> bool {
    tag.to_bytes() == TAG
}

fn read_all(fd: &sys::LocalFd) -> Result<Vec<u8>, Report<LaunchError>> {
    let mut data = Vec::new();
    crate::fd_read::read_to_end(
        &mut |buf| fd.read(buf),
        &mut |chunk| {
            if data.len() + chunk.len() > MAX_REPORT_BYTES {
                Decision::Report(Report::new(LaunchError::LastArgTooLarge))
            } else {
                data.extend_from_slice(chunk);
                Decision::Resume
            }
        },
        // The socket read is reported, not resumed: `$_` is a child-to-parent
        // handoff, no signal is expected on it, and the chain is this site's own
        // (task #581's policy table).
        &|err| Decision::Report(Report::new(*err).change_context(LaunchError::LastArg)),
        &|| Decision::Report(Report::new(LaunchError::Never)),
    )?;
    Ok(data)
}

#[cfg(test)]
mod tests;
