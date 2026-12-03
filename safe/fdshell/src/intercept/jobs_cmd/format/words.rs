// mutants: -C --lib -C --test -C jobs -- -E 'test(/^intercept::jobs_cmd::/) | binary(jobs)'

//! The option words of `jobs`, sorted into flags and job IDs (task #676): the
//! **last** flag seen decides the shape, and consumption follows the shape — the
//! report line is a report, so it forgets the terminations it prints, the pid list
//! is a pure listing (measured against bash, LESSONS: "Report-then-forget removal
//! must reap"). Task #678 added the job_id operands: this file only sorts the words
//! — the grammar and the match are `state/jobs/spec.rs`'s, and the operand words it
//! hands back are the caller's to resolve.

use crate::error::cmd::CmdError;
use crate::state::jobs::spec::{self, Spec};
use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;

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

#[cfg(test)]
mod tests;
