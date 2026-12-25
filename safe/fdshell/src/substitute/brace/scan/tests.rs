//! One pin per clause of the scanner rule (the module doc states it). Each
//! row calls the scanner directly — the clause's mutants are killable only
//! from such a call (LESSONS: "A run scanner's quote/backtick/`$( )` arms are
//! killable only from a direct `depth_delta` pin") — and the `mask` argument
//! is aligned with the given bytes (the direct call has no `${` prefix, so
//! byte `i` of the text reads bit `i` of the mask, with `body_start` 0 — the
//! mask's own `QuotedStart` bits place the region starts).

#![allow(clippy::expect_used)]

use alloc::vec::Vec;

use super::*;

fn scan(text: &[u8], mask: &[MaskBit]) -> (Vec<u8>, bool) {
    scan_at(text, mask, 0)
}

fn scan_at(text: &[u8], mask: &[MaskBit], body_start: usize) -> (Vec<u8>, bool) {
    let mut peek = Counting::new(text.iter().copied());
    let (body, closed) = scan_body(&mut peek, mask, body_start).expect("no NUL in a word");
    (body.as_bytes().expect("no NUL in a word").to_vec(), closed)
}

const U: MaskBit = MaskBit::Unquoted;
const Q: MaskBit = MaskBit::Quoted;
const QS: MaskBit = MaskBit::QuotedStart;
const QR: MaskBit = MaskBit::QuotedResume;

#[test]
fn the_first_plain_close_ends_the_body() {
    assert_eq!(scan(b"v#a}", &[]), (b"v#a".to_vec(), true));
    // Nothing after the closer belongs to the body.
    assert_eq!(scan(b"v#a}b", &[]), (b"v#a".to_vec(), true));
}

#[test]
fn a_mask_quoted_close_is_data() {
    // Clause 1: the mask decides inside a quote region opened here (the
    // `QuotedStart` bit marks the region's first byte).
    assert_eq!(
        scan(b"v#a}b}", &[U, U, QS, Q, Q, U]),
        (b"v#a}b".to_vec(), true)
    );
    // The region covering the trailing closer keeps it data, so nothing closes.
    assert_eq!(
        scan(b"v#a}b}", &[U, U, QS, Q, Q, Q]),
        (b"v#a}b}".to_vec(), false)
    );
}

#[test]
fn an_escape_pair_is_skipped_whole() {
    // Clause 2: the `\}` pair is data, only the next `}` closes.
    assert_eq!(scan(b"a\\}}", &[]), (b"a\\}".to_vec(), true));
    // A pair at the end of the input leaves the region unclosed.
    assert_eq!(scan(b"a\\", &[]), (b"a\\".to_vec(), false));
}

#[test]
fn a_paren_span_swallows_the_closer() {
    // Clause 3: the `}` inside the `$( … )` span is data.
    assert_eq!(scan(b"v#$(a}b)c}", &[]), (b"v#$(a}b)c".to_vec(), true));
    // An arithmetic span is one paren depth deeper, so the `}` inside it is
    // data until the *second* `)` closes the span and the last `}` the body.
    assert_eq!(scan(b"v$((a}b)c)}", &[]), (b"v$((a}b)c)".to_vec(), true));
}

#[test]
fn a_backtick_span_is_skipped_whole() {
    // Clause 4: the `}` inside the backtick span is data.
    assert_eq!(scan(b"v#a`b}c`}", &[]), (b"v#a`b}c`".to_vec(), true));
    // The closing backtick is sought past escape pairs (the `closed_tick`
    // rule), so the span ends at the plain backtick after the pair.
    assert_eq!(scan(b"v#a`b\\`c`}", &[]), (b"v#a`b\\`c`".to_vec(), true));
}

#[test]
fn a_nested_brace_opens_a_level() {
    // Clause 5: the first `}` closes the nested `${ … }`, the second the body.
    assert_eq!(scan(b"v${a}b}", &[]), (b"v${a}b".to_vec(), true));
}

#[test]
fn a_plain_paren_opens_no_level() {
    // Control against a "count every brace" shortcut (the deliberate
    // difference from `brace_expand/gobbler.rs` and `region_scan/brace.rs`):
    // a plain `(` opens nothing, so the `}` closes the body.
    assert_eq!(scan(b"v#a(b}c}", &[]), (b"v#a(b".to_vec(), true));
}

#[test]
fn an_escape_pair_inside_a_paren_span_survives() {
    // Clause 3: the `\(` pair is consumed whole, so the `(` adds no level and
    // the first `)` closes the span; the body runs to the plain `}`. Without
    // the escape arm the `(` would count a level and nothing would close.
    assert_eq!(scan(b"v#$(a\\()}", &[]), (b"v#$(a\\()".to_vec(), true));
}

#[test]
fn a_plain_paren_inside_a_span_counts_a_level() {
    // Clause 3: an unquoted `(` inside a `$( … )` span is a level (what
    // `$(( … ))` leans on), so the single `)` leaves the span open, the `}`
    // inside it stays data, and the input ends unclosed. A depth that does
    // not move at the `(` would close the span at the `)` and let the `}`
    // close the body.
    assert_eq!(scan(b"v#$(a(b)c}", &[]), (b"v#$(a(b)c}".to_vec(), false));
}

#[test]
fn a_mask_quoted_backtick_inside_a_span_stays_data() {
    // Clause 4: the closing backtick sits inside a quote region opened here,
    // so it stays data and the `}` — unmasked — is read by the scanner
    // itself, which is the input's end: unclosed. A lookup reading a shifted
    // mask index would close the span at the backtick and let the `}` close
    // the body.
    assert_eq!(
        scan(b"a``b}", &[U, U, QS, U, U]),
        (b"a``b}".to_vec(), false)
    );
}

#[test]
fn a_plain_brace_opens_no_level() {
    // The `{` sibling of the control above.
    assert_eq!(scan(b"v#a{b}c}", &[]), (b"v#a{b".to_vec(), true));
}

#[test]
fn a_mask_quoted_paren_does_not_close_a_span() {
    // The span's paren depth counts unquoted bytes only: with the `)` masked
    // the span never closes and the input ends inside it; unmasked, the span
    // closes there and the trailing `}` ends the body.
    let text = b"v$(a)Xb}";
    assert_eq!(
        scan(text, &[U, U, U, U, QS, U, U, U]),
        (b"v$(a)Xb}".to_vec(), false)
    );
    assert_eq!(
        scan(text, &[U, U, U, U, U, U, U, U]),
        (b"v$(a)Xb".to_vec(), true)
    );
}

#[test]
fn quoting_from_an_enclosing_region_does_not_shield_the_scanner() {
    // Clause 1, the region-start half: a region opened before `body_start` is
    // the word's enclosing quote — bash expands inside it (the array_fields
    // pins), so the marked `}` closes and a marked escape pair is still
    // skipped whole.
    assert_eq!(
        scan_at(b"v#}b}", &[QS, Q, Q, Q, Q], 1),
        (b"v#".to_vec(), true)
    );
    assert_eq!(
        scan_at(b"a\\}b", &[QS, Q, Q, Q], 1),
        (b"a\\}b".to_vec(), false)
    );
    // The same bits under a region opened inside the braces are data: nothing
    // closes and the input runs out.
    assert_eq!(
        scan_at(b"v#}b}", &[QS, Q, Q, Q, Q], 0),
        (b"v#}b}".to_vec(), false)
    );
}

#[test]
fn a_resume_byte_reads_as_the_enclosing_region() {
    // Clause 1 after an inner pair closed (task #796): the `}` after the
    // resume marker is enclosing-region data for the scanner's own rule —
    // it closes, exactly as a `}` behind a region opened before `body_start`
    // does — while a `}` inside the inner region stays data.
    assert_eq!(
        scan_at(b"v#X}b}", &[U, U, QS, QR, Q], 0),
        (b"v#X".to_vec(), true),
        "the resume at 3 ends the inner region; the `}}` at 3 closes"
    );
    assert_eq!(
        scan_at(b"v#}b}", &[U, U, QS, Q, QR], 0),
        (b"v#}b".to_vec(), true),
        "the `}}` inside the inner region is data; the resume at 4 closes"
    );
}

#[test]
fn input_ending_inside_a_span_is_unclosed() {
    // An unclosed region reports the whole run with `false`, exactly as the
    // old first-`}` reader did, so the caller prints it verbatim.
    assert_eq!(scan(b"v#$(x", &[]), (b"v#$(x".to_vec(), false));
    assert_eq!(scan(b"v#a`b", &[]), (b"v#a`b".to_vec(), false));
    assert_eq!(scan(b"v${a", &[]), (b"v${a".to_vec(), false));
    assert_eq!(scan(b"", &[]), (b"".to_vec(), false));
}
