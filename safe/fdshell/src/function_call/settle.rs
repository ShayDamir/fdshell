use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use core::fmt::Write;
use error_stack::Report;

/// Settle the body's control at the call boundary: the function body is the loop
/// boundary (bash-measured), so a `break`/`continue` that escaped the body's own
/// loops has no loop left to act on at the caller level. Report the
/// outside-loop condition the site check prints and drop the signal, so the
/// caller's loop keeps running; `$?` stays the 0 the raise left, which is what
/// bash's failed `break`/`continue` leaves too (task #262).
pub(super) fn settle(control: Option<LoopControl>) -> Option<LoopControl> {
    match control {
        Some(LoopControl::Return) => None,
        Some(LoopControl::Break(_)) => {
            let report = Report::new(CmdError::BreakOutsideLoop);
            let _ = writeln!(crate::io::Stderr, "{report:?}");
            None
        }
        Some(LoopControl::Continue(_)) => {
            let report = Report::new(CmdError::ContinueOutsideLoop);
            let _ = writeln!(crate::io::Stderr, "{report:?}");
            None
        }
        other => other,
    }
}
