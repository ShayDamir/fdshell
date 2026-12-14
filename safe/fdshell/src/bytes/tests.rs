#![allow(clippy::indexing_slicing)]
use super::*;

// The one escape-pair rule, spelled out for its four callers (task #156).
// Outside any span the pair applies; inside a plain `'…'` span it does not
// (POSIX §2.2.3 — a backslash there is literal, `echo 'a\'` keeps it); inside a
// `$'…'` span it does (bash decodes `$'a\'b'` to `a'b`).

#[test]
fn escape_pair_applies_outside_a_span() {
    assert!(escape_applies(false, false, ESCAPE));
    assert!(
        !escape_applies(false, false, b'x'),
        "an ordinary byte is not an escape pair"
    );
}

#[test]
fn escape_pair_does_not_apply_inside_a_plain_span() {
    assert!(
        !escape_applies(true, false, ESCAPE),
        "a plain span has no escape pair: its backslash is literal"
    );
    assert!(!escape_applies(true, false, b'x'));
}

#[test]
fn escape_pair_applies_inside_an_ansi_c_span() {
    assert!(
        escape_applies(true, true, ESCAPE),
        "the escaped `'` of a $'…' span never closes it"
    );
    assert!(
        !escape_applies(true, true, b'x'),
        "only the backslash opens a pair"
    );
}

// The keyword boundary's two operand classes, each answered on its own (task
// #396): whitespace, and the metacharacter set. Both classes are pinned so the
// `||` between them carries the whole rule, and the answer is pinned in both
// directions.
#[test]
fn word_break_answers_both_operand_classes() {
    for b in [b' ', b'\t', b'\n', b';', b'|', b'&', b'<', b'>', b'(', b')'] {
        assert!(word_break(b), "{} breaks a keyword word", b as char);
    }
    for b in [
        b'a', b'0', b'_', b'-', b'.', b'/', b'{', QUOTE, b'#', SQUOTE,
    ] {
        assert!(!word_break(b), "{} is a word byte", b as char);
    }
}
