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

// The edge-fold rule of the recognition table (task #573): bash removes every
// `\<newline>` pair before tokenizing, so a keyword word is read without the
// pairs at its **edges** — and only there. A mid-word pair is word text
// (task #765 owns it), and a `\X` pair of any other kind is the escape-pair
// rule's, untouched. The token reader passes `None` (its word carries the pair),
// the scan reader passes the byte after its trimmed run.

#[test]
fn a_continuation_pair_is_stripped_from_the_word_edges() {
    assert_eq!(
        continuation_free(b"\\\ndone", None),
        b"done",
        "a leading pair"
    );
    assert_eq!(
        continuation_free(b"done\\\n", None),
        b"done",
        "a trailing pair"
    );
    assert_eq!(
        continuation_free(b"\\\ndone\\\n", None),
        b"done",
        "both edges at once"
    );
    assert_eq!(
        continuation_free(b"\\\n\\\ndone\\\n\\\n", None),
        b"done",
        "a repeated pair at each edge"
    );
    assert_eq!(continuation_free(b"", None), b"", "an empty word");
    assert_eq!(
        continuation_free(b"\\\n", None),
        b"",
        "a word that is only a pair"
    );
}

#[test]
fn a_line_break_after_the_word_takes_its_dangling_backslash() {
    // The scan reader's run is trimmed, so a trailing pair's newline is gone and
    // the word ends in the pair's `\` alone: the line break behind it is what
    // makes that `\` a continuation.
    assert_eq!(
        continuation_free(b"done\\", Some(b'\n')),
        b"done",
        "the trimmed trailing pair"
    );
    assert_eq!(
        continuation_free(b"\\\ndone\\", Some(b'\n')),
        b"done",
        "both edges, the trailing one trimmed"
    );
    assert_eq!(
        continuation_free(b"done\\", None),
        b"done\\",
        "no line break behind: end of input, bash's syntax error"
    );
    assert_eq!(
        continuation_free(b"done\\", Some(b' ')),
        b"done\\",
        "an escaped space is no line continuation"
    );
    assert_eq!(
        continuation_free(b"done\\\\", Some(b'\n')),
        b"done\\",
        "an escaped backslash leaves one, which the boundary then refuses"
    );
}

#[test]
fn a_mid_word_or_other_escape_pair_stays_in_the_word() {
    assert_eq!(
        continuation_free(b"d\\\none", None),
        b"d\\\none",
        "a mid-word pair is word text (task #765)"
    );
    assert_eq!(
        continuation_free(b"\\\nd\\\none", None),
        b"d\\\none",
        "the edges go, the mid-word pair stays"
    );
    assert_eq!(
        continuation_free(b"done\\x", None),
        b"done\\x",
        "a `\\X` pair of another kind is the escape rule's"
    );
    assert_eq!(
        continuation_free(b"done\\ ", None),
        b"done\\ ",
        "an escaped space is not a line continuation"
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
