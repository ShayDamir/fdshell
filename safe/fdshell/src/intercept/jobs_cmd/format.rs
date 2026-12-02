// mutants: -C --lib -C --test -C jobs -- -E 'test(/^intercept::jobs_cmd::/) | binary(jobs)'

//! The option words and the row shapes of `jobs` (task #676, the half of the
//! builtin split out for its line budget): the **last** flag seen decides the
//! shape, and consumption follows the shape — the report line is a report, so it
//! forgets the terminations it prints, the pid list is a pure listing (measured
//! against bash, LESSONS: "Report-then-forget removal must reap").
//!
//! Task #678 added the job_id operands: this file only sorts the words into flags
//! and operands — the grammar and the match are `state/jobs/spec.rs`'s, and the
//! operand words it hands back are the caller's to resolve.
//!
//! Task #18 added the two columns every report line starts with ([`head`]) and the
//! command column ([`cmd_bytes`]), because `bg`'s report line is the same line with a
//! different last column: the rules of this family live here, not twice.

use crate::error::cmd::CmdError;
use crate::state::jobs::list::{JobRow, JobState};
use crate::state::jobs::spec::{self, Spec};
use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;

/// The three state words. The pidfd poll can see "exited", not the status, so one
/// word serves both (the epic's naming; bash's `Done`/`Exit n` split is #677's), and
/// `Stopped` is the stop-aware probe's answer (`state/jobs/list.rs`).
const RUNNING: &[u8] = b"Running";
/// The word for a job the stop-aware probe reported stopped.
const STOPPED: &[u8] = b"Stopped";
/// The word for a job whose pidfd answered the zero-timeout poll as readable.
const TERMINATED: &[u8] = b"Terminated";

/// The state word of a row, as the listing computes it. `fg` reports a stop its own
/// wait just answered, and the snapshot it resolved was taken before the stop, so the
/// word is passed in rather than read back (task #18).
pub(crate) fn word(state: &JobState) -> &'static [u8] {
    match state {
        JobState::Terminated => TERMINATED,
        JobState::Stopped => STOPPED,
        JobState::Running => RUNNING,
    }
}

/// The shape the option words ask for. Only `Report` is a report, so only it
/// forgets what it reports; `PidList` leaves both tables alone.
#[derive(Debug, PartialEq)]
pub(crate) enum Format {
    /// The default line, with the process-group-id column when `-l` was seen — the
    /// column prints the pid, which in job-control mode *is* the group id: every job
    /// owns a group named by its first process (task #18; README records what bash does
    /// off job control, where a background job stays in the shell's group).
    Report { pgid_column: bool },
    /// One pid per line: every job of both tables, running or terminated alike.
    PidList,
}

/// Parse the words into flags and job IDs: `-p` and `-l`, whole or inside a
/// cluster, last flag seen wins, and every `%…` word is an operand the resolver
/// reads. Anything else is rejected exactly as #675 pinned it — bash's no-ops
/// (`-x`, `--`) never reach the printing here.
pub(crate) fn parse(
    args: &[ShortCStr],
    command: &'static str,
) -> Result<(Format, Vec<Spec>), Report<CmdError>> {
    let mut seen: Option<Format> = None;
    let mut specs: Vec<Spec> = Vec::new();
    for word in args {
        if let Some(spec) = spec::parse(word) {
            specs.push(spec);
            continue;
        }
        let Some(cluster) = word.strip_prefix(b"-").filter(|body| !body.is_empty()) else {
            bail!(invalid(command));
        };
        for letter in cluster.as_bytes().change_context(CmdError::Never)? {
            match letter {
                b'p' => seen = Some(Format::PidList),
                b'l' => seen = Some(Format::Report { pgid_column: true }),
                _ => bail!(invalid(command)),
            }
        }
    }
    Ok((seen.unwrap_or(Format::Report { pgid_column: false }), specs))
}

/// The rejection `jobs` has always given an argument it does not take; the command
/// name is the §4.2 data the variant carries.
fn invalid(command: &'static str) -> CmdError {
    CmdError::InvalidArgument { arg: command }
}

/// One rendered line, bytes all the way: the job slot is the name or the pid,
/// and the command column is the user's own text, which need not be UTF-8. The pid
/// column goes between the marker and the state word only when `pgid_column` is
/// set; the template is single spaces where bash pads its columns (#677).
pub(crate) fn render(
    row: &JobRow,
    marker: &str,
    pgid_column: bool,
) -> Result<Vec<u8>, Report<CmdError>> {
    let word = word(&row.state);
    let mut out = head(row, marker)?;
    if pgid_column {
        out.extend_from_slice(&pid_bytes(row));
        out.push(b' ');
    }
    out.extend_from_slice(word);
    out.push(b' ');
    out.extend_from_slice(cmd_bytes(row)?);
    out.push(b'\n');
    Ok(out)
}

/// The two columns every report line starts with: the job slot (the task name of a
/// named job, the pid of a nameless one) and the marker the whole snapshot gives it.
/// `bg`'s report line starts the same way (task #18), so the rules live here.
pub(crate) fn head(row: &JobRow, marker: &str) -> Result<Vec<u8>, Report<CmdError>> {
    let slot: Vec<u8> = match &row.name {
        Some(name) => name.as_bytes().change_context(CmdError::Never)?.to_vec(),
        None => pid_bytes(row),
    };
    let mut out: Vec<u8> = Vec::new();
    out.push(b'[');
    out.extend_from_slice(&slot);
    out.extend_from_slice(b"] ");
    out.extend_from_slice(marker.as_bytes());
    out.push(b' ');
    Ok(out)
}

/// The command column, exactly as the creation site stored it (it need not be UTF-8,
/// so it stays bytes to the last write).
pub(crate) fn cmd_bytes(row: &JobRow) -> Result<&[u8], Report<CmdError>> {
    row.cmd.as_bytes().change_context(CmdError::Never)
}

/// The whole line of the `-p` shape. The pid is numeric, so these bytes are all
/// there is to it.
pub(crate) fn pid_line(row: &JobRow) -> Vec<u8> {
    let mut out = pid_bytes(row);
    out.push(b'\n');
    out
}

/// The pid as bytes: the slot of a nameless job, the `-l` column, and the `-p`
/// line all print it.
fn pid_bytes(row: &JobRow) -> Vec<u8> {
    alloc::format!("{}", row.pid).into_bytes()
}

#[cfg(test)]
mod tests;
