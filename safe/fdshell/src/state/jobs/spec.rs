// mutants: -C --lib -- -E 'test(/^state::jobs::spec::/)'

//! The job-ID resolver (task #678): one owner for the XBD 3.182 word grammar —
//! `%%`, `%+`, `%-`, `%n`, `%str`, `%?str` — and for the match over the
//! launch-order snapshot `state/jobs/list.rs` produces, so `jobs` and the
//! `fg`/`bg` builtins cannot drift apart. The current/previous rule the `+`/`-`
//! markers follow lives here for the same reason; the matching half of the rule is
//! `matching.rs`, the file that answers which rows a parsed word picks.
//!
//! `select` answers an **index into the snapshot**, so a printed row keeps the
//! marker the whole snapshot gives it; it polls no pidfd and holds no state, and
//! the two user errors — nothing matched, more than one did — are its own. A
//! word that is not a job ID is the caller's rejection rule.
//!
//! No operands is not the default job: for `jobs` an empty operand list means
//! *every* row, while the default job (`Kind::Current`) is what `fg`/`bg` pass
//! when they get no argument (task #18, `operand::default_job`).

use super::Jobs;
use crate::error::cmd::CmdError;
use crate::state::jobs::list::JobRow;
use error_stack::Report;
use sys::ShortCStr;

/// One parsed job_id word: the word as typed — the §4.2 data the two user errors
/// carry — and the form it is.
#[derive(Debug)]
pub(crate) struct Spec {
    word: ShortCStr,
    kind: Kind,
}

/// The forms of the XBD table, plus the two handles fdshell adds for the builtins
/// that already have them (`&name`, a bare pid).
#[derive(Debug)]
enum Kind {
    /// `%%`, `%+` and the bare `%`: the job this shell most recently put in the
    /// background or stopped.
    Current,
    /// `%-`: the job before that one.
    Previous,
    /// `%n`: the launch number — from 1, and never reused once a report has
    /// forgotten the job it belonged to.
    Number(u64),
    /// `%str`: the unique job whose command begins with `str`.
    Prefix(ShortCStr),
    /// `%?str`: the unique job whose command contains `str`.
    Contains(ShortCStr),
    /// `&name`: the named table's job under that task name — fdshell's own handle,
    /// the `waitpid` precedent, and the reason the resolver is shared with `fg`/`bg`.
    Name(ShortCStr),
    /// A bare pid: the slot `jobs` prints for a nameless job, and the handle the
    /// `wait $!` precedent uses. bash's operands are job IDs only, so it warns and
    /// answers `no such job` for this word (measured); fdshell answers the job.
    Pid(sys::Pid),
}

/// Parse one operand word. `None` = not a job ID — the caller's rejection rule.
pub(crate) fn parse(word: &ShortCStr) -> Option<Spec> {
    let body = word.strip_prefix(b"%")?;
    let kind = if body.is_empty() || body.eq_bytes(b"%") || body.eq_bytes(b"+") {
        Kind::Current
    } else if body.eq_bytes(b"-") {
        Kind::Previous
    } else {
        tail(&body)?
    };
    Some(Spec {
        word: word.clone(),
        kind,
    })
}

/// The forms a body the whole-word arms did not take: `%?str`, and `%n` or
/// `%str`, which the number read answers (and its refusal is `%str`).
fn tail(body: &ShortCStr) -> Option<Kind> {
    if let Some(needle) = body.strip_prefix(b"?") {
        return Some(Kind::Contains(needle));
    }
    Some(match number(body) {
        Some(n) => Kind::Number(n),
        None => Kind::Prefix(body.clone()),
    })
}

/// `%n`: a digit run read with a checked parse (§4.9), so `%0`, `%1abc` and a run
/// past `u64` all fall through to the prefix arm — and the prefix of a digit run
/// matches no command, which is the no-match answer bash gives for all three
/// (measured).
fn number(body: &ShortCStr) -> Option<u64> {
    core::str::from_utf8(body.as_bytes().ok()?)
        .ok()?
        .parse()
        .ok()
}

impl Spec {
    /// The word as typed — the §4.2 data the two user errors carry, and the only thing a
    /// caller reads back from a parsed word (the `bg` report names the job with it).
    pub(crate) fn word(&self) -> &ShortCStr {
        &self.word
    }
}

impl Jobs {
    /// The index in `list()`'s order that `spec` selects. Zero matches and a
    /// multi-match prefix or contains are the user's errors, carrying the command
    /// name (the resolver is shared with `fg`/`bg`, so the name is data, the
    /// `format::words::parse(args, command)` precedent) and the word as typed.
    pub(crate) fn select(
        &self,
        rows: &[JobRow],
        spec: &Spec,
        command: &'static str,
    ) -> Result<usize, Report<CmdError>> {
        matching::only(&matching::hits(spec, rows)?, spec, command)
    }
}

/// `+` on the most recent launch and `-` on the one before it, counted over the
/// whole snapshot before any removal (bash does the same: measured, three rows
/// kept their markers while two of them were reported-and-forgotten); every
/// older row gets the plain space.
pub(crate) fn marker_at(count: usize, index: usize) -> &'static str {
    match count - index {
        1 => "+",
        2 => "-",
        _ => " ",
    }
}

pub(crate) mod matching;
pub(crate) mod operand;

pub(crate) use operand::{default_job, parse_operand};

#[cfg(test)]
mod tests;
