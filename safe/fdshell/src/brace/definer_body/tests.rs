#![allow(clippy::unwrap_used)]

use crate::scan::Quotes;

/// Span a definer line and return its `(sep, resume, tail_closed, closed)` span.
fn scan(line: &[u8]) -> Option<(usize, usize, bool, bool)> {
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
        assert_eq!(
            scan(line),
            Some((line.len(), line.len() + 1, true, true)),
            "{line:?}"
        );
    }
}

/// Task #861: a `time [-p]` prefix in front of the definer does not
/// move the body opener — the seed is past the prefix, so the brace
/// and paren bodies span exactly as unprefixed, and a prefixed
/// bodyless definer keeps the unclosed claim.
#[test]
fn time_prefixed_definers_span_their_bodies() {
    for line in [
        &b"time f() { echo x; }"[..],
        &b"time -p function f { echo x; }"[..],
        &b"time f() ( echo x )"[..],
        &b"time -p function f ( echo x )"[..],
    ] {
        assert_eq!(
            scan(line),
            Some((line.len(), line.len() + 1, true, true)),
            "{line:?}"
        );
    }
    assert_eq!(scan(b"time f()"), Some((8, 9, true, false)));
    assert_eq!(scan(b"time -p function f"), Some((18, 19, true, false)));
}

/// The brace body keeps its reading — the search finds the `{` exactly where the
/// naive byte search landed.
#[test]
fn the_brace_body_is_unchanged() {
    let line = &b"f() { echo x; }"[..];
    assert_eq!(scan(line), Some((line.len(), line.len() + 1, true, true)));
}

/// The body's operators are body data and the byte scan crosses newlines, so a
/// multi-line body spans whole.
#[test]
fn a_paren_body_keeps_operators_and_newlines() {
    let operators = &b"f() ( echo a && echo b )"[..];
    assert_eq!(
        scan(operators),
        Some((operators.len(), operators.len() + 1, true, true))
    );
    let multiline = &b"f() (\necho x\n)"[..];
    assert_eq!(
        scan(multiline),
        Some((multiline.len(), multiline.len() + 1, true, true))
    );
    let nested = &b"f() ( ( echo x ) )"[..];
    assert_eq!(
        scan(nested),
        Some((nested.len(), nested.len() + 1, true, true))
    );
    let quoted = &b"f() ( echo \")\" )"[..];
    assert_eq!(
        scan(quoted),
        Some((quoted.len(), quoted.len() + 1, true, true))
    );
}

/// The span covers the redirect words behind the closer exactly as the brace
/// arm's does (task #180's rule, closer-agnostic), and a plain word stays
/// outside — the twin of `brace/tests.rs::the_span_covers_the_redirect_tail`.
#[test]
fn the_span_covers_the_redirect_tail() {
    assert_eq!(scan(b"f() ( echo x ) > a"), Some((18, 19, true, true)));
    assert_eq!(scan(b"f() ( echo x ) >a"), Some((17, 18, true, true)));
    assert_eq!(scan(b"f() ( echo x ) 2>&1"), Some((19, 20, true, true)));
    assert_eq!(scan(b"f() ( echo x ) > a > b"), Some((22, 23, true, true)));
    assert_eq!(scan(b"f() ( echo x ) echo hi"), Some((14, 15, true, true)));
    assert_eq!(
        scan(b"f() ( echo x ) > a echo hi"),
        Some((18, 19, true, true))
    );
}

/// The paren body's span extends over a cond operator behind its closer
/// exactly as the brace body's does (task #856): `sep`/`resume` ride the
/// statement end, and a plain word behind the `)` stays outside.
#[test]
fn the_paren_body_span_extends_over_a_cond_operator_tail() {
    assert_eq!(scan(b"f() ( : ) || echo no"), Some((20, 20, true, true)));
    assert_eq!(scan(b"f() ( : ) && echo yes"), Some((21, 21, true, true)));
    assert_eq!(
        scan(b"f() ( : ) > a || echo no"),
        Some((24, 24, true, true))
    );
    assert_eq!(scan(b"f() ( : ) echo"), Some((9, 10, true, true)));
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
        assert_eq!(
            scan(line),
            Some((line.len(), line.len() + 1, true, true)),
            "{line:?}"
        );
    }
}

/// The leniency walk over plain words: `f() echo { a; }` is claimed today, and
/// `f() echo ( a )` mirrors it — the opener is the `(` past the word.
#[test]
fn a_plain_word_between_the_definer_and_its_body_is_walked_over() {
    let line = &b"f() echo ( a )"[..];
    assert_eq!(scan(line), Some((line.len(), line.len() + 1, true, true)));
}

/// A comment row is opaque to the search too (task #518): a paren written in
/// comment text is not the opener, and the real one behind it is.
#[test]
fn a_comment_row_hides_a_paren_written_in_its_text() {
    let plain = &b"f()\n# c\n( echo a )"[..];
    assert_eq!(
        scan(plain),
        Some((plain.len(), plain.len() + 1, true, true))
    );
    let paren_in_comment = &b"f()\n# c (\n( echo a )"[..];
    assert_eq!(
        scan(paren_in_comment),
        Some((
            paren_in_comment.len(),
            paren_in_comment.len() + 1,
            true,
            true
        ))
    );
}

/// The `((` arithmetic pair is not the body opener, so the row keeps today's
/// unclosed claim (bash accepts an arithmetic-command body and its call
/// arithmetic-errors anyway — a recorded residual, not this task's).
#[test]
fn the_arithmetic_pair_is_not_the_body_opener() {
    let line = &b"f() (( echo x ))"[..];
    assert_eq!(scan(line), Some((line.len(), line.len() + 1, true, false)));
}

/// No body opener → today's exact path: the unclosed brace claim, whose report
/// names the definer. The `( )` spellings never reach the builder — the filler
/// rule leaves them the unclosed claim.
#[test]
fn a_bodyless_definer_keeps_the_unclosed_claim() {
    assert_eq!(scan(b"f()"), Some((3, 4, true, false)));
    assert_eq!(scan(b"f() ("), Some((5, 6, true, false)));
    assert_eq!(scan(b"f() ( )"), Some((7, 8, true, false)));
    assert_eq!(scan(b"f() ()"), Some((6, 7, true, false)));
    assert_eq!(scan(b"function f"), Some((10, 11, true, false)));
}

/// A non-definer word claims no span, as always.
#[test]
fn non_function_is_rejected() {
    assert_eq!(scan(b"plain command"), None);
}
