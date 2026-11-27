//! Rule 2's probe of `past_subscript`: the helper's **own** answer, not the walk's.
//! `substitute/tests.rs::scan_reads_both_spellings_of_the_four_arms` already pins the
//! walk — its `a[x-]-z` row puts an operator byte inside the subscript, which is what
//! kills each `-` mutant — because the walk steps over a lone `]` and normalizes the
//! shifted resume away. These rows pin the resume index itself, the number each `*`
//! mutant moved one byte back onto the `]`.

use super::past_subscript;

/// A two-byte subscript: the answer is the byte after the `]`. Each single-operator
/// mutant (`open * 1 + depth + 1`, `open + 1 * depth + 1`, `open + 1 + depth * 1`)
/// answers the `]` itself.
#[test]
fn the_subscript_answer_is_one_past_the_bracket() {
    assert_eq!(past_subscript(b"a[xy]z", 1), Some(5));
}

/// The same bracket, a one-byte subscript: the numbers move, so the pin is not a
/// one-input coincidence.
#[test]
fn a_one_byte_subscript_resumes_one_past_its_bracket() {
    assert_eq!(past_subscript(b"a[x]y", 1), Some(4));
}

/// And a bracket that is not the second byte, so the `open * 1` mutant has an `open`
/// of its own to keep: the honest answer is one past the `]`, the mutant's is the `]`.
#[test]
fn a_deeper_open_keeps_its_own_offset() {
    assert_eq!(past_subscript(b"ab[c]d", 2), Some(5));
}
