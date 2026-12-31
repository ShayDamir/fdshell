//! The `\<newline>` fold between `=` and `(` of an array-assignment word
//! (task #871): bash removed every pair before tokenizing, so
//! `m=\<newline>(…` opens the region exactly as `m=(…` does. The guard in
//! `parse/token/step/folded_paren.rs` keeps the folded `(` as a word byte
//! for this shape; this reader keeps the `(` findable behind the pairs.

use crate::mask::{MaskBit, quoted_at};
use sys::ShortCStr;

/// How many bytes of `value` (the text after `=`) are leading bare
/// `\<newline>` pairs, `None` when the next byte after them is not an
/// unquoted `(`. `base` is the word index of `value`'s first byte, so a
/// pair byte's mask bit is read at `base + offset`.
pub(super) fn open_skip(value: &ShortCStr, mask: &[MaskBit], base: usize) -> Option<usize> {
    let mut skip = 0;
    while value.get_byte(skip) == Some(b'\\') && value.get_byte(skip + 1) == Some(b'\n') {
        if quoted_at(mask, base + skip) || quoted_at(mask, base + skip + 1) {
            return None;
        }
        skip += 2;
    }
    let at = base + skip;
    (value.get_byte(skip) == Some(b'(') && !quoted_at(mask, at)).then_some(skip)
}
