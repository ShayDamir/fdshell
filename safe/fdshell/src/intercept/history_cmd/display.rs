// mutants: -C --lib -C --test -C history -- -E 'test(/^intercept::history_cmd::/) | test(/^history::commands::/) | binary(history)'

//! The listing's shape, measured against bash 5.3.20 on this host: one line per entry,
//! the number right-aligned in **five** columns, two spaces, then the entry's text —
//! oldest first, numbered 1…len, the same numbers `!n` draws (task #644's list). `history
//! n` prints the **last** `n` entries with their absolute numbers, and a count past the
//! list's length prints all of them.
//!
//! The entry's bytes go through `as_bytes()`, never a UTF-8 conversion: a stored entry is
//! data and need not be UTF-8 (STYLE §6.7, LESSONS: "`Display` on `ShortCStr` is correct
//! for user-facing error messages; forbidden for data paths").

use alloc::vec::Vec;

use error_stack::{Report, ResultExt};

use crate::error::cmd::history::HistoryError;
use sys::ShortCStr;

/// The two spaces between the number column and the entry text.
const GAP: &[u8] = b"  ";

/// The listing's lines: the last `count` entries when one was given, all of them
/// otherwise, each in the measured shape.
pub(crate) fn listing(
    list: &[ShortCStr],
    count: Option<usize>,
) -> Result<Vec<Vec<u8>>, Report<HistoryError>> {
    let start = match count {
        None => 0,
        Some(count) => list.len().saturating_sub(count),
    };
    let mut out = Vec::new();
    for (n, entry) in list.iter().enumerate().skip(start) {
        out.push(line(n + 1, entry)?);
    }
    Ok(out)
}

/// One entry's line: `%5d`, the gap, the entry's bytes, a newline.
pub(crate) fn line(number: usize, entry: &ShortCStr) -> Result<Vec<u8>, Report<HistoryError>> {
    let mut out = alloc::format!("{number:>5}").into_bytes();
    out.extend_from_slice(GAP);
    out.extend_from_slice(entry.as_bytes().change_context(HistoryError::Never)?);
    out.push(b'\n');
    Ok(out)
}
