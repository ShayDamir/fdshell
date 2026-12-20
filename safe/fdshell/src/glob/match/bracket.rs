// mutants: -C --lib -C --test -C glob -- -E 'test(/^glob::/) | test(/^regex::/) | binary(glob)'
//! Bracket expressions `[...]`: span validity and membership.
//!
//! After `[`, an unquoted `!` or `^` negates; a `]` as the first byte is a
//! literal member; the next unquoted `]` closes. Quoted bytes and unquoted
//! `\X` pairs are literal members. The `[:class:]` and `a-z` arms a member may
//! take are in `member::arm`, the scan's cursor state in `member::Members`.

pub(in crate::glob) mod class;
mod member;
mod span;

use crate::mask::MaskBit;
pub(in crate::glob) use span::{negation, quoted, span};

/// Whether `b` is a member of the (valid) bracket expression at `at_open`.
pub(super) fn contains(bytes: &[u8], mask: &[MaskBit], at_open: usize, b: u8) -> bool {
    member::Members::scan(bytes, mask, at_open, b)
}
