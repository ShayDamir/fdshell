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

/// One entry's line, written into the reused `buf`: `%5d`, the gap, the entry's
/// bytes, a newline. The caller writes `buf` before the next call.
pub(crate) fn line(
    number: usize,
    entry: &ShortCStr,
    buf: &mut Vec<u8>,
) -> Result<(), Report<HistoryError>> {
    buf.clear();
    let mut digits = [0u8; 20];
    let mut i = digits.len();
    let mut n = number;
    loop {
        i -= 1;
        if let Some(slot) = digits.get_mut(i) {
            *slot = b'0' + (n % 10) as u8;
        }
        n /= 10;
        if n == 0 {
            break;
        }
    }
    for _ in 0..5usize.saturating_sub(digits.len() - i) {
        buf.push(b' ');
    }
    buf.extend_from_slice(digits.get(i..).unwrap_or(&[]));
    buf.extend_from_slice(GAP);
    buf.extend_from_slice(entry.as_bytes().change_context(HistoryError::Never)?);
    buf.push(b'\n');
    Ok(())
}
