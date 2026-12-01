#![allow(clippy::indexing_slicing)]
use super::*;

// The gate is raw text, and the process substitution's `<(`/`>(` pair is one of
// its triggers on **every** surface — including the redirect target, where the
// `%` arm is off (task #19). Without the pair in the gate, `cat < <(echo hi)`
// keeps the no-trigger fast path and opens the literal word as a file.
#[test]
fn the_paren_pair_is_a_trigger_on_both_surfaces() {
    for percent in [PercentArm::Fires, PercentArm::Off] {
        assert!(
            has_trigger(b"a<(x)b", percent),
            "read direction, {percent:?}"
        );
        assert!(
            has_trigger(b"a>(x)b", percent),
            "write direction, {percent:?}"
        );
    }
}

// A `(` with no angle byte in front of it is not the pair: the word keeps the
// no-trigger fast path, which is what every pre-existing redirect-target row
// (globs, `%`-only words) is measured against.
#[test]
fn a_lone_paren_is_not_a_trigger() {
    assert!(!has_trigger(b"a(x)b", PercentArm::Off));
    assert!(!has_trigger(b"a(x)b", PercentArm::Fires));
    assert!(!has_trigger(b"(x)", PercentArm::Off));
}

// The pair needs no closer and no word start: the gate is a **raw-text** test, so
// an unopened spelling still enters the pipeline, where the arm's own mask-bit
// gate leaves it literal — an escape pair is the same case (POSIX #4.1).
#[test]
fn the_pair_needs_no_closer_and_survives_an_escape_pair() {
    assert!(has_trigger(b"a<(x", PercentArm::Off));
    assert!(has_trigger(b"a\\>(x)b", PercentArm::Off));
    assert!(has_trigger(b"a\\<(x", PercentArm::Fires));
}

// The pre-existing triggers, as controls for the arm policies: the `%` arm is
// live only on the `Fires` surface (task #371), the `~` arm is positional
// (task #620), and `$`/backtick are live everywhere.
#[test]
fn the_other_triggers_keep_their_policies() {
    assert!(has_trigger(b"a%b", PercentArm::Fires));
    assert!(!has_trigger(b"a%b", PercentArm::Off));
    assert!(has_trigger(b"~x", PercentArm::Off));
    assert!(!has_trigger(b"a~x", PercentArm::Off));
    assert!(has_trigger(b"$x", PercentArm::Off));
    assert!(has_trigger(b"`x`", PercentArm::Off));
}
