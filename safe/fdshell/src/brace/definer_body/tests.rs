#![allow(clippy::unwrap_used)]

use crate::scan::Quotes;

/// Span a definer line and return its exclusive end + closed flag.
fn scan(line: &[u8]) -> Option<(usize, bool)> {
    let mut quotes = Quotes::new();
    crate::brace::scan_function_block(line, line, 0, &mut quotes)
}

/// The acceptance row and its spellings (task #802): the body opener is the `(`,
/// the span is the subshell's own pair machinery, and the closer is the `)`.
#[test]
fn a_paren_body_spans_its_subshell() {
    for line in [
        &b"f() ( echo x )"[..],
        &b"f() (echo x)"[..],
        &b"f()   (   echo x   )"[..],
        &b"function f ( echo x )"[..],
        &b"function f ( ) ( echo x )"[..],
    ] {
        assert_eq!(scan(line), Some((line.len(), true)), "{line:?}");
    }
}

/// The brace body keeps its reading — the search finds the `{` exactly where the
/// naive byte search landed.
#[test]
fn the_brace_body_is_unchanged() {
    let line = &b"f() { echo x; }"[..];
    assert_eq!(scan(line), Some((line.len(), true)));
}

/// The body's operators are body data and the byte scan crosses newlines, so a
/// multi-line body spans whole.
#[test]
fn a_paren_body_keeps_operators_and_newlines() {
    let operators = &b"f() ( echo a && echo b )"[..];
    assert_eq!(scan(operators), Some((operators.len(), true)));
    let multiline = &b"f() (\necho x\n)"[..];
    assert_eq!(scan(multiline), Some((multiline.len(), true)));
    let nested = &b"f() ( ( echo x ) )"[..];
    assert_eq!(scan(nested), Some((nested.len(), true)));
    let quoted = &b"f() ( echo \")\" )"[..];
    assert_eq!(scan(quoted), Some((quoted.len(), true)));
}

/// The span covers the redirect words behind the closer exactly as the brace
/// arm's does (task #180's rule, closer-agnostic), and a plain word stays
/// outside — the twin of `brace/tests.rs::the_span_covers_the_redirect_tail`.
#[test]
fn the_span_covers_the_redirect_tail() {
    assert_eq!(scan(b"f() ( echo x ) > a"), Some((18, true)));
    assert_eq!(scan(b"f() ( echo x ) >a"), Some((17, true)));
    assert_eq!(scan(b"f() ( echo x ) 2>&1"), Some((19, true)));
    assert_eq!(scan(b"f() ( echo x ) > a > b"), Some((22, true)));
    assert_eq!(scan(b"f() ( echo x ) echo hi"), Some((14, true)));
    assert_eq!(scan(b"f() ( echo x ) > a echo hi"), Some((18, true)));
}

/// The `( )` filler is not the body opener: the keyword form's parameter-list
/// filler stays accepted, and the leniency family's second pair is the body.
#[test]
fn the_filler_paren_is_not_the_body_opener() {
    for line in [
        &b"function f ( ) { echo hi; }"[..],
        &b"function f () { echo hi; }"[..],
        &b"f( ) { echo hi; }"[..],
        &b"f() ( ) ( echo x )"[..],
    ] {
        assert_eq!(scan(line), Some((line.len(), true)), "{line:?}");
    }
}

/// The leniency walk over plain words: `f() echo { a; }` is claimed today, and
/// `f() echo ( a )` mirrors it — the opener is the `(` past the word.
#[test]
fn a_plain_word_between_the_definer_and_its_body_is_walked_over() {
    let line = &b"f() echo ( a )"[..];
    assert_eq!(scan(line), Some((line.len(), true)));
}

/// A comment row is opaque to the search too (task #518): a paren written in
/// comment text is not the opener, and the real one behind it is.
#[test]
fn a_comment_row_hides_a_paren_written_in_its_text() {
    let plain = &b"f()\n# c\n( echo a )"[..];
    assert_eq!(scan(plain), Some((plain.len(), true)));
    let paren_in_comment = &b"f()\n# c (\n( echo a )"[..];
    assert_eq!(scan(paren_in_comment), Some((paren_in_comment.len(), true)));
}

/// The `((` arithmetic pair is not the body opener, so the row keeps today's
/// unclosed claim (bash accepts an arithmetic-command body and its call
/// arithmetic-errors anyway — a recorded residual, not this task's).
#[test]
fn the_arithmetic_pair_is_not_the_body_opener() {
    let line = &b"f() (( echo x ))"[..];
    assert_eq!(scan(line), Some((line.len(), false)));
}

/// No body opener → today's exact path: the unclosed brace claim, whose report
/// names the definer. The `( )` spellings never reach the builder — the filler
/// rule leaves them the unclosed claim.
#[test]
fn a_bodyless_definer_keeps_the_unclosed_claim() {
    assert_eq!(scan(b"f()"), Some((3, false)));
    assert_eq!(scan(b"f() ("), Some((5, false)));
    assert_eq!(scan(b"f() ( )"), Some((7, false)));
    assert_eq!(scan(b"f() ()"), Some((6, false)));
    assert_eq!(scan(b"function f"), Some((10, false)));
}

/// A non-definer word claims no span, as always.
#[test]
fn non_function_is_rejected() {
    assert_eq!(scan(b"plain command"), None);
}
