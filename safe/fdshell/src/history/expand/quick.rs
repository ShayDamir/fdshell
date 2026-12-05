// mutants: -C --lib -- -E 'test(/^history::expand::quick::/)'

//! The `^old^new` **line** form — bash's `!:s^old^new`, measured against bash 5.3.9 on this
//! host (2026-11-30). Only a line whose first byte is `^` is the form (`echo x^a^b` is not):
//! `old` runs to the next `^` and `new` is the rest of the line, both may be empty, and the
//! rewrite applies to the **previous event**, replacing its **first** occurrence of `old`
//! (`^a^b` with the previous event `echo x^a^b` came back `echo x^b^b`).
//!
//! The two answers bash gives when the rewrite finds nothing are measured and are this
//! module's pins: with an empty list, `^a^b` is `bash: !!: event not found` — the form is the
//! previous event plus a substitution, so the event lookup answers first and names `!!`; with
//! a previous event that does not contain `old`, the answer is
//! `bash: :s^zzz^yyy: substitution failed`, naming the line as typed. Neither runs anything.
//!
//! bash's `^^` form (an empty `old`) asks to repeat the last substitution; nothing here has
//! made one, so the form answers `bash: :s^^b: no previous substitution` — matching bash
//! (measured 2026-12-05), where the shape used to be a divergence.

use alloc::vec::Vec;

use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;

use crate::error::cmd::CmdError;
use crate::history::expand::as_typed;

/// The byte that opens the form, and separates its two halves.
const CARET: u8 = b'^';

/// The form the line opens with: `(old, new)`, `None` when the line does not open with `^`.
pub(crate) fn form(line: &[u8]) -> Option<(&[u8], &[u8])> {
    (line.first() == Some(&CARET)).then_some(())?;
    let rest = line.get(1..)?;
    let at = rest.iter().position(|b| *b == CARET)?;
    Some((rest.get(..at)?, rest.get(at + 1..)?))
}

/// The line the form answers: the previous event — the newest entry — with its first `old`
/// replaced by `new`. An empty `old` asks bash to repeat the last substitution —
/// `no previous substitution` (measured 2026-12-05); a non-empty one that finds nothing takes
/// the failure #21 pinned.
pub(crate) fn resolve(
    old: &[u8],
    new: &[u8],
    line: &[u8],
    list: &[ShortCStr],
) -> Result<Vec<u8>, Report<CmdError>> {
    let Some(entry) = list.last() else {
        bail!(CmdError::EventNotFound(as_typed(b"!!")?));
    };
    let bytes = entry.as_bytes().change_context(CmdError::Never)?;
    if old.is_empty() {
        bail!(CmdError::NoPreviousSubstitution(as_typed(line)?));
    }
    let Some(at) = bytes.windows(old.len()).position(|w| w == old) else {
        bail!(CmdError::SubstitutionFailed(as_typed(line)?));
    };
    let mut out = Vec::new();
    out.extend_from_slice(bytes.get(..at).unwrap_or(b""));
    out.extend_from_slice(new);
    out.extend_from_slice(bytes.get(at + old.len()..).unwrap_or(b""));
    Ok(out)
}

#[cfg(test)]
mod tests;
