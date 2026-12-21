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
/// too: the pair rule counts them as the walk's **nesting** (`segment/subshell`'s
/// `pair`), so the `)` that owes them is data — and the subshell still closes at
/// its own `)`. Their token-layer twin is the `(` operator token (task #750).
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

/// The glued closer (task #750): the `)` of `(echo hi)` is the operator's own,
/// so the walk closes at it with no word-start test — and the shapes whose `(`
/// is nesting keep their own closer: the definer's `f()`, the array's `m=(1`,
/// the arithmetic `((1))` and a `case` arm's `(a*)` behind its open block.
#[test]
fn the_glued_closer_closes_and_the_nesting_does_not() {
    for (line, want, closed) in [
        (b"(echo hi)".as_slice(), 8, true),
        (b"(echo a; echo b)", 15, true),
        (b"( (echo n) )", 11, true),
        (b"(f() { :; }; echo a)", 19, true),
        (b"(m=(1); echo a)", 14, true),
        (b"( ((1)); echo a )", 16, true),
        (b"( case x in (a*) echo c ;; esac )", 32, true),
        (b"( case x in x) echo c ;; esac )", 30, true),
        // A `case` in a **triple** nesting: the run restart each opener writes
        // is what lets the next `(` read an empty run and open, so the depth
        // reaches 0 at the last `)` — read from the `(` itself and the inner
        // pair nests instead, the walk owes a closer it never spends and the
        // span ends one byte short (bash runs `y` here).
        (b"( ( ( case x in x) echo y;; esac ) ) )", 37, true),
        // A `{ …; }` group in a glued subshell's body: the walk reads words,
        // not operator bytes, so the `)` at the end is the subshell's own.
        (b"(echo a { :; })", 14, true),
    ] {
        let mut quotes = Quotes::new();
        let (close, got) = scan_paren_block(line, 1, &mut quotes);
        assert_eq!((close, got), (want, closed), "{line:?}");
    }
}

/// A `(` at a command run **inside** the subshell's own keyword block is the
/// body's subshell (task #811): the pair rule nests it instead of counting a
/// level its `)` could never pay back at the block depth, so the walk arrives at
/// the outer `)` with the depth back at 0 and the block closes — the byte-scan
/// twin of `tests/subshell.rs`'s end-to-end rows.
#[test]
fn an_in_block_opener_nests_so_the_outer_paren_closes() {
    for (line, want, closed) in [
        (
            b"( for j in 1; do echo c; ( echo a ); done )".as_slice(),
            42,
            true,
        ),
        (b"( case x in x) echo c; ( echo a ) ;; esac )", 42, true),
        // The `do (` shape keeps closing where it always did (#751's row).
        (b"( for j in 1; do ( echo a ); done )", 34, true),
    ] {
        let mut quotes = Quotes::new();
        let (close, got) = scan_paren_block(line, 1, &mut quotes);
        assert_eq!((close, got), (want, closed), "{line:?}");
    }
}
