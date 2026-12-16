#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use crate::mask::MaskBit;
use crate::mask::tests::runs;
use crate::parse::Token;
use crate::parse::token::tokenize;
use alloc::{vec, vec::Vec};
use sys::ShortCStr;

/// The word text plus its quote mask of every token of `line`.
fn words(line: &[u8]) -> Vec<(ShortCStr, Vec<MaskBit>)> {
    tokenize(line)
        .unwrap()
        .into_iter()
        .map(|Token { word: t, mask, .. }| (t, mask))
        .collect()
}

/// The caret position `line`'s parse error carries (the same number the caret
/// line prints under the offending byte).
fn caret(line: &[u8]) -> usize {
    tokenize(line)
        .expect_err("the line must fail to parse")
        .downcast_ref::<crate::error::parse::ParsePosition>()
        .expect("the report carries a position")
        .pos
}

// The pair is the region's opener: `<( … )` is ONE word, from the trigger byte
// to its closing `)`, and every byte of it is unquoted (task #19).
#[test]
fn process_substitution_region_is_one_word() {
    let w = words(b"cat <(echo hi)");
    assert_eq!(w.len(), 2, "the region is the operand, one token");
    assert_eq!(w[1].0, ShortCStr::from(c"<(echo hi)"));
    assert_eq!(
        w[1].1,
        vec![MaskBit::Unquoted; 10],
        "the region stays unquoted"
    );
}

// The same at `>(` (the write direction), and glued to a word on either side:
// bash's answer for `echo a<(echo hi)b` is one word (`a/dev/fd/63b`).
#[test]
fn region_glues_to_the_word_around_it() {
    assert_eq!(
        words(b"echo a<(echo hi)b")[1].0,
        ShortCStr::from(c"a<(echo hi)b")
    );
    assert_eq!(words(b"echo x>(cat)y")[1].0, ShortCStr::from(c"x>(cat)y"));
}

// A `"` or `'` breaks the pair, so the region is ordinary quoted content: the
// text is the same, the mask is not — bash prints `"<(echo hi)"` literally.
#[test]
fn a_quote_before_the_pair_leaves_the_region_data() {
    let w = words(b"echo \"<(echo hi)\"");
    assert_eq!(w[1].0, ShortCStr::from(c"<(echo hi)"));
    assert_eq!(w[1].1, runs(&[(true, 10)]), "every byte is inside quotes");
    assert_eq!(
        words(b"echo '<(x)'")[1].1,
        runs(&[(true, 4)]),
        "single quotes too"
    );
}

// A backslash shields the trigger byte, so `\>(` does not open a region: the
// escape pair stays in the word text (POSIX #4.1) and the `(` is ordinary word
// content, with the `)` a token of its own. Bash rejects the spelling outright
// — its rc 2 comes from the stray `)` as a metacharacter (task #750's family),
// not from the operator rule: the escaped `>` is no operator, so the glued
// `>>(`/`>&(`-family parse errors (task #687) never reach this word. The
// tokenizer's job is only to keep the pair intact for the byte scanners and
// leave the region unopened.
#[test]
fn an_escaped_trigger_byte_is_not_the_pair() {
    let w = words(b"echo \\>(x)");
    assert_eq!(
        w[1].0,
        ShortCStr::from(c"\\>(x"),
        "the escape pair stays in the word text (POSIX #4.1)"
    );
    assert_eq!(w[2].0, ShortCStr::from(c")"), "the `)` is its own token");
}

// A `)` inside the body's own quotes belongs to the body: the quote pair the
// body carries is not the region's closer, so the region runs to the last `)`.
#[test]
fn quoted_close_paren_inside_the_body_stays_body() {
    let w = words(b"cat <(echo \"a) b\")");
    assert_eq!(w.len(), 2);
    assert_eq!(w[1].0, ShortCStr::from(c"<(echo \"a) b\")"));
    assert_eq!(w[1].1, vec![MaskBit::Unquoted; 14]);
}

// A nested region is body content, not a separate token — the whole nesting is
// one word, so no separator scanner can cut it (task #19).
#[test]
fn nested_regions_are_one_word() {
    let w = words(b"cat <(echo <(echo hi))");
    assert_eq!(w.len(), 2);
    assert_eq!(
        w[1].0,
        ShortCStr::from(c"<(echo <(echo hi))"),
        "the body is kept verbatim, inner region included"
    );
}

// The body keeps its separators verbatim: `;` inside the region is body data, so
// the tokenizer produces one token (the run scanners' region rule, task #19).
#[test]
fn separators_inside_the_body_stay_body() {
    let w = words(b"cat <(echo a; echo b)");
    assert_eq!(w.len(), 2);
    assert_eq!(w[1].0, ShortCStr::from(c"<(echo a; echo b)"));
}

// No matching `)` is the existing unexpected-EOF report: the region's opener has
// no closer, and the caret the report carries is the trigger byte — the `$(`
// reader's own report, and the same for both angle directions.
#[test]
fn unclosed_region_reports_unexpected_eof() {
    for (line, pos) in [
        (b"cat $(echo hi".as_slice(), 4),
        (b"cat <(echo hi".as_slice(), 4),
        (b"cat >(echo hi".as_slice(), 4),
    ] {
        assert_eq!(caret(line), pos, "{line:?}: the caret is the trigger byte");
    }
}

// The position a *completed* region advances is what the next report's caret is
// measured from: with a closed region in front, an unclosed one still reports its
// own trigger byte, in both spellings (task #19).
#[test]
fn the_caret_of_an_unclosed_region_follows_a_completed_one() {
    for (line, pos) in [
        (b"cat $(echo hi) $(x".as_slice(), 15),
        (b"cat <(echo hi) <(x".as_slice(), 15),
    ] {
        assert_eq!(caret(line), pos, "{line:?}");
    }
}
