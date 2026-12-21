#![allow(clippy::unwrap_used)]

use super::{Opener, opener};
use crate::parse::token::tokenize;

/// The opener of `line`'s token list, as `(kind, index)`.
fn at(line: &[u8]) -> Option<(Opener, usize)> {
    opener(&tokenize(line).unwrap(), line)
}

/// The brace spelling keeps its reading: the `{` token is the opener, at the
/// index the naive search landed on.
#[test]
fn the_brace_token_is_the_opener() {
    for (line, want) in [
        (&b"f() { echo x; }"[..], 2usize),
        (&b"function f { echo x; }"[..], 2),
        // The keyword form's filler pair pushes the `{` past tokens 2-3.
        (&b"function f ( ) { echo x; }"[..], 4),
        (&b"f( ) { echo x; }"[..], 2),
    ] {
        assert_eq!(at(line), Some((Opener::Brace, want)), "{line:?}");
    }
}

/// The paren spelling: the body `(` token is the opener, and the definer's own
/// `f(`/`)` pair (tokens 0-1) is never read as one.
#[test]
fn the_paren_token_is_the_opener() {
    for line in [
        &b"f() ( echo x )"[..],
        &b"f() (echo x)"[..],
        &b"function f ( echo x )"[..],
    ] {
        assert_eq!(at(line), Some((Opener::Paren, 2)), "{line:?}");
    }
}

/// A `( )` token pair is the definer's parameter-list filler, so the search
/// skips it and keeps walking — the token twin of `keywords::filler_paren`.
#[test]
fn a_filler_paren_token_pair_is_skipped() {
    assert_eq!(at(b"f() ( )"), None);
    assert_eq!(at(b"f() ()"), None);
    assert_eq!(at(b"f() ( ) ( echo x )"), Some((Opener::Paren, 4)));
    assert_eq!(at(b"function f ( ) ( echo x )"), Some((Opener::Paren, 4)));
}

/// The leniency walk over other words: `f() echo { a; }` is a definition today,
/// so the search walks `echo` and finds the `{`; `f() echo ( a )` mirrors it.
#[test]
fn a_plain_word_is_walked_over() {
    assert_eq!(at(b"f() echo { a; }"), Some((Opener::Brace, 3)));
    assert_eq!(at(b"f() echo ( a )"), Some((Opener::Paren, 3)));
}

/// A statement with no body opener answers `None`: the definer production is what
/// turns that into "not a definition", and a `( … )` subshell's own tokens (the
/// search starts at token 2) never reach it.
#[test]
fn a_statement_without_a_body_opener_has_none() {
    assert_eq!(at(b"echo a"), None);
    assert_eq!(at(b"f()"), None);
    assert_eq!(at(b"( echo a )"), None);
    assert_eq!(at(b"( { echo a; } )"), None);
}

/// The search answers the opener's *existence*; the definer **production** is what
/// turns a statement with an opener token but no definer pair into a plain command
/// (`echo a ( b )` runs its words).
#[test]
fn an_opener_token_without_a_definer_pair_is_not_a_definition() {
    assert_eq!(at(b"echo a ( b )"), Some((Opener::Paren, 2)));
    assert!(!super::super::is_function_def(
        &tokenize(b"echo a ( b )").unwrap(),
        b"echo a ( b )"
    ));
}

/// A quoted opener is word data (task #247), so the search walks over it.
#[test]
fn a_quoted_opener_is_word_data() {
    assert_eq!(at(b"f() \"{\""), None);
    assert_eq!(at(b"f() \"(\""), None);
}

/// A `((`-prefixed arithmetic word never matches: the tokenizer emits no bare `(`
/// token for it (task #750), so the row keeps the byte layer's unclosed claim.
#[test]
fn an_arithmetic_word_is_not_an_opener_token() {
    assert_eq!(at(b"f() (( echo x ))"), None);
}
