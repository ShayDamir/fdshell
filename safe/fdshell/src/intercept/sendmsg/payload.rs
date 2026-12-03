// mutants: -C --lib -C --test -C sendmsg -- -E 'test(/^intercept::sendmsg/) | binary(sendmsg)'

//! `sendmsg` payload construction: inline `--msg` or `--msgfd %var COUNT`.

use alloc::vec;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use super::parse::Parsed;
use crate::error::cmd::sendmsg::SendmsgError;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

/// Build the payload bytes. NUL bytes in a `--msgfd` payload are an error:
/// the payload travels as a string var on the receive side.
pub(super) fn build(
    parsed: &Parsed,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<u8>, Report<SendmsgError>> {
    let Some((var, count)) = &parsed.msgfd else {
        return Ok(parsed.msg.clone().unwrap_or_default());
    };
    let name = var.strip_prefix(b"%").ok_or(SendmsgError::SendmsgFds)?;
    let fd = {
        let state = cell.borrow().change_context(SendmsgError::SendmsgFds)?;
        state
            .fds
            .get(&name)
            .ok_or(SendmsgError::FdNotSet)
            .change_context(SendmsgError::SendmsgFds)?
            .fd
            .try_clone()
            .change_context(SendmsgError::SendmsgFds)?
    };
    let mut buf = vec![0u8; *count];
    let n = fd
        .read_all(&mut buf)
        .change_context(SendmsgError::SendmsgSyscall)?;
    buf.truncate(n);
    if buf.contains(&0) {
        return Err(SendmsgError::SendmsgBadPayload.into());
    }
    Ok(buf)
}
