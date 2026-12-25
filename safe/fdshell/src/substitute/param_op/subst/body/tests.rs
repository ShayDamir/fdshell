#![allow(clippy::unwrap_used)]

//! Helper-level pins for the substitution arm's body split and the two surface
//! words: each row feeds the helper the text the program hands it and asserts
//! the helper's **own** answer (the bash value is in the row comment; the
//! program-level rows live in `tests/pattern_subst.rs`).

use alloc::vec::Vec;
use core::ffi::CStr;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::mask::MaskBit;
use crate::state::ShellState;
use crate::substitute::Join;
use crate::substitute::surface::{EscapeArm, PercentArm, TildeArm};

use crate::substitute::param_op::word::Word;

use super::{side, split};

fn s(lit: &'static CStr) -> ShortCStr {
    ShortCStr::from(lit)
}

fn b(lit: &'static CStr) -> Vec<u8> {
    ShortCStr::from(lit).as_bytes().unwrap().to_vec()
}

/// The body splits at the separator into pattern and replacement; a body with
/// no separator is all pattern, so the replacement is empty and the match is
/// deleted (bash `v=abc; ${v/a}` → `bc`).
#[test]
fn the_body_splits_at_the_separator() {
    let (pat, rep) = split(&s(c"a/b"), Some(1));
    assert_eq!(pat.as_bytes().unwrap(), b"a");
    assert_eq!(rep.as_bytes().unwrap(), b"b");
    let (pat, rep) = split(&s(c"abc"), None);
    assert_eq!(pat.as_bytes().unwrap(), b"abc");
    assert!(rep.is_empty());
    // A separator at index 0 leaves an empty pattern; at the end, an empty
    // replacement (bash `${v//q/}` deletes every match).
    let (pat, rep) = split(&s(c"/x"), Some(0));
    assert!(pat.is_empty());
    assert_eq!(rep.as_bytes().unwrap(), b"x");
    let (pat, rep) = split(&s(c"q/"), Some(1));
    assert_eq!(pat.as_bytes().unwrap(), b"q");
    assert!(rep.is_empty());
}

/// The two sides are **not** the same word: the pattern side takes the pattern
/// family's surface (`~` and `%fd` off, escape pairs kept — measured: the tilde
/// does not fire in the pattern), the replacement side the value surface (every
/// arm fires, escapes fold). Both carry the outer word's mask, spans, state and
/// join, and `start` moves to the side's first byte.
#[test]
fn the_two_sides_take_different_surface_policies() {
    let lit = s(c"ab");
    let cell = ForkCell::new(ShellState::new());
    let mask: [MaskBit; 4] = [
        MaskBit::Unquoted,
        MaskBit::Unquoted,
        MaskBit::Unquoted,
        MaskBit::Unquoted,
    ];
    let spans: [usize; 0] = [];
    let word = Word {
        literal: &lit,
        mask: &mask,
        start: 2,
        spans: &spans,
        cell: &cell,
        join: Join::Args,
        force_unquoted: false,
        percent: PercentArm::Fires,
        tilde: TildeArm::Fires,
        escape: EscapeArm::Folds,
    };
    let lit = s(c"ab");
    let pat = side(&word, &lit, 2, true);
    assert_eq!(pat.start, 2);
    assert_eq!(pat.percent, PercentArm::Off);
    assert_eq!(pat.tilde, TildeArm::Off);
    assert_eq!(pat.escape, EscapeArm::Keeps);
    let rep = side(&word, &lit, 5, false);
    assert_eq!(rep.start, 5);
    assert_eq!(rep.percent, PercentArm::Fires);
    assert_eq!(rep.tilde, TildeArm::Fires);
    assert_eq!(rep.escape, EscapeArm::Folds);
    // The outer word's context travels with both sides.
    assert_eq!(pat.mask, &mask[..]);
    assert!(pat.spans.is_empty());
    assert_eq!(rep.join, Join::Args);
    assert!(!rep.force_unquoted);
}
