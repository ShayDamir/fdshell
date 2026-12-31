//! The lines `bg` prints: the resume report and the already-backgrounded report.

use crate::error::cmd::CmdError;
use crate::state::jobs::list::JobRow;
use crate::state::jobs::spec::Spec;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

/// The report line bash gives for a job it resumed: `[<slot>] <marker> <command> &`, in
/// fdshell's single-spaced, verbatim-command style, with the slot and marker rules the
/// listing pins (task #18's settled shape; epic #149's XCU padding details stay its own).
pub(super) fn report_line(row: &JobRow, marker: &str) -> Result<Vec<u8>, Report<CmdError>> {
    let mut out = row.head(marker)?;
    out.extend_from_slice(row.cmd_bytes()?);
    out.extend_from_slice(b" &\n");
    Ok(out)
}

/// The already-backgrounded report, on bash's channel and at its rc — a report, not the
/// rc-1 family. bash names the job by its job number; fdshell has none, so it names the
/// slot rule's own data: the word as typed, which is `&name`, a pid, or — for no operand
/// — the default job's word, `current`.
pub(super) fn already_line(job: &Spec) -> Result<Vec<u8>, Report<CmdError>> {
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(b"bg: job ");
    out.extend_from_slice(job.word().as_bytes().change_context(CmdError::Never)?);
    out.extend_from_slice(b" already in background\n");
    Ok(out)
}

/// A report line leaves through stdout, as every report of this family does (the `hash`
/// precedent: a failing write is a domain error the user can act on).
pub(super) fn emit(bytes: &[u8]) -> Result<(), Report<CmdError>> {
    sys::OUT
        .write_all(bytes)
        .change_context(CmdError::JobControlWriteFailed)
}

/// The report bash puts on stderr (measured: `2>/dev/null` swallows it).
pub(super) fn report(bytes: &[u8]) -> Result<(), Report<CmdError>> {
    sys::ERR
        .write_all(bytes)
        .change_context(CmdError::JobControlWriteFailed)
}
