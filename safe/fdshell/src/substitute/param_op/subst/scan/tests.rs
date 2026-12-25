#![allow(clippy::unwrap_used)]

//! Helper-level pins for the separator scan and the effective mask: each row
//! feeds the helper the text and mask the program hands it and asserts the
//! helper's **own** answer (the bash value is in the row comment; the
//! program-level rows live in `tests/pattern_subst.rs`). The mask is aligned
//! with the given bytes — byte `i` of the text reads bit `i + start` of the
//! mask, and `body_start` places the region rule of clause 1.

use alloc::vec;

use crate::mask::MaskBit;

use super::{effective, separator};

const U: MaskBit = MaskBit::Unquoted;
const Q: MaskBit = MaskBit::Quoted;
const QS: MaskBit = MaskBit::QuotedStart;
const QR: MaskBit = MaskBit::QuotedResume;

/// The separator at `body_start` 0 and `start` 0 — the plain shape.
fn sep(text: &[u8]) -> Option<usize> {
    separator(text, &[], 0, 0)
}

/// The first plain `/` is the separator, and a body with none has none
/// (bash: `${v/a}` deletes the match, `${v/ab}` has no replacement).
#[test]
fn the_first_plain_slash_is_the_separator() {
    assert_eq!(sep(b"a/b"), Some(1));
    assert_eq!(sep(b"aa/bb/cc"), Some(2));
    assert_eq!(sep(b"ab"), None);
    assert_eq!(sep(b""), None);
    // The separator at index 0 leaves an empty pattern (bash `${v///x}`).
    assert_eq!(sep(b"/x"), Some(0));
}

/// Clause 2: an unquoted escape pair is skipped whole, so the `/` behind it is
/// data and the next `/` is the separator (bash `v=a/b; ${v/a\/b/X}` → `X`).
#[test]
fn an_escape_pair_shields_a_slash() {
    assert_eq!(sep(b"a\\/b"), None);
    assert_eq!(sep(b"a\\/b/c"), Some(4));
    assert_eq!(sep(b"\\//"), Some(2));
}

/// Clause 1: a `/` inside a quote region that opened **inside the braces** is
/// data, so the scan finds no separator (bash `v=a/b; ${v/'a/b'/X}` → `X`).
#[test]
fn a_region_opened_here_shields_a_slash() {
    // The region opens at byte 1 and covers the `/`.
    assert_eq!(separator(b"ab/cd", &[U, QS, Q, U, U], 0, 0), None);
    // A region that closes before the `/` does not: the separator stands.
    assert_eq!(separator(b"ab/cd", &[QS, Q, U, U, U], 0, 0), Some(2));
}

/// Clause 1's other half, the load-bearing one: a region that opened **before**
/// the `${` must not shield the scan, or a fully quoted `"${v/a/X}"` would find
/// no separator and answer empty where bash answers `Xbc`. `body_start` is 1,
/// so the region starting at 0 is outside the braces.
#[test]
fn a_region_opened_before_the_braces_does_not_shield() {
    assert_eq!(separator(b"ab/cd", &[QS, Q, Q, U, U], 1, 0), Some(2));
    assert_eq!(separator(b"ab/cd", &[QS, Q, Q, Q, Q], 1, 0), Some(2));
}

/// The effective mask is the region-start rule as a mask — the two halves above
/// on the replacement side: a region opened inside the braces protects its
/// bytes (bash `${v/a/X'&'Y}` → `X&Ybc`), one opened before the braces reads
/// unquoted (bash `"${v/a/X&Y}"` → `XaYbc`). `from_quoted` collapses the
/// `QuotedStart` — the derived mask never claims a boundary.
#[test]
fn the_effective_mask_is_the_region_start_rule() {
    assert_eq!(effective(&[U, QS, Q, Q, U], 0), vec![U, Q, Q, Q, U]);
    assert_eq!(effective(&[QS, Q, Q, Q, Q], 1), vec![U, U, U, U, U]);
}

/// A resume byte after an inner pair (task #796) reads unquoted again, and so
/// do the `Quoted` bytes that follow it: the enclosing `"${v/a/X'&'&}"` reads
/// the inner `&` protected but the trailing one as the matched text (bash
/// `X&abc`).
#[test]
fn the_effective_mask_reads_a_resume_as_enclosing() {
    // `v/a/X& &` over `[Q, Q, Q, Q, Q, QS, QR, Q]` with the enclosing region
    // opened before `body_start` 1: the inner region shields only its byte.
    assert_eq!(
        effective(&[Q, Q, Q, Q, Q, QS, QR, Q], 1),
        vec![U, U, U, U, U, Q, U, U]
    );
    // The separator scan agrees: a `/` after a resume is the separator, not
    // inner-region data.
    assert_eq!(separator(b"a/b", &[QS, QR, Q], 0, 0), Some(1));
    // And a `/` inside the inner region is still data.
    assert_eq!(separator(b"a/b", &[QS, Q, QR], 0, 0), None);
}

/// Clauses 3–5: a `$(`…`)`, a backtick span and a nested `${`…`}` are skipped
/// whole, so a `/` inside one is data (bash `v=a/b; ${v/$(printf 'a/')/X}` →
/// `Xb`). The depth counter is what lets `$(( … ))` and a nested `${…}` close.
#[test]
fn a_span_swallows_the_slashes_inside_it() {
    assert_eq!(sep(b"$(a/b)/c"), Some(6));
    assert_eq!(sep(b"`a/b`/c"), Some(5));
    assert_eq!(sep(b"${a/b}/c"), Some(6));
    assert_eq!(sep(b"$((a/b))/c"), Some(8));
    assert_eq!(sep(b"${a/${b/c}/d}/e"), Some(13));
}

/// An unclosed span consumes the rest of the body, so no separator is found and
/// the whole body is the pattern (the word-level truncation guard owns the
/// fragment; this scan only reports where the separator would be).
#[test]
fn an_unclosed_span_leaves_no_separator() {
    assert_eq!(sep(b"$(a/b"), None);
    assert_eq!(sep(b"`a/b"), None);
    assert_eq!(sep(b"${a/b"), None);
}

/// A quoted byte inside a span is data to the span walker too, so a `)` behind
/// a quote region does not close the `$(` span early.
#[test]
fn a_quoted_closer_does_not_close_a_span() {
    let mask = [U, U, U, QS, Q, Q, Q, U, U, U, U];
    assert_eq!(separator(b"$(a\")/b\")/c", &mask, 0, 0), Some(9));
}

/// The span walker indexes the mask at `start + i`, so a quote region that
/// opens **and closes** inside the span still shields the bytes between: a
/// quoted `)` is not the closer, and the `/` behind it stays inside the `$(`
/// span (data), so there is no separator at all.
#[test]
fn a_closed_quote_region_inside_a_span_shields_its_own_bytes() {
    // bytes: $ ( a " ) " / ) x — the `"` at 3 opens, `)` at 4 is quoted data,
    // the `"` at 5 closes, the `/` at 6 is swallowed by the span, the `)` at 7
    // is the real closer. No separator.
    let mask = [U, U, U, QS, Q, U, U, U, U];
    assert_eq!(separator(b"$(a\")\"/)x", &mask, 0, 0), None);
}

/// The span walker skips an escape pair whole, at any position inside the span
/// (the separator loop's own escape arm is the `an_escape_pair_shields_a_slash`
/// rows above; these pin the span walker's). A backslash at the span's first
/// byte is skipped to the byte after the escaped one, so the escaped closer is
/// data and the next closer ends the span.
#[test]
fn an_escape_pair_inside_a_span_is_skipped_whole() {
    // A backslash at the span's first byte (index 1) skips the backtick behind
    // it, so the span runs to the next backtick and the `/` after it separates.
    assert_eq!(sep(b"`\\`X`/e"), Some(5));
    // A backslash deeper in (index 4) likewise skips its backtick; the real
    // closer is the next one and the `/` behind the span is the separator.
    assert_eq!(sep(b"`abc\\`d`/e"), Some(8));
}
