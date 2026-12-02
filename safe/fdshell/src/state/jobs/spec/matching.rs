// mutants: -C --lib -- -E 'test(/^state::jobs::spec::/)'

//! The match half of the job-ID resolver (task #678): which rows of the
//! `state/jobs/list.rs` snapshot a parsed word picks, and the two user errors —
//! nothing matched, more than one did. The grammar that decides what a word
//! *means* is `spec.rs`; this file applies it to the launch order, so `jobs` and
//! the `fg`/`bg` builtins cannot drift apart. No pidfd is polled here and no
//! state is kept: the answer is an index into the snapshot the caller already has.

use super::{Kind, Spec};
use crate::error::cmd::CmdError;
use crate::state::jobs::list::JobRow;
use alloc::vec;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;

/// The rows `spec` picks, as indexes in `list()`'s order — every arm answers a
/// list, because a `+`/`-` marker is only ever the whole snapshot's marker.
pub(crate) fn hits(spec: &Spec, rows: &[JobRow]) -> Result<Vec<usize>, Report<CmdError>> {
    Ok(match &spec.kind {
        Kind::Current => ends(rows, true),
        Kind::Previous => ends(rows, false),
        Kind::Number(n) => numbered(rows, *n),
        Kind::Prefix(needle) => scanned(
            rows,
            needle.as_bytes().change_context(CmdError::Never)?,
            ShortCStr::starts_with,
        ),
        Kind::Contains(needle) => scanned(
            rows,
            needle.as_bytes().change_context(CmdError::Never)?,
            ShortCStr::contains_bytes,
        ),
        Kind::Name(name) => named(rows, name),
        Kind::Pid(want) => by_pid(rows, *want),
    })
}

/// The single row the picks answer, or the user's error: nothing matched, or more
/// than one did (bash splits the two the same way, and says `no such job` for a
/// number that reaches nothing — measured).
pub(crate) fn only(
    hits: &[usize],
    spec: &Spec,
    command: &'static str,
) -> Result<usize, Report<CmdError>> {
    if hits.len() > 1 {
        bail!(CmdError::AmbiguousJobSpec(command, spec.word.clone()));
    }
    hits.first()
        .copied()
        .ok_or(Report::new(CmdError::NoSuchJob(command, spec.word.clone())))
}

/// The row the current/previous forms answer, in the snapshot's own order. An
/// empty table answers nothing; one job is **both** current and previous (measured
/// against bash: `jobs %-` on a single job prints its `[1]+` row at rc 0), which is
/// why this is not [`super::marker_at`] read backwards.
fn ends(rows: &[JobRow], is_current: bool) -> Vec<usize> {
    let count = rows.len();
    if count == 0 {
        return Vec::new();
    }
    let last = count - 1;
    if is_current || count == 1 {
        vec![last]
    } else {
        vec![last - 1]
    }
}

/// The row whose launch stamp is `n` minus one. A listed job keeps its number, and a
/// number whose job a report has forgotten answers nothing (measured against bash:
/// `[1] [3]` and `no such job` for `%2`), so the launch stamp plus one is the whole
/// rule and a gap stays a gap — the LESSONS block of task #677 records where bash's
/// own allocation parts from this.
fn numbered(rows: &[JobRow], n: u64) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, row)| row.launch_seq + 1 == n)
        .map(|(index, _)| index)
        .collect()
}

/// Every row whose stored command the §6.4 operation picks, in snapshot order. The
/// empty needle is in every command, so it matches every row.
fn scanned(rows: &[JobRow], needle: &[u8], on: fn(&ShortCStr, &[u8]) -> bool) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, row)| on(&row.cmd, needle))
        .map(|(index, _)| index)
        .collect()
}

/// The row whose task name is `name` — the named table keys on it, so at most one
/// row answers (the `&name` handle `waitpid` already uses).
fn named(rows: &[JobRow], name: &ShortCStr) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, row)| row.name.as_ref().is_some_and(|held| held == name))
        .map(|(index, _)| index)
        .collect()
}

/// The row whose pid is `want` — the slot `jobs` prints for a nameless job, and the
/// handle the `wait $!` precedent uses. Pids are unique, so at most one row answers.
fn by_pid(rows: &[JobRow], want: sys::Pid) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, row)| row.pid == want)
        .map(|(index, _)| index)
        .collect()
}
