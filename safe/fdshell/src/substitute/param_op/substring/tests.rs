#![allow(clippy::unwrap_used)]

//! Helper-level pins for the substring arm: each row feeds the helper the text
//! the program hands it and asserts the helper's **own** answer (the bash value
//! is in the row comment; the program-level rows live in `tests/substring.rs`).

use core::ffi::CStr;
use error_stack::Report;
use sys::ImportedStr;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;

use super::{byte_range, operand, split_body};

type Range = core::ops::Range<usize>;

fn cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

fn s(lit: &'static CStr) -> ShortCStr {
    ShortCStr::from(lit)
}

/// The split at the **first** `:` of the body: `Some` is a present length (its
/// text may be empty), `None` is no length.
fn split(body: &'static CStr) -> (ShortCStr, Option<ShortCStr>) {
    split_body(&s(body))
}

fn range(len: i64, offset: i64, length: Option<i64>) -> Option<Range> {
    byte_range(len, offset, length).unwrap()
}

fn range_err(len: i64, offset: i64, length: Option<i64>) -> Report<ResolveError> {
    match byte_range(len, offset, length) {
        Ok(v) => {
            panic!("expected a bail for len {len} offset {offset} length {length:?}, got {v:?}")
        }
        Err(e) => e,
    }
}

#[test]
fn split_body_cuts_at_the_first_colon() {
    assert_eq!(split(c"1"), (s(c"1"), None));
    assert_eq!(split(c"1:2"), (s(c"1"), Some(s(c"2"))));
    assert_eq!(split(c""), (s(c""), None));
    assert_eq!(split(c":2"), (s(c""), Some(s(c"2"))));
    assert_eq!(split(c"-2"), (s(c"-2"), None));
    assert_eq!(split(c"a:-b"), (s(c"a"), Some(s(c"-b"))));
    assert_eq!(split(c"::2"), (s(c""), Some(s(c":2"))));
    assert_eq!(split(c"1:"), (s(c"1"), Some(s(c""))));
}

#[test]
fn byte_range_clamps_and_wraps_per_bash() {
    // `v=abcabc` (len 6), every bash value measured on bash 5.3.20.
    assert_eq!(range(6, 1, Some(2)), Some(1..3)); // ${v:1:2} -> bc
    assert_eq!(range(6, 3, Some(100)), Some(3..6)); // ${v:3:100} -> abc
    assert_eq!(range(6, 0, Some(6)), Some(0..6)); // ${v:0:6} -> abcabc
    assert_eq!(range(6, -1, None), Some(5..6)); // ${v: -1} -> c
    assert_eq!(range(6, 0, Some(-2)), Some(0..4)); // ${v::-2} -> abca
    assert_eq!(range(6, 1, Some(-1)), Some(1..5)); // ${v:1:-1} -> bcab
    assert_eq!(range(6, -2, Some(-1)), Some(4..5)); // ${v: -2:-1} -> b
    assert_eq!(range(6, 0, Some(-6)), Some(0..0)); // ${v:0:-6} -> empty, not an error
    assert_eq!(range(6, 10, None), None); // ${v:10} -> empty rc 0
    assert_eq!(range(6, 6, None), None); // ${v:6} -> empty rc 0
    assert_eq!(range(6, -10, None), None); // ${v: -10:2} starts before 0 -> empty
}

#[test]
fn a_negative_length_past_the_start_bails() {
    // bash: `substring expression < 0`, rc 1 — fdshell's own wording.
    assert!(matches!(
        range_err(6, 0, Some(-7)).current_context(),
        ResolveError::SubstringNegative
    ));
    assert!(matches!(
        range_err(6, 5, Some(-2)).current_context(),
        ResolveError::SubstringNegative
    ));
    assert!(matches!(
        range_err(6, 3, Some(-4)).current_context(),
        ResolveError::SubstringNegative
    ));
}

#[test]
fn operands_answer_through_arith() {
    let c = cell();
    c.borrow_mut()
        .unwrap()
        .set_var(s(c"a"), ImportedStr::shell(c"1".into()));
    c.borrow_mut()
        .unwrap()
        .set_var(s(c"x"), ImportedStr::shell(c"q".into()));
    // An empty operand text is the zero rule, not an `arith` expression.
    assert_eq!(operand(&s(c""), &c).unwrap(), 0);
    assert_eq!(operand(&s(c"1+1"), &c).unwrap(), 2);
    assert_eq!(operand(&s(c"-2"), &c).unwrap(), -2);
    // A name in arithmetic is a reference (bash's model); a non-integer value
    // answers 0 — that is what makes ${v:v} the whole value.
    assert_eq!(operand(&s(c"a+b"), &c).unwrap(), 1);
    assert_eq!(operand(&s(c"$a"), &c).unwrap(), 1);
    assert_eq!(operand(&s(c"x"), &c).unwrap(), 0);
}
