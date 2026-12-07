use super::*;

#[test]
fn an_unclosed_paren_fragment_bails() {
    // The word-level contract: a `$( … )` the word cannot close is a fragment,
    // and the caller keeps the word literal rather than bail (task #561).
    assert!(truncated(b"a$(echo b"));
    // Conservative by design: a `$(`-lookalike counts as unclosed.
    assert!(truncated(b"a$("));
}

#[test]
fn an_unclosed_backtick_fragment_bails() {
    assert!(truncated(b"a`echo b"));
}

#[test]
fn a_closed_span_is_no_fragment() {
    assert!(!truncated(b"a$(echo b)c"));
    assert!(!truncated(b"a`echo b`"));
}

#[test]
fn the_guard_skips_escape_pairs() {
    // An escaped `$(` opens no span, so there is nothing to leave unclosed.
    assert!(!truncated(b"a\\$(echo b"));
    // The closing backtick is sought past the pairs, so a `\`` is data and the
    // span never closes: the word is a fragment.
    assert!(truncated(b"a`b\\`c"));
}
