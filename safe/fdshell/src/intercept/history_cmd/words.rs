// mutants: -C --lib -C --test -C history -- -E 'test(/^intercept::history_cmd::/) | test(/^history::commands::/) | binary(history)'

//! The accumulator behind `history`'s words and the action it decides (task #649): one
//! field per flag family, the non-flag word's destination, and the precedence the measured
//! rows give — a file flag, then `-s`, then `-c`, then `-d`.

use error_stack::{Report, bail};

use alloc::vec::Vec;

use crate::error::cmd::history::HistoryError;
use sys::ShortCStr;

use super::parse::Action;
use super::parse::Kind;
use super::spec;

/// What the words asked for, one field per flag family.
#[derive(Default)]
pub(crate) struct Words {
    /// The file flag and its operand file.
    pub file: Option<(Kind, Option<ShortCStr>)>,
    /// `-s`'s operands.
    pub push: Option<Vec<ShortCStr>>,
    /// `-c`.
    pub clear: bool,
    /// `-d`'s span.
    pub delete: Option<(i64, i64)>,
    /// The count word; its presence is also the "a word came before a flag" fact.
    pub count: Option<usize>,
}

/// The file flag, which refuses a second one of the four (measured).
pub(crate) fn first(found: &Words, kind: Kind) -> Result<Kind, Report<HistoryError>> {
    if found.file.is_some() {
        bail!(HistoryError::AnrwExclusive);
    }
    Ok(kind)
}

/// A non-flag word: the file name when a file flag is waiting for one (an extra word after
/// it is ignored, as bash ignores it, measured), the count for a bare `history`, and a
/// second count word is bash's `too many arguments`.
pub(crate) fn operand(found: &mut Words, word: &ShortCStr) -> Result<(), Report<HistoryError>> {
    if let Some((_, path)) = &mut found.file {
        if path.is_none() {
            *path = Some(word.clone());
        }
        return Ok(());
    }
    if found.count.is_some() {
        bail!(HistoryError::TooMany);
    }
    found.count = Some(spec::count(word)?);
    Ok(())
}

/// The precedence the measured rows give: a file flag, then `-s`, then `-c`, then `-d`.
pub(crate) fn action(found: Words) -> Result<Action, Report<HistoryError>> {
    if let Some((kind, path)) = found.file {
        return Ok(Action::File { kind, path });
    }
    if let Some(operands) = found.push {
        return Ok(Action::Push(operands));
    }
    if found.clear {
        return Ok(Action::Clear);
    }
    if let Some((start, end)) = found.delete {
        return Ok(Action::Delete { start, end });
    }
    Ok(Action::List(found.count))
}
