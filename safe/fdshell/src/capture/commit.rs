// mutants: --test-lib
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::error::capture::CaptureError;
use crate::state::{FdArrayEntry, FdVar, ShellState};
use sys::{LocalFd, ShortCStr};

use super::{Capture, do_captures};

/// A received fd: the target var and the value it carries.
pub struct CapturedFd {
    pub var: ShortCStr,
    pub value: CapturedValue,
}

pub enum CapturedValue {
    Fd(FdVar),
    Array(Vec<FdArrayEntry>),
}

impl ShellState {
    /// Commit captured fds into state: scalars into `fds`, entries into `arrays`.
    pub(crate) fn commit_captured(
        &mut self,
        captured: Vec<CapturedFd>,
    ) -> Result<(), Report<CaptureError>> {
        for c in captured {
            match c.value {
                CapturedValue::Fd(fdvar) => {
                    self.set_fd_var(c.var, fdvar)
                        .change_context(CaptureError::FdScopeSave)?;
                }
                CapturedValue::Array(entries) => {
                    self.commit_captured_array(c.var, entries)
                        .change_context(CaptureError::FdScopeSave)?;
                }
            }
        }
        Ok(())
    }
}

/// Receive, match and commit captures in one step.
pub fn capture_and_commit(
    capture_fd: LocalFd,
    expected_pid: sys::Pid,
    captures: Vec<Capture>,
    state: &mut ShellState,
) -> Result<(), Report<CaptureError>> {
    let captured = do_captures(capture_fd, expected_pid, captures, state)?;
    state.commit_captured(captured)
}
