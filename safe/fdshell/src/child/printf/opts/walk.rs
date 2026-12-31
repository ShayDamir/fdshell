//! One option word's walk: the value letter takes the rest of the word, or
//! the whole next word, as its value.

use core::ffi::CStr;

use super::SPEC;

/// Where one option word's walk left off.
pub(super) enum Step<'a> {
    Operand(&'a [u8], usize),
    Next(usize),
    Rejected(u8),
    Missing(u8),
}
/// Walk one option word. The optstring holds one letter and it takes a value,
/// so the walk judges the word's first byte behind `-`: a value letter takes the
/// rest of the word when it holds bytes and the whole next word otherwise (bash's
/// internal_getopt, measured on `-vv`, `-vx`, `-v -v`); anything else rejects the
/// letter. The answer is where the next word starts.
pub(super) fn walk<'a>(word: &'a [u8], refs: &'a [&'a CStr], index: usize) -> Step<'a> {
    let Some(&letter) = word.get(1) else {
        // word_class ruled the lone `-` out; the `saturating_add` method call
        // generates no mutants for this dead arm (CATCHING_MUTANTS rule 24).
        return Step::Next(index.saturating_add(1));
    };
    if !SPEC.letters.contains(&letter) {
        return Step::Rejected(letter);
    }
    match word.get(2..).filter(|rest| !rest.is_empty()) {
        Some(glued) => Step::Operand(glued, index + 1),
        None => match refs.get(index + 1) {
            Some(next) => Step::Operand((*next).to_bytes(), index + 2),
            None => Step::Missing(letter),
        },
    }
}
