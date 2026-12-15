// mutants: -C --lib -C --test -C history -- -E 'test(/^intercept::history_cmd::/) | test(/^history::commands::/) | binary(history)'

//! The `-d` specification and the count words of `history` (task #649), each a measured
//! row: `-d N` is one position, `-d N-M` a range with both ends, `-N` counts back from the
//! end, and the two number failures name their words (`numeric argument required` for a
//! count, `invalid number` for an offset).

use error_stack::{Report, ResultExt};

use crate::error::cmd::history::HistoryError;
use crate::parse::numarg::{LEGAL_NUMBER, decimal};
use sys::ShortCStr;

/// `-d`'s specification: one position, or `START-END` (measured: the range deletes both
/// ends, and `-N` counts back from the end).
pub(crate) fn span(
    spec: Option<&ShortCStr>,
    word: &ShortCStr,
) -> Result<(i64, i64), Report<HistoryError>> {
    let spec = spec.ok_or(Report::new(HistoryError::OptionNeedsArg {
        flag: word.clone(),
    }))?;
    let bytes = spec.as_bytes().change_context(HistoryError::Never)?;
    let dash = bytes
        .iter()
        .position(|byte| *byte == b'-')
        .filter(|at| *at > 0);
    match dash {
        None => Ok((number(spec, true)?, number(spec, true)?)),
        Some(at) => Ok((
            number(&spec.get(..at).unwrap_or(spec.clone()), true)?,
            number(&spec.get(at + 1..).unwrap_or(spec.clone()), true)?,
        )),
    }
}

/// The count word as a count; a value past `usize` bounds at the largest one.
pub(crate) fn count(word: &ShortCStr) -> Result<usize, Report<HistoryError>> {
    Ok(usize::try_from(number(word, false)?).unwrap_or(usize::MAX))
}

/// The word as bash's `legal_number` number; `offset` picks the measured failure message of
/// the two grammars (`numeric argument required` for a count, `invalid number` for `-d`).
fn number(word: &ShortCStr, offset: bool) -> Result<i64, Report<HistoryError>> {
    let bytes = word.as_bytes().change_context(HistoryError::Never)?;
    let value = decimal(bytes, &LEGAL_NUMBER)
        .and_then(|value| i64::try_from(value).ok())
        .ok_or(Report::new(if offset {
            HistoryError::BadOffset {
                value: word.clone(),
            }
        } else {
            HistoryError::NotANumber {
                value: word.clone(),
            }
        }))?;
    Ok(value)
}
