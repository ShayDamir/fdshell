// mutants: --include-test fdshell --include-test jobs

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

mod lines;

pub(crate) mod words;

pub(crate) use lines::{launch_line, pid_line};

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
            lines::push_pid(&mut out, self.pid);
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
            None => lines::push_pid(&mut out, self.pid),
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

#[cfg(test)]
mod tests;
