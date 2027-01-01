//! The call-site spellings of [`super::at_word_start`]: expanded fields,
//! raw words, and the `&CStr` runtime layer, plus the shared printer.

use core::ffi::CStr;

use super::{at_word_start, at_word_start_signed};
use crate::optparse::{self, Boundary};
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

/// A letter-cluster option word to walk: a `-` word, or — in the
/// signed spelling — a `+` word (a lone `+` is data, as a lone `-` is).
/// A long option (`--dirfd`, `--stdout-capture-limit`) and `++` are not
/// letter clusters: the surface's own walk owns them.
pub(super) fn is_option_word(word: &[u8], plus: bool) -> bool {
    if word.len() < 2 {
        return false;
    }
    let signed = plus && word.first() == Some(&b'+');
    if !signed && !matches!(optparse::word_class(word), Boundary::OptionWord) {
        return false;
    }
    word.get(1) != Some(&b'-') && !(signed && word.get(1) == Some(&b'+'))
}

/// How many words one option word consumes: itself, plus the next word
/// when a value letter ends it. `0` when a letter is not accepted, so the
/// caller stops rather than trusting a word it has not judged.
pub(super) fn walk_option_word(
    words: &[&[u8]],
    index: usize,
    word: &[u8],
    letters: &[u8],
    value_letters: &[u8],
    kept_value_letters: &[u8],
) -> usize {
    for (offset, byte) in word.iter().skip(1).enumerate() {
        if !letters.contains(byte) && !value_letters.contains(byte) {
            return 0;
        }
        if value_letters.contains(byte) {
            if offset + 2 < word.len() {
                return 1;
            }
            if kept_value_letters.contains(byte)
                && words
                    .get(index + 1)
                    .is_some_and(|next| *next == b"--help" as &[u8])
            {
                return 1;
            }
            return 2;
        }
    }
    1
}
