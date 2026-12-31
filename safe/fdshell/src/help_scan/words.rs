//! The call-site spellings of [`super::at_word_start`]: expanded fields,
//! raw words, and the `&CStr` runtime layer, plus the shared printer.

use core::ffi::CStr;

use super::{at_word_start, at_word_start_signed};
use sys::ShortCStr;

/// The [`ShortCStr`] form: expanded fields, as most intercepts read them.
pub(crate) fn short(
    words: &[ShortCStr],
    letters: &[u8],
    value_letters: &[u8],
    kept_value_letters: &[u8],
) -> bool {
    let bytes: alloc::vec::Vec<&[u8]> = words
        .iter()
        .map(|word| word.as_bytes().unwrap_or(&[]))
        .collect();
    at_word_start(&bytes, letters, value_letters, kept_value_letters)
}

/// The signed [`ShortCStr`] form: `set`, whose `+` option words walk
/// like `-` ones.
pub(crate) fn short_signed(
    words: &[ShortCStr],
    letters: &[u8],
    value_letters: &[u8],
    kept_value_letters: &[u8],
) -> bool {
    let bytes: alloc::vec::Vec<&[u8]> = words
        .iter()
        .map(|word| word.as_bytes().unwrap_or(&[]))
        .collect();
    at_word_start_signed(&bytes, letters, value_letters, kept_value_letters)
}

/// The expanded `&CStr` form: the runtime layer's spelling, as the
/// `child` surfaces read it.
pub(crate) fn refs(
    words: &[&CStr],
    letters: &[u8],
    value_letters: &[u8],
    kept_value_letters: &[u8],
) -> bool {
    let bytes: alloc::vec::Vec<&[u8]> = words.iter().map(|word| word.to_bytes()).collect();
    at_word_start(&bytes, letters, value_letters, kept_value_letters)
}

/// Write the long documentation best-effort to stdout, the #779 shape: a
/// full destination keeps the caller's status 2 and the script runs on.
pub(crate) fn print(body: &[u8]) {
    sys::OUT.write_all(body).ok();
}
