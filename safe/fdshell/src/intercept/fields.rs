//! Shared field grammar for post-expansion intercept handlers (task #926).
//!
//! Handlers expand first, then read the fields here instead of hand-rolling
//! `fields.first()` / flag scans. The defects this kills — #920 (`exit`
//! ignoring extra words) and #921 (`alias -p` / `unalias -a` read as
//! names) — were both "expanded, then read with no grammar".

use alloc::vec::Vec;
use error_stack::{Report, bail};
use sys::ShortCStr;

use crate::error::cmd::CmdError;

/// The single operand of a command, or a `too many arguments` report when
/// more than one field was expanded. Callers validate the word itself
/// (numeric form, range) *before* calling: bash answers `exit abc extra`
/// with the numeric complaint, not the arity one (measured, bash 5.3.20).
pub(super) fn single<'a>(
    fields: &'a [ShortCStr],
    command: &'static str,
) -> Result<Option<&'a ShortCStr>, Report<CmdError>> {
    match fields {
        [] => Ok(None),
        [first] => Ok(Some(first)),
        _ => bail!(CmdError::TooManyArgs { command }),
    }
}

/// Consume a leading run of `-<letter>` flag words (a run of the letter,
/// so `-pp` and `-aa` count, as bash's option clusters do) and return
/// whether the flag was seen plus the remaining operands. Stops at the
/// first non-flag word: `-p=x`, `-pa`, `--` and a lone `-` are operands.
pub(super) fn take_flag(fields: &[ShortCStr], letter: u8) -> (bool, Vec<&ShortCStr>) {
    let mut index = 0;
    let mut seen = false;
    while let Some(word) = fields.get(index) {
        if !is_flag_word(word, letter) {
            break;
        }
        seen = true;
        index += 1;
    }
    (seen, fields.iter().skip(index).collect())
}

fn is_flag_word(word: &ShortCStr, letter: u8) -> bool {
    let bytes = word.as_bytes().unwrap_or(&[]);
    bytes.len() >= 2
        && bytes.first() == Some(&b'-')
        && bytes
            .get(1..)
            .is_some_and(|rest| rest.iter().all(|byte| *byte == letter))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
