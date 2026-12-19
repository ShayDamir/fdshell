#![allow(clippy::indexing_slicing)]
use super::*;

// The `<(` pair is consumed together, advancing two positions and raising the
// paren depth — the region's own opener, exactly like `$(` (task #19).
#[test]
fn advance_read_paren_pair_advances_two() {
    let mut s = ScanState::new();
    let next = s.advance(b"<(x", 0);
    assert_eq!(next, 2, "< ( must be consumed together");
    assert_eq!(s.paren_depth, 1);
    assert!(s.word_active, "the pair is word content");
}

// The `>(` pair, the write direction: the same arm, the same delta.
#[test]
fn advance_write_paren_pair_advances_two() {
    let mut s = ScanState::new();
    let next = s.advance(b">(x", 0);
    assert_eq!(next, 2, "> ( must be consumed together");
    assert_eq!(s.paren_depth, 1);
    assert!(s.word_active);
}

// The depth is the region marker every separator scanner reads: inside a region
// a `;`, `|`, `&&` or newline stays data, so the depth survives them and only
// the closing `)` brings it back — the region is one unit for the whole scan.
#[test]
fn advance_region_depth_survives_inner_separators_and_closes() {
    let mut s = ScanState::new();
    let mut i = s.advance(b"<(a;b|c&&d\ne)", 0);
    assert_eq!(s.paren_depth, 1);
    // Every byte inside the region is scanned with the depth still raised.
    while i < 12 {
        let b = b"<(a;b|c&&d\ne)"[i];
        i = s.advance(b"<(a;b|c&&d\ne)", i);
        assert_eq!(
            s.paren_depth, 1,
            "byte {b:?} inside the region must not change its depth"
        );
    }
    // The byte at 12 is the closing `)`: it ends the region.
    assert_eq!(s.advance(b"<(a;b|c&&d\ne)", i), 13);
    assert_eq!(s.paren_depth, 0, "the region is closed");
}

// An inner `(` nests the depth, its `)` un-nests it: the region stays one unit
// and the outer close is the one that ends it.
#[test]
fn advance_nested_paren_nests_the_depth() {
    let mut s = ScanState::new();
    let mut i = s.advance(b"<(a$(b))", 0);
    assert_eq!(s.paren_depth, 1);
    while i < 7 {
        i = s.advance(b"<(a$(b))", i);
    }
    assert_eq!(
        s.paren_depth, 1,
        "the inner region closed, the outer one is open"
    );
    assert_eq!(s.advance(b"<(a$(b))", i), 8);
    assert_eq!(s.paren_depth, 0);
}

// A `(` met while a region is already open nests the depth, so its own `)`
// un-nests and the region's closer is still the last byte: the nested arm's depth
// test decides the state the whole walk ends in (task #19).
#[test]
fn advance_nested_paren_under_a_region_owns_its_closer() {
    let mut s = ScanState::new();
    let line = b"$(a(b) c)";
    let mut i = 0;
    while i < line.len() {
        i = s.advance(line, i);
    }
    assert_eq!(s.paren_depth, 0, "the region closed at the last `)`");
    assert!(s.word_active, "the region's `)` was the last word byte");
}

// The closing backtick ends the tick and the walk resumes at the byte **after**
// it: the tick stays closed at the end of the line, and the `;` behind it breaks
// the word (task #19).
#[test]
fn advance_closing_backtick_ends_the_tick() {
    let mut s = ScanState::new();
    let line = b"`a`;";
    let mut i = 0;
    while i < line.len() {
        i = s.advance(line, i);
    }
    assert!(!s.in_backtick, "the pair closed");
    assert!(!s.word_active, "the `;` after the pair breaks the word");
}

// A quote is a word break, so `">("` is not the pair: the arm is gated on a bare
// byte and a quoted trigger is an ordinary byte (bash prints `">()"` literally).
#[test]
fn advance_quoted_angle_before_paren_is_data() {
    let mut s = ScanState::new();
    let line = b"\">()\"";
    let mut i = s.advance(line, 0);
    assert_eq!(i, 1, "the opening quote is one byte");
    assert!(
        s.in_quote,
        "the quote is open, so the next byte is not bare"
    );
    i = s.advance(line, i);
    assert_eq!(i, 2, "the quoted `<` advances one, not two");
    assert_eq!(s.paren_depth, 0, "no region opens");
}

// A backslash shields the trigger byte, so `\>(` is not the pair either: the
// escape pair is consumed together and the `>` is never reached (task #19).
#[test]
fn advance_escaped_angle_is_not_the_pair() {
    let mut s = ScanState::new();
    assert_eq!(s.advance(b"\\>(x)", 0), 2, "the escape pair is one unit");
    assert_eq!(s.paren_depth, 0, "no region opens");
}

// A bare `<`/`>` with anything but `(` after it keeps its own rule: a word break,
// no depth change — the new arm takes only the exact pair.
#[test]
fn advance_angle_alone_stays_a_word_break() {
    for line in [b">x" as &[u8], b"<x", b"> x", b">"] {
        let mut s = ScanState::new();
        let next = s.advance(line, 0);
        assert_eq!(next, 1, "{line:?}");
        assert_eq!(s.paren_depth, 0);
        assert!(!s.word_active, "{line:?} breaks the word");
    }
}

// The `\<newline>` pair is bash's line continuation: it is removed **before**
// tokenizing, so it is no more word content than a space is. At a word start the
// word stays unstarted, which is what lets a `)` behind it close a subshell, a
// `{` open a group and a `#` read as a comment (task #765).
#[test]
fn advance_word_start_continuation_pair_leaves_the_word_unstarted() {
    let mut s = ScanState::new();
    let next = s.advance(b"\\\n)", 0);
    assert_eq!(next, 2, "the pair is consumed together");
    assert!(!s.word_active, "a word-start pair is not word content");
    assert!(
        s.at_word_start(),
        "so the `)` behind it sits at a word start"
    );
}

// The same pair mid-word keeps the word alive: `d\<NL>one` is one word, and the
// recognition table's fold is what reads it as `done`.
#[test]
fn advance_mid_word_continuation_pair_keeps_the_word_alive() {
    let mut s = ScanState::new();
    s.advance(b"d\\\none", 0);
    let next = s.advance(b"d\\\none", 1);
    assert_eq!(next, 3, "the pair is consumed together");
    assert!(s.word_active, "the word survives its own continuation");
}

// Every other `\X` shields a real word byte, so the word is active either way —
// the guards (`done\ `, `done\\`, a trailing `done\`) stay syntax errors.
#[test]
fn advance_other_escape_pair_still_activates_the_word() {
    for line in [b"\\ x" as &[u8], b"\\\\", b"\\"] {
        let mut s = ScanState::new();
        let next = s.advance(line, 0);
        assert!(s.word_active, "{line:?}");
        assert_eq!(next, line.len().min(2), "{line:?}");
    }
}
