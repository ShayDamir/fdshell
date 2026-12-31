#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use super::*;
use crate::mask::MaskBit;
use crate::mask::MaskBit::Quoted;
use crate::mask::MaskBit::QuotedResume;
use crate::mask::MaskBit::{QuotedStart, Unquoted};
use crate::parse::token::State;
use alloc::vec;
use alloc::vec::Vec;

type Bytes = core::iter::Peekable<core::iter::Copied<core::slice::Iter<'static, u8>>>;

/// The state and stream exactly as the token loop leaves them when it has just
/// consumed the byte at `open` (the region's first byte) inside double quotes.
fn at(line: &'static [u8], open: usize) -> (State, Bytes) {
    let mut st = State::new();
    let mut bytes: Bytes = line.iter().copied().peekable();
    for _ in 0..=open {
        bytes.next();
    }
    st.pos = open + 1;
    st.in_quotes = true;
    st.quote_start = Some(open);
    st.word_started = true;
    (st, bytes)
}

/// Every region reader pushes one mask bit per text byte and advances `pos` to
/// the exclusive end of the raw bytes it consumed (LESSONS: `pos` counts raw
/// bytes, `cur`/`mask` count token bytes).
#[test]
fn every_region_reader_keeps_pos_and_mask_aligned() {
    // x"$(" at 2, the region ends just past the `)` at 16.
    let (mut st, mut bytes) = at(b"x\"$(echo \"a b\")\"", 2);
    dollar_paren(&mut st, &mut bytes, b"x\"$(echo \"a b\")\"").unwrap();
    assert_aligned(&st, b"$(echo \"a b\")", 15);

    // `${ … }` with inner quotes: 4 quote bytes are dropped from the text.
    let (mut st, mut bytes) = at(b"x\"${u:-\"z w\"}\"", 2);
    brace(&mut st, &mut bytes, b"x\"${u:-\"z w\"}\"", None).unwrap();
    assert_aligned(&st, b"${u:-z w}", 13);

    // Backtick region: the same, with 2 quote bytes dropped.
    let (mut st, mut bytes) = at(b"x\"`printf \"q r\"`\"", 2);
    backtick(&mut st, &mut bytes, b"x\"`printf \"q r\"`\"", None).unwrap();
    assert_aligned(&st, b"`printf q r`", 16);
}

/// An unterminated `${ … }` stops before the unpaired quote and advances `pos`
/// only over the bytes it really consumed, so the loop re-reads the quote and
/// the outer word closes.
#[test]
fn unterminated_brace_region_stops_before_the_unpaired_quote() {
    let line = b"x\"${v#a\"";
    let (mut st, mut bytes) = at(line, 2);
    brace(&mut st, &mut bytes, line, None).unwrap();
    assert_aligned(&st, b"${v#a", 7);
    assert_eq!(
        bytes.next(),
        Some(b'"'),
        "the unpaired quote is left to the token loop"
    );
}

/// The body scan's empty pairs become the token's zero-byte spans, rebased
/// onto the word text (`$` and `{` push two bytes before the body): the
/// substitution layer then reads `"${u:?""}"` as a present empty word, not
/// the absent `${u:?}` (task #571, the rule of task #321). The tilde row's
/// span sits at the word's **end**, which is where the tilde gate reads it.
#[test]
fn an_empty_pair_in_a_brace_body_records_its_span_at_the_word_text_offset() {
    let line = b"\"${u:?\"\"}\"";
    let (mut st, mut bytes) = at(line, 1);
    brace(&mut st, &mut bytes, line, None).unwrap();
    assert_aligned(&st, b"${u:?}", 9);
    assert_eq!(st.spans, vec![5]);

    let line = b"\"${u:?''}\"";
    let (mut st, mut bytes) = at(line, 1);
    brace(&mut st, &mut bytes, line, None).unwrap();
    assert_aligned(&st, b"${u:?}", 9);
    assert_eq!(st.spans, vec![5]);

    let line = b"\"${u:?~\"\"}\"";
    let (mut st, mut bytes) = at(line, 1);
    brace(&mut st, &mut bytes, line, None).unwrap();
    assert_aligned(&st, b"${u:?~}", 10);
    assert_eq!(st.spans, vec![6]);

    // No pair: no span — the plain `${u:?}` keeps reading as the absent word.
    let line = b"\"${u:?}\"";
    let (mut st, mut bytes) = at(line, 1);
    brace(&mut st, &mut bytes, line, None).unwrap();
    assert_aligned(&st, b"${u:?}", 7);
    assert!(st.spans.is_empty());

    // Bytes ahead of the region move `base` with them: the span tracks the
    // word text, not the body.
    let line = b"x\"${u:?\"\"}\"";
    let (mut st, mut bytes) = at(line, 2);
    st.cur.push(c"x");
    st.mask.push(Quoted);
    brace(&mut st, &mut bytes, line, None).unwrap();
    assert_aligned(&st, b"x${u:?}", 10);
    assert_eq!(st.spans, vec![6]);
}

// An unterminated region with no open inner quote consumes the rest of the
// line, so the enclosing quote stays open and `State::finish` reports it.
#[test]
fn unterminated_region_without_an_inner_quote_consumes_the_tail() {
    let line = b"x\"${u:-y";
    let (mut st, mut bytes) = at(line, 2);
    brace(&mut st, &mut bytes, line, None).unwrap();
    assert_aligned(&st, b"${u:-y", 8);
    assert_eq!(bytes.next(), None);
    let line = b"x\"`a";
    let (mut st, mut bytes) = at(line, 2);
    backtick(&mut st, &mut bytes, line, None).unwrap();
    assert_aligned(&st, b"`a", 4);
}

// A region in a word that already accumulated bytes keeps the mask parallel to
// the whole word (the mask is what protects the expansion from IFS splitting).
#[test]
fn a_region_after_word_bytes_keeps_the_mask_parallel() {
    let line = b"x\"$(echo \"a b\")\"";
    let (mut st, mut bytes) = at(line, 2);
    st.cur.push(c"x");
    st.mask.push(MaskBit::Unquoted);
    st.start = 0;
    dollar_paren(&mut st, &mut bytes, line).unwrap();
    assert_eq!(st.cur.as_bytes().unwrap(), b"x$(echo \"a b\")");
    let mut mask = vec![Unquoted, QuotedStart];
    mask.extend(vec![Quoted; 12]);
    assert_eq!(st.mask, mask, "the mask is parallel to the whole word");
}

/// An enclosed body pushes segment-wise over its inner pairs (task #796):
/// the inner pair's first byte is a fresh `QuotedStart`, the enclosing run
/// after it resumes with `QuotedResume`, and a body ending in a pair puts
/// the closing `}` itself on the resume marker.
#[test]
fn an_enclosed_inner_pair_keeps_its_region_boundary() {
    let line = b"\"${v/a/X'&'Y}\"";
    let (mut st, mut bytes) = at(line, 1);
    brace(&mut st, &mut bytes, line, None).unwrap();
    assert_aligned(&st, b"${v/a/X&Y}", 13);
    // `${v/a/X` continues the enclosing region, `&` opens the inner one,
    // `Y` resumes the enclosing, `}` continues it.
    assert_eq!(
        st.mask,
        vec![
            QuotedStart,
            Quoted,
            Quoted,
            Quoted,
            Quoted,
            Quoted,
            Quoted,
            QuotedStart,
            QuotedResume,
            Quoted
        ],
        "the inner `'&'` boundary survives in the mask"
    );

    // The pair at the body's end: `&` starts the inner region and the
    // closing `}` resumes the enclosing one.
    let line = b"\"${v/a/'&'}\"";
    let (mut st, mut bytes) = at(line, 1);
    brace(&mut st, &mut bytes, line, None).unwrap();
    assert_aligned(&st, b"${v/a/&}", 11);
    assert_eq!(
        st.mask,
        vec![
            QuotedStart,
            Quoted,
            Quoted,
            Quoted,
            Quoted,
            Quoted,
            QuotedStart,
            QuotedResume
        ],
        "the closing brace resumes, it does not continue the inner region"
    );

    // An inner `"` pair around `$r`: the `$` is the region start, `r`
    // continues it, and `Y` resumes the enclosing region.
    let line = b"\"${v/a/X\"$r\"Y}\"";
    let (mut st, mut bytes) = at(line, 1);
    brace(&mut st, &mut bytes, line, None).unwrap();
    assert_aligned(&st, b"${v/a/X$rY}", 14);
    assert_eq!(
        st.mask,
        vec![
            QuotedStart,
            Quoted,
            Quoted,
            Quoted,
            Quoted,
            Quoted,
            Quoted,
            QuotedStart,
            Quoted,
            QuotedResume,
            Quoted
        ],
        "the inner `\"$r\"` boundary, with `Y` on the resume marker"
    );
    // Every bit still reads quoted on the word surface.
    assert!(st.mask.iter().copied().all(MaskBit::quoted));
}

// The mask bits are `true` for every region byte: the word's expansion must
// stay one word (`fully_quoted` reads exactly these bits).
#[test]
fn region_bytes_are_masked_as_quoted() {
    let line = b"\"${u:-\"z w\"}\"";
    let (mut st, mut bytes) = at(line, 1);
    brace(&mut st, &mut bytes, line, None).unwrap();
    let mask: Vec<MaskBit> = st.mask.clone();
    assert!(
        mask.iter().copied().all(MaskBit::quoted),
        "all {} bits",
        mask.len()
    );
    assert_eq!(mask.len(), 9);
}

/// An enclosed `$'…'` pair decodes at push time (task #878): the leading
/// `$` is dropped with its quote bytes, the first decoded byte opens a
/// fresh region, and the enclosing run after the pair resumes — so
/// `"${v/a/X$'&'Y}"` reads as `${v/a/X&Y}` with the `&` inhibited, exactly
/// as bash reads it, instead of the old verbatim `$&`.
#[test]
fn an_enclosed_ansi_c_pair_decodes_and_drops_its_dollar() {
    let line = b"\"${v/a/X$'&'Y}\"";
    let (mut st, mut bytes) = at(line, 1);
    brace(&mut st, &mut bytes, line, None).unwrap();
    assert_aligned(&st, b"${v/a/X&Y}", 14);
    assert_eq!(
        st.mask,
        vec![
            QuotedStart,
            Quoted,
            Quoted,
            Quoted,
            Quoted,
            Quoted,
            Quoted,
            QuotedStart,
            QuotedResume,
            Quoted,
        ],
        "the decoded `&` opens its own region, `Y` resumes, `}}` continues"
    );

    // At the body's end the closing `}}` resumes the enclosing region.
    let line = b"\"${v/a/$'&'}\"";
    let (mut st, mut bytes) = at(line, 1);
    brace(&mut st, &mut bytes, line, None).unwrap();
    assert_aligned(&st, b"${v/a/&}", 12);
    assert_eq!(
        st.mask,
        vec![
            QuotedStart,
            Quoted,
            Quoted,
            Quoted,
            Quoted,
            Quoted,
            QuotedStart,
            QuotedResume,
        ],
        "the `$` is dropped and the `}}` resumes"
    );

    // An empty `$''` pushes nothing (and drops the `$`); its span rebases
    // one back over the dropped `$`.
    let line = b"\"${v/a/$''}\"";
    let (mut st, mut bytes) = at(line, 1);
    brace(&mut st, &mut bytes, line, None).unwrap();
    assert_aligned(&st, b"${v/a/}", 11);
    assert_eq!(st.spans, vec![6], "the empty pair's span, rebased");
}

/// The decode table runs through an enclosed body exactly as on the
/// unquoted path (task #156, via task #878): escapes decode, a digit run
/// pending at the interval's end flushes, and an unknown pair stays
/// literal.
#[test]
fn an_enclosed_ansi_c_pair_decodes_its_escape_table() {
    let cases: &[(&[u8], &[u8])] = &[
        (b"\"${v/a/$'\\n'}\"", b"${v/a/\n}"),
        (b"\"${v/a/$'\\x41'}\"", b"${v/a/A}"),
        (b"\"${v/a/$'\\101'}\"", b"${v/a/A}"),
        (b"\"${v/a/$'\\x4'}\"", b"${v/a/\x04}"),
        (b"\"${v/a/$'\\x'}\"", b"${v/a/\\\\x}"),
        (b"\"${v/a/$'\\''}\"", b"${v/a/'}"),
        (b"\"${v/a/$'\\$'}\"", b"${v/a/\\\\\\$}"),
        (b"\"${v/a/$'\\q'}\"", b"${v/a/\\\\q}"),
        (b"\"${v/a/$'\\\\'}\"", b"${v/a/\\\\}"),
    ];
    for &(line, want) in cases {
        let (mut st, mut bytes) = at(line, 1);
        brace(&mut st, &mut bytes, line, None).unwrap();
        assert_eq!(st.cur.as_bytes().unwrap(), want, "line {:?}", line);
        assert_eq!(st.mask.len(), want.len(), "mask parallel: {:?}", line);
    }

    // An empty pair after a decoded interval rebases through the interval's
    // length change: raw span 6, one decoded byte for two raw bytes, so the
    // span lands on the `}}` at word offset 7.
    let line = b"\"${v/a/$'x'''}\"";
    let (mut st, mut bytes) = at(line, 1);
    brace(&mut st, &mut bytes, line, None).unwrap();
    assert_aligned(&st, b"${v/a/x}", 14);
    assert_eq!(st.spans, vec![7], "the empty pair's span, rebased");

    // An ANSI-C pair directly after a plain pair: the `$` sits at the
    // previous interval's end, so the enclosing run before it is empty.
    let line = b"\"${v/a/'x'$'y'Z}\"";
    let (mut st, mut bytes) = at(line, 1);
    brace(&mut st, &mut bytes, line, None).unwrap();
    assert_aligned(&st, b"${v/a/xyZ}", 16);

    // A decoded NUL is the span's `ShortCStr` error, exactly as on the
    // unquoted path (bash drops it silently; pinned divergence).
    let line = b"\"${v/a/$'\\0'}\"";
    let (mut st, mut bytes) = at(line, 1);
    assert!(brace(&mut st, &mut bytes, line, None).is_err());
}

fn assert_aligned(st: &State, text: &[u8], pos: usize) {
    assert_eq!(st.cur.as_bytes().unwrap(), text);
    assert_eq!(
        st.mask.len(),
        text.len(),
        "one mask bit per pushed byte: {:?}",
        st.mask
    );
    assert_eq!(st.pos, pos, "pos is the exclusive end of the raw bytes");
}
