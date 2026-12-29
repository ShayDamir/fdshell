// mutants: --include-test fdshell --include-test job_control

//! The stop's two effects (task #18): the job joins the table — its pidfd
//! comes along, and so does whatever capture channel, report channel and
//! captures it was launched with, to be closed out when the job really
//! finishes — and the prompt reports it. **The terminal comes back
//! first**, before the report's bytes: the shell is the job's group's
//! rival for the terminal at this moment, and a background group's write
//! is policed with `SIGTTOU` (measured 2026-11-30: writing first gets
//! the bytes onto the wire and stops the shell on the way to its own
//! report). bash reports from the same moment; only the order is ours.

use error_stack::{Report, ResultExt};

use crate::error::launch::LaunchError;
use crate::parse::CommandLine;
use crate::state::ShellState;
use crate::state::jobs::list::{JobRow, JobState};
use crate::state::jobs::spec;
use crate::task;
use sys::ScriptText;

// gamma-equivalent: literal.int_increment on `0` -> `1`; invariant: Jobs stamps the Task's launch_seq at insert, overwriting this value; the JobRow's is unused by render; re-derive when: the reason's invariant stops holding
// #[gamma::skip(literal.int_increment, reason = "Jobs stamps the Task's launch_seq at insert, overwriting this value; the JobRow's is unused by render", tag = "equivalent")]
pub(super) fn record_and_report(
    cmdline: CommandLine,
    text: &ScriptText,
    pidfd: sys::LocalFd,
    capture_fd: Option<sys::LocalFd>,
    report_fd: Option<sys::LocalFd>,
    child_pid: sys::Pid,
    state: &mut ShellState,
) -> Result<(), Report<LaunchError>> {
    state.jobs.push_anon(task::Task {
        pidfd,
        capture_fd,
        report_fd,
        child_pid,
        captures: cmdline.captures,
        cmd: text.data.clone(),
        // The launch number is stamped by `Jobs` at insert.
        launch_seq: 0,
    });
    let row = JobRow {
        name: None,
        pid: child_pid,
        cmd: text.data.clone(),
        launch_seq: 0,
        state: JobState::Stopped,
    };
    // The job just recorded is the most recent launch, so it carries `+`
    // (the marker rule `jobs` pins); the report line is the plain shape,
    // without the `-l` column.
    let count = state.jobs.named_len() + state.jobs.anon_len();
    let marker = spec::marker_at(count, count - 1);
    let line = row
        .render(marker, false)
        .change_context(LaunchError::Never)?;
    state.reclaim();
    sys::OUT
        .write_all(&line)
        .change_context(LaunchError::ReportWriteFailed)?;
    Ok(())
}

#[cfg(test)]
mod tests;
