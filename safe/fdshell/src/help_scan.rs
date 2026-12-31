//! The word-start `--help` rule for surfaces without an `optparse::Spec`
//! (task #875): bash's `internal_getopt` answers `--help` with the long
//! documentation at rc 2 only when it opens a word before any operand —
//! after accepted option words, never after an operand, a value letter's
//! value, or `--` (measured on bash 5.3.20). Surfaces with a `Spec` get the
//! same rule from [`crate::optparse::scan`]; this helper is the local form
//! for the surfaces that keep their own option walks, as `getopts` kept
//! its first-field check. A letter outside `letters` ends the walk with
//! `false`, so the surface's own rejection stays in charge.

use crate::optparse::{self, Boundary};

pub(crate) use words::{print, refs, short};

/// Whether `--help` opens a word in the option run: the first word, or a
/// word after accepted option words only. A `value_letters` letter takes
/// the rest of its word, or the whole next word, as its value, so a
/// `--help` there is the value, not help; a `--` word ends the run. A
/// `kept_value_letters` letter (bash's `set -o`, measured) takes a normal
/// next word as its value but keeps a `--help` next word as help.
mod words;

pub(crate) fn at_word_start(
    words: &[&[u8]],
    letters: &[u8],
    value_letters: &[u8],
    kept_value_letters: &[u8],
) -> bool {
    let mut index = 0;
    while let Some(word) = words.get(index) {
        if *word == b"--help" as &[u8] {
            return true;
        }
        match optparse::word_class(word) {
            Boundary::Data | Boundary::Terminator => return false,
            Boundary::OptionWord => {}
        }
        if word.get(1) == Some(&b'-') {
            // A long option (`--dirfd`, `--stdout-capture-limit`) is not
            // this rule's business; the surface's own walk owns it.
            return false;
        }
        let consumed = walk_option_word(
            words,
            index,
            word,
            letters,
            value_letters,
            kept_value_letters,
        );
        if consumed == 0 {
            // A letter the surface does not accept: its own rejection
            // stays in charge, not help.
            return false;
        }
        index += consumed;
    }
    false
}

/// How many words one option word consumes: itself, plus the next word
/// when a value letter ends it. `0` when a letter is not accepted, so the
/// caller stops rather than trusting a word it has not judged.
fn walk_option_word(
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

#[cfg(test)]
mod tests;
