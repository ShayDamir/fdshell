// mutants: -C --lib -C --test -C pattern_subst -- -E 'test(/^substitute::/) | binary(pattern_subst)'

use sys::ShortCStr;

use crate::substitute::surface::{EscapeArm, PercentArm, TildeArm};

use super::super::word::Word;

/// The body's pattern and replacement texts. A body with no separator is all
/// pattern, so the replacement is empty and the match is deleted.
pub(super) fn split(body: &ShortCStr, sep: Option<usize>) -> (ShortCStr, ShortCStr) {
    match sep {
        Some(i) => (
            body.get(..i).unwrap_or_default(),
            body.get(i + 1..).unwrap_or_default(),
        ),
        None => (body.clone(), ShortCStr::new()),
    }
}

/// One side of the body as a `Word` of its own: the outer word's mask, spans,
/// state and join travel with it, `start` moves to the side's first byte, and
/// the arm policy is the family's — the pattern side the pattern surface, the
/// replacement side the value surface. The caller swaps the replacement side's
/// mask for the effective one (task #745).
pub(super) fn side<'a>(
    word: &Word<'a>,
    literal: &'a ShortCStr,
    start: usize,
    pattern: bool,
) -> Word<'a> {
    Word {
        literal,
        mask: word.mask,
        start,
        spans: word.spans,
        cell: word.cell,
        join: word.join,
        force_unquoted: false,
        percent: if pattern {
            PercentArm::Off
        } else {
            PercentArm::Fires
        },
        tilde: if pattern {
            TildeArm::Off
        } else {
            TildeArm::Fires
        },
        escape: if pattern {
            EscapeArm::Keeps
        } else {
            EscapeArm::Folds
        },
    }
}

#[cfg(test)]
mod tests;
