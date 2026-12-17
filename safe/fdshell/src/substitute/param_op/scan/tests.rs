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

/// The `@` transform family's scan rows (task #718): one table byte after `@`
/// opens the operator — the case aliases answer the case arm, the rest the
/// transform arm — and the family's width is `@` + one byte whatever the arm.
#[test]
fn the_transform_family_opens_on_one_table_byte() {
    use super::split_operator;
    use crate::substitute::param_op::transform::TransformKind;
    use crate::substitute::param_op::{CaseKind, ParamOp, Spelling};
    use sys::ShortCStr;
    let scan = |body: &'static core::ffi::CStr| split_operator(&ShortCStr::from(body), &[], 0);
    let s = |lit: &'static core::ffi::CStr| ShortCStr::from(lit);
    assert_eq!(
        scan(c"x@Q"),
        Some((s(c"x"), ParamOp::Transform(TransformKind::Quote), s(c"")))
    );
    assert_eq!(
        scan(c"x@K"),
        Some((s(c"x"), ParamOp::Transform(TransformKind::Quote), s(c"")))
    );
    assert_eq!(
        scan(c"x@k"),
        Some((s(c"x"), ParamOp::Transform(TransformKind::Quote), s(c"")))
    );
    assert_eq!(
        scan(c"x@E"),
        Some((s(c"x"), ParamOp::Transform(TransformKind::Escape), s(c"")))
    );
    assert_eq!(
        scan(c"x@a"),
        Some((
            s(c"x"),
            ParamOp::Transform(TransformKind::AttrFlags),
            s(c"")
        ))
    );
    assert_eq!(
        scan(c"x@A"),
        Some((
            s(c"x"),
            ParamOp::Transform(TransformKind::AssignForm),
            s(c"")
        ))
    );
    assert_eq!(
        scan(c"x@U"),
        Some((s(c"x"), ParamOp::Case(CaseKind::Upper(true)), s(c"")))
    );
    assert_eq!(
        scan(c"x@u"),
        Some((s(c"x"), ParamOp::Case(CaseKind::Upper(false)), s(c"")))
    );
    assert_eq!(
        scan(c"x@L"),
        Some((s(c"x"), ParamOp::Case(CaseKind::Lower(true)), s(c"")))
    );
    // The family's width is two whatever the arm answers: `@u`'s single case
    // spelling would slice one byte too few and make `u` the pattern argument.
    assert_eq!(
        scan(c"x@uq"),
        Some((s(c"x"), ParamOp::Case(CaseKind::Upper(false)), s(c"q")))
    );
    // Bytes outside the table keep their name reading, so the whole content is
    // the name and no operator opens — bash's `bad substitution` rows.
    assert_eq!(scan(c"x@z"), None);
    assert_eq!(scan(c"x@P"), None);
    assert_eq!(scan(c"x@"), None);
    assert_eq!(scan(c"@Q"), None);
    // A subscript keeps its bytes for the name; the `@` behind it opens.
    assert_eq!(
        scan(c"a[0]@U"),
        Some((s(c"a[0]"), ParamOp::Case(CaseKind::Upper(true)), s(c"")))
    );
    assert_eq!(
        scan(c"a[@]@Q"),
        Some((s(c"a[@]"), ParamOp::Transform(TransformKind::Quote), s(c"")))
    );
    assert_eq!(
        scan(c"a[x@]-z"),
        Some((s(c"a[x@]"), ParamOp::Default(Spelling::Bare), s(c"z")))
    );
}
