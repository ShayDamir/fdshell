//! The lines `fg` prints: the command line before the run and the stop's report.

use crate::error::cmd::CmdError;
use crate::state::jobs::list::{JobRow, JobState};
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

/// The stop's report line, in the shape the listing renders — with the state word the wait
/// just answered, because the snapshot this run resolved was taken before the stop
/// (`state/jobs/list.rs`: the state is computed at list time, never a stored bit).
pub(super) fn report_line(row: &JobRow, marker: &str) -> Result<Vec<u8>, Report<CmdError>> {
    let mut out = row.head(marker)?;
    out.extend_from_slice(JobState::Stopped.word());
    out.push(b' ');
    out.extend_from_slice(row.cmd_bytes()?);
    out.push(b'\n');
    Ok(out)
}

/// The command line `fg` prints before it runs the job: the text the creation site stored,
/// verbatim, as one line.
pub(super) fn command_line(row: &JobRow) -> Result<Vec<u8>, Report<CmdError>> {
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(row.cmd_bytes()?);
    out.push(b'\n');
    Ok(out)
}

/// A report line leaves through stdout, as every report of this family does (the `hash`
/// precedent: a failing write is a domain error the user can act on).
pub(super) fn emit(bytes: &[u8]) -> Result<(), Report<CmdError>> {
    sys::OUT
        .write_all(bytes)
        .change_context(CmdError::JobControlWriteFailed)
}
