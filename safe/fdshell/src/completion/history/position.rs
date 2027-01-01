//! Where the cursor sits: the run before the current word and the
//! command that precedes it. The cursor arrives as the editor's unit
//! index (one unit per decoded key), so the prefix is found by
//! counting non-continuation bytes (`0x80..=0xBF`), not by trusting
//! `buffer[..cursor]`. The run scan uses the seam's own
//! `completion::word::is_break`, the same rule `word_at` used to
//! produce `word`, so the two cannot diverge. A lone continuation
//! byte passed through by the decoder counts as part of the previous
//! unit; worst case a command is missed and no argument candidates
//! answer, never a wrong insert.

use super::super::word::is_break;

/// The bytes before the current word's run: the prefix up to the
/// cursor, with the trailing non-break run (the current word itself)
/// cut off. Bytes behind the cursor never reach here.
pub(crate) fn preceding(buffer: &[u8], cursor: usize) -> &[u8] {
    let prefix = buffer.get(..byte_offset(buffer, cursor)).unwrap_or(buffer);
    let mut start = prefix.len();
    for (index, &byte) in prefix.iter().enumerate().rev() {
        if is_break(&[byte]) {
            break;
        }
        start = index;
    }
    prefix.get(..start).unwrap_or(prefix)
}

/// The first non-break run of `preceding`: the preceding command.
/// `None` when `preceding` holds no non-break byte — command
/// position, including the empty word after a command (`git `).
pub(crate) fn command(preceding: &[u8]) -> Option<&[u8]> {
    let mut start = 0;
    while let Some(&byte) = preceding.get(start) {
        if !is_break(&[byte]) {
            break;
        }
        start += 1;
    }
    preceding.get(start)?;
    let mut end = start;
    while let Some(&byte) = preceding.get(end) {
        if is_break(&[byte]) {
            break;
        }
        end += 1;
    }
    preceding.get(start..end)
}

/// The byte offset of the unit at `cursor`: the first non-continuation
/// byte after `cursor` units, or `buffer.len()` when the cursor is
/// past the last unit.
pub(crate) fn byte_offset(buffer: &[u8], cursor: usize) -> usize {
    let mut units = 0;
    for (offset, &byte) in buffer.iter().enumerate() {
        if !(0x80..=0xBF).contains(&byte) {
            if units == cursor {
                return offset;
            }
            units += 1;
        }
    }
    buffer.len()
}

#[cfg(test)]
mod tests;
