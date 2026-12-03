// mutants: -C --lib -C --test -C sendmsg -- -E 'test(/^intercept::sendmsg/) | binary(sendmsg)'

//! The `--fd %var` operands of `sendmsg`, on their own so the runner that owns the
//! send stays inside the line budget (STYLE §2.2): each name is the shell's own fd
//! var, duped for the message while the var keeps its own descriptor.

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use sys::ShortCStr;

use crate::error::cmd::sendmsg::SendmsgError;
use crate::state::ShellState;
use sys::LocalFd;
use sys::fork_cell::ForkCell;

pub(super) fn collect_fds(
    vars: &[ShortCStr],
    cell: &ForkCell<ShellState>,
) -> Result<Vec<LocalFd>, Report<SendmsgError>> {
    let mut fds = Vec::new();
    for var in vars {
        let name = var.strip_prefix(b"%").ok_or(SendmsgError::SendmsgFds)?;
        let state = cell.borrow().change_context(SendmsgError::SendmsgFds)?;
        let fd = state
            .fds
            .get(&name)
            .ok_or(SendmsgError::FdNotSet)
            .change_context(SendmsgError::SendmsgFds)?
            .fd
            .try_clone()
            .change_context(SendmsgError::SendmsgFds)?;
        fds.push(fd);
    }
    Ok(fds)
}
