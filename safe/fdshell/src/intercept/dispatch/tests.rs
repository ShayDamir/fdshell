//! The `handled` adapter's own contract, pinned at the helper (task #799,
//! CATCHING_MUTANTS rule 33): every handler routed through it today answers
//! `Ok(true)`, so the `false` row is unreachable from the dispatch table —
//! the pin protects the adapter's spec, not a program-level difference.

#[test]
fn handled_true_answers_some_with_no_fields() {
    assert!(matches!(super::handled(true), Some((None, None))));
}

#[test]
fn handled_false_answers_none() {
    assert!(super::handled(false).is_none());
}
