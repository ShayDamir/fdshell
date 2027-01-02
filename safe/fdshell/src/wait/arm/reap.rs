// mutants: --include-test fdshell --include-test wait

use core::fmt::Write;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;
use sys::{LocalFd, Origin, Trace};

use crate::error::wait::WaitError;
use crate::parse::wait_block::WaitArm;
use crate::state::{FdVar, ShellState};

/// The arm child: bind the matched fd to `?`, point the capture socket at the
/// parent, run the arm body, and exit with its status.
pub(super) fn child_main(
    arm: &WaitArm,
    raw: Option<i32>,
    child_end: LocalFd,
    control_write: LocalFd,
    cell: &ForkCell<ShellState>,
) -> Result<i32, Report<WaitError>> {
    if let Some(raw) = raw {
        let fd = sys::dup::dup_cloexec(raw).change_context(WaitError::ArmFork)?;
        let mut s = cell.borrow_mut().change_context(WaitError::Never)?;
        s.fds.insert(
            c"?".into(),
            FdVar {
                fd,
                trace: Trace::boundary(Origin::Shell),
            },
        );
    }
    {
        let mut s = cell.borrow_mut().change_context(WaitError::Never)?;
        s.set_shell_sock(child_end);
    }
    sys::shellfd::set_capture_active(true);
    match crate::repl::run_script(&arm.body, cell) {
        Ok(Some(control)) => super::control::write(&control_write, &control),
        Ok(None) => {}
        Err(report) => {
            let _ = writeln!(crate::io::Stderr, "{report:?}");
        }
    }
    let code = cell
        .borrow()
        .change_context(WaitError::Never)?
        .last_status
        .exit_code();
    Ok(code)
}
