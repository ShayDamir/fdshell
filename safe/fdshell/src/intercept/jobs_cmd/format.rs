// mutants: -C --lib -C --test -C jobs -- -E 'test(/^intercept::jobs_cmd::/) | binary(jobs)'

//! The row shapes of `jobs` (task #676, the half of the builtin split out for its
//! line budget): the option words and the shape they ask for are [`words`]'s, and
//! consumption follows the shape — the report line is a report, so it forgets the
//! terminations it prints, the pid list is a pure listing (measured against bash,
//! LESSONS: "Report-then-forget removal must reap").
//!
//! Task #18 added the two columns every report line starts with ([`JobRow::head`]) and
//! the command column ([`JobRow::cmd_bytes`]), because `bg`'s report line is the same
//! line with a different last column: the rules of this family live here, not twice —
//! on the row itself (task #724), since the row is the only data they read.

use crate::error::cmd::CmdError;
use crate::state::jobs::list::{JobRow, JobState};
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

pub(crate) mod words;

/// The three state words. The pidfd poll can see "exited", not the status, so one
/// word serves both (the epic's naming; bash's `Done`/`Exit n` split is #677's), and
/// `Stopped` is the stop-aware probe's answer (`state/jobs/list.rs`).
const RUNNING: &[u8] = b"Running";
/// The word for a job the stop-aware probe reported stopped.
const STOPPED: &[u8] = b"Stopped";
/// The word for a job whose pidfd answered the zero-timeout poll as readable.
const TERMINATED: &[u8] = b"Terminated";

impl JobState {
    /// The state word of a row, as the listing computes it. `fg` reports a stop its own
    /// wait just answered, and the snapshot it resolved was taken before the stop, so the
    /// word is passed in rather than read back (task #18).
    pub(crate) fn word(&self) -> &'static [u8] {
        match self {
            JobState::Terminated => TERMINATED,
            JobState::Stopped => STOPPED,
            JobState::Running => RUNNING,
        }
    }
}

impl JobRow {
    /// One rendered line, bytes all the way: the job slot is the name or the pid,
    /// and the command column is the user's own text, which need not be UTF-8. The pid
    /// column goes between the marker and the state word only when `pgid_column` is
    /// set; the template is single spaces where bash pads its columns (#677).
    pub(crate) fn render(
        &self,
        marker: &str,
        pgid_column: bool,
    ) -> Result<Vec<u8>, Report<CmdError>> {
        let word = self.state.word();
        let mut out = self.head(marker)?;
        if pgid_column {
            push_pid(&mut out, self.pid);
            out.push(b' ');
        }
        out.extend_from_slice(word);
        out.push(b' ');
        out.extend_from_slice(self.cmd_bytes()?);
        out.push(b'\n');
        Ok(out)
    }

    /// The two columns every report line starts with: the job slot (the task name of a
    /// named job, the pid of a nameless one) and the marker the whole snapshot gives it.
    /// `bg`'s report line starts the same way (task #18), so the rules live here.
    pub(crate) fn head(&self, marker: &str) -> Result<Vec<u8>, Report<CmdError>> {
        let mut out: Vec<u8> = Vec::new();
        out.push(b'[');
        match &self.name {
            Some(name) => {
                out.extend_from_slice(name.as_bytes().change_context(CmdError::Never)?);
            }
            None => push_pid(&mut out, self.pid),
        }
        out.extend_from_slice(b"] ");
        out.extend_from_slice(marker.as_bytes());
        out.push(b' ');
        Ok(out)
    }

    /// The command column, exactly as the creation site stored it (it need not be UTF-8,
    /// so it stays bytes to the last write).
    pub(crate) fn cmd_bytes(&self) -> Result<&[u8], Report<CmdError>> {
        self.cmd.as_bytes().change_context(CmdError::Never)
    }
}

/// The whole line of the `-p` shape. The pid is numeric, so these bytes are all
/// there is to it.
///
/// Stays free: `intercept/jobs_cmd.rs` is its only caller, so the census's
/// multi-file criterion is not met (LESSONS: "A predicate whose only data is the
/// domain type's state is a method").
pub(crate) fn pid_line(row: &JobRow) -> Vec<u8> {
    let mut out = Vec::new();
    push_pid(&mut out, row.pid);
    out.push(b'\n');
    out
}

/// The `[<job-number>] <pid>\n` line an interactive shell writes to **stderr** when an
/// asynchronous list becomes a background job (POSIX 2.9.3.1, the text Austin Group
/// #1254's resolution added; task #695). The bracketed token is the **job number** the
/// launch stamp answers — `fg %1` names that job — not the listing's slot, which stays
/// [`JobRow::head`]'s rule; a named job carries a number too, and bash has no named job to
/// compare against, so the uniform shape is fdshell's own.
///
/// Stays free: it takes no receiver (a launch stamp and a pid, neither a `JobRow`), and
/// `job_control/notify.rs` is its only caller, so neither census criterion is met
/// (LESSONS: "A predicate whose only data is the domain type's state is a method").
pub(crate) fn launch_line(launch_seq: u64, pid: sys::Pid) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(b'[');
    push_decimal(&mut out, launch_seq + 1);
    out.extend_from_slice(b"] ");
    push_pid(&mut out, pid);
    out.push(b'\n');
    out
}

/// The pid as bytes, appended to `out`: the slot of a nameless job, the `-l`
/// column, the `-p` line and the launch line all print it.
fn push_pid(out: &mut Vec<u8>, pid: sys::Pid) {
    let raw = i64::from(pid.as_raw());
    if raw < 0 {
        out.push(b'-');
    }
    push_decimal(out, raw.unsigned_abs());
}

/// The decimal digits of `value` (most significant first), pushed directly.
fn push_decimal(out: &mut Vec<u8>, mut value: u64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        if let Some(slot) = buf.get_mut(i) {
            *slot = b'0' + (value % 10) as u8;
        }
        value /= 10;
        if value == 0 {
            break;
        }
    }
    out.extend_from_slice(buf.get(i..).unwrap_or(&[]));
}

#[cfg(test)]
mod tests;
