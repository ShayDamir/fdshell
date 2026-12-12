#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use super::*;
use crate::scan::Quotes;

/// The walk closes at the subshell's own `)`, skipping the bytes that are not
/// the pair: quotes, `$( … )` regions, nested subshells, heredoc bodies and
/// comments (task #316's scan).
#[test]
fn scan_closes_at_the_subshells_own_paren() {
    for (line, want, closed) in [
        (b"( echo a )".as_slice(), 9, true),
        (b"( ( echo n ) )", 13, true),
        // Triple nesting: the second opener's run rule reads the first opener's
        // `run_start` — a run that starts inside the outer `(` is empty, so the
        // innermost `(` deepens the count and the walk closes at the last `)`.
        (b"( ( ( echo n ) ) )", 17, true),
        (b"( echo \"(a\" )", 12, true),
        (b"( echo $(echo a) )", 17, true),
        // A bare `)` inside a quoted region is region data: the pair rows read
        // the scan state's quote flags, so the walk closes at the real closer.
        (b"( echo 'a  )' )", 14, true),
        (b"( echo `a  )` )", 14, true),
        (b"( cat <<T )", 10, true),
        (b"( echo a", 8, false),
        (b"( ( echo n", 10, false),
    ] {
        let mut quotes = Quotes::new();
        let (close, got) = scan_paren_block(line, 1, &mut quotes);
        assert_eq!((close, got), (want, closed), "{line:?}");
    }
}

/// A heredoc body is opaque: the `)` written as a body line is body data, and
/// the walk resumes past the delimiter line to the subshell's own closer (the
/// brace scan's rule, task #432's twin).
#[test]
fn heredoc_body_is_opaque() {
    let mut quotes = Quotes::new();
    let (close, closed) = scan_paren_block(b"( cat <<T\n)\nT\n)", 1, &mut quotes);
    assert_eq!((close, closed), (14, true));
}

/// A quoted `(` is word data: the walk never counts it, so the block closes at
/// its own closer (the tokenizer's quote rule, read at byte granularity).
#[test]
fn quoted_paren_is_word_data() {
    let mut quotes = Quotes::new();
    let (close, closed) = scan_paren_block(b"( echo \"(a\" )", 1, &mut quotes);
    assert_eq!((close, closed), (12, true));
}

/// The glued `(cat` and the argument `m=(1` stay word data at byte granularity
/// too: the pair rows read command position only (`segment/subshell`'s run
/// rule), so the walk does not count a `(` written inside a word's run — and
/// the subshell still closes at its own `)` (the token layer's glued reading
/// is task #750's migration).
#[test]
fn glued_paren_is_word_data() {
    let mut quotes = Quotes::new();
    // `(cat` behind a word: its `(` is no opener (the run is not empty) and its
    // `)` is no closer (the word is still active), so the last `)` closes.
    let (close, closed) = scan_paren_block(b"( echo (cat) )", 1, &mut quotes);
    assert_eq!((close, closed), (13, true), "( echo (cat) )");
    // `m=(1` inside a subshell: the `(` sits in `m=`'s run — word data.
    let mut quotes = Quotes::new();
    let (close, closed) = scan_paren_block(b"( m=(1) ; echo a )", 1, &mut quotes);
    assert_eq!((close, closed), (17, true), "( m=(1) ; echo a )");
}

/// The arithmetic `((` region is consumed whole by the scan state: its bytes
/// never reach the pair rows, and the subshell closes at its own `)`.
#[test]
fn arith_paren_region_is_consumed_whole() {
    let mut quotes = Quotes::new();
    let (close, closed) = scan_paren_block(b"( ((1)) ; echo a )", 1, &mut quotes);
    assert_eq!((close, closed), (17, true), "( ((1)) ; echo a )");
}

/// A `#` comment at a word start skips to the line end: a `)` written in
/// comment text is not the closer, so the subshell stays open (the brace
/// scan's rule, task #518).
#[test]
fn comment_text_holds_no_closer() {
    let mut quotes = Quotes::new();
    let (close, closed) = scan_paren_block(b"( echo a # c )", 1, &mut quotes);
    assert_eq!((close, closed), (14, false), "( echo a # c )");
}
