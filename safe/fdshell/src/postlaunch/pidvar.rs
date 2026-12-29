// mutants: --include-test fdshell --include-test job_control

//! The named pidvar job's launch (`cmd &>&name` / `&>|&name`), split out of
//! `postlaunch.rs` for its line budget (STYLE §2.9's sibling layout, the `job_control`
//! sibling's own pattern): the job joins the named table under its task name, its `[n] pid`
//! launch line is said at the launch (task #695), and the shell carries on with the
//! launch's own status — a named launch is not waited for here, and its captures and
//! report channel ride in the table for the `waitpid &name` arm to close out.

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::capture::Capture;
use crate::error::cmd::CmdError;
use crate::job_control::notify;
use crate::launch::LaunchOutcome;
use crate::state::ShellState;
use sys::ScriptText;
use sys::ShortCStr;
use sys::siginfo::WaitStatus;

/// The named arm of `finish_cmd`: record the job, say its launch line, answer 0. The
/// launch line's number is the stamp `Jobs` gave at insert, so `fg %n` names this job.
// gamma-equivalent: literal.int_increment on `0` -> `1`; invariant: Jobs stamps the Task's launch_seq at insert, overwriting this value; re-derive when: the reason's invariant stops holding
// #[gamma::skip(literal.int_increment, reason = "Jobs stamps the Task's launch_seq at insert, overwriting this value", tag = "equivalent")]
pub(crate) fn run(
    name: ShortCStr,
    captures: Vec<Capture>,
    outcome: LaunchOutcome,
    text: &ScriptText,
    state: &mut ShellState,
) -> Result<WaitStatus, Report<CmdError>> {
    state.last_bg_pid = Some(outcome.child_pid);
    let launch_seq = state.jobs.insert_named(
        name,
        crate::task::Task {
            pidfd: outcome.pidfd,
            capture_fd: outcome.capture_fd,
            report_fd: outcome.report_fd,
            child_pid: outcome.child_pid,
            captures,
            cmd: text.data.clone(),
            // The launch number is stamped by `Jobs` at insert.
            launch_seq: 0,
        },
    );
    notify::launch(state, launch_seq, outcome.child_pid)
        .change_context(CmdError::JobControlWriteFailed)?;
    Ok(WaitStatus::Exited(0))
}

#[cfg(test)]
mod tests;
