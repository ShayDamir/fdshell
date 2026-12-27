#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;

use crate::repl::prompt::segment::{Segment, SegmentKind, ValueEscape};

/// Build the record directly (kinds + bytes) and ask it for its width — one
/// row per rule, exact numbers. A row spelled `b"a<cp>b"` asserts `1 + w(cp) + 1`.
fn run(parts: &[(SegmentKind, &[u8])]) -> usize {
    let record: Vec<Segment> = parts
        .iter()
        .map(|&(kind, bytes)| Segment {
            kind,
            bytes: bytes.to_vec(),
        })
        .collect();
    super::display_width(&record)
}

fn vis(bytes: &[u8]) -> (SegmentKind, &[u8]) {
    (SegmentKind::Visible, bytes)
}

fn nonprint(bytes: &[u8]) -> (SegmentKind, &[u8]) {
    (SegmentKind::NonPrinting, bytes)
}

fn value(bytes: &[u8]) -> (SegmentKind, &[u8]) {
    (SegmentKind::Value(ValueEscape::Username), bytes)
}

#[test]
fn ascii_baseline() {
    // The default arm, and no early break: three bytes, three columns.
    assert_eq!(run(&[vis(b"abc")]), 3);
}

#[test]
fn a_raw_octal_high_byte_is_one_column() {
    // `\351`'s 0xE9 is a lone byte, not a sequence: the byte fallback counts
    // it. Measured against bash 5.3.9 on 2026-11-23 (cursor-column probe,
    // 3 columns at 3 columns): bash agrees — the C/POSIX-locale behaviour.
    assert_eq!(run(&[vis(b"a\xe9b")]), 3);
}

#[test]
fn a_valid_utf8_latin1_codepoint_is_one_column() {
    // The same Latin-1 letter arriving as the valid UTF-8 pair is one column
    // through the table's default arm. Measured: bash agrees.
    assert_eq!(run(&[vis(b"a\xc3\xa9b")]), 3);
}

#[test]
fn a_combining_mark_is_zero() {
    // Measured: bash answers 0 for a combining mark on this box's
    // en_US.UTF-8 (the glibc wcwidth answer) — the table matches.
    assert_eq!(run(&[vis(b"e\xcc\x80")]), 1);
}

#[test]
fn a_combining_mark_written_as_octal_bytes_is_zero() {
    // U+0301 as the octal decoders' bytes (`\314\201`): same codepoint, same
    // answer.
    assert_eq!(run(&[vis(b"e\xcc\x81")]), 1);
}

#[test]
fn a_codepoint_just_below_the_combining_table_is_one() {
    // Sk, N — the byte before the first combining block's first edge.
    assert_eq!(run(&[vis(b"a\xcb\xbfb")]), 3);
}

#[test]
fn the_first_combining_range_starts_exactly_at_its_edge() {
    // The pair the boundary mutants need, at both edges of the block.
    assert_eq!(run(&[vis(b"\xcb\xbf")]), 1);
    assert_eq!(run(&[vis(b"\xcc\x80")]), 0);
    assert_eq!(run(&[vis(b"\xcd\xaf")]), 0);
    assert_eq!(run(&[vis(b"\xce\xb0")]), 1);
}

#[test]
fn the_last_combining_range_edge_is_zero() {
    // The plan's last block plus the seams of the blocks before it: Unicode
    // 16.0.0 puts U+1B00–U+1B03 (Balinese) between the two blocks the plan's
    // seed spelled as one, so the row pins three blocks' edges.
    assert_eq!(run(&[vis(b"\xe1\xaa\xaf")]), 1);
    assert_eq!(run(&[vis(b"\xe1\xaa\xb0")]), 0);
    assert_eq!(run(&[vis(b"\xe1\xab\x8e")]), 0);
    assert_eq!(run(&[vis(b"\xe1\xab\x8f")]), 1);
    assert_eq!(run(&[vis(b"\xe1\xab\xbf")]), 1);
    assert_eq!(run(&[vis(b"\xe1\xac\x80")]), 0);
    assert_eq!(run(&[vis(b"\xe1\xac\x83")]), 0);
    assert_eq!(run(&[vis(b"\xe1\xac\x84")]), 1);
    assert_eq!(run(&[vis(b"\xe1\xb6\xbf")]), 1);
    assert_eq!(run(&[vis(b"\xe1\xb7\x80")]), 0);
    assert_eq!(run(&[vis(b"\xe1\xb7\x9f")]), 0);
    assert_eq!(run(&[vis(b"\xe1\xb8\x80")]), 1);
}

#[test]
fn the_ambiguous_combining_blocks_are_the_tables_decision() {
    // U+0300 and U+FE00/U+FE0F are EAW **A** with gc Mn, so only the Mn/Me
    // table can answer 0; hypothesis 0 — what wcwidth says on this box's
    // en_US.UTF-8 — measured against bash 2026-11-23: bash follows the data.
    // This row is what makes the combining table non-substitutable by a pure
    // EAW table.
    assert_eq!(run(&[vis(b"\xcc\x80")]), 0);
    assert_eq!(run(&[vis(b"\xef\xb7\xbf")]), 1);
    assert_eq!(run(&[vis(b"\xef\xb8\x80")]), 0);
    assert_eq!(run(&[vis(b"\xef\xb8\x8f")]), 0);
}

#[test]
fn the_two_tables_do_not_swap_their_answers() {
    // The adjacent seam: Mn 0 against W 2. If a future edit merges the tables,
    // this row moves.
    assert_eq!(run(&[vis(b"\xef\xb8\x8f")]), 0);
    assert_eq!(run(&[vis(b"\xef\xb8\x90")]), 2);
    assert_eq!(run(&[vis(b"\xef\xb8\x99")]), 2);
    assert_eq!(run(&[vis(b"\xef\xb8\x9a")]), 1);
}

#[test]
fn a_cjk_ideograph_is_two() {
    assert_eq!(run(&[vis(b"a\xe6\x97\xa5b")]), 4);
}

#[test]
fn a_fullwidth_form_is_two() {
    // Measured: bash answers 2 here (the W answer from the data files).
    assert_eq!(run(&[vis(b"a\xef\xbc\xa1b")]), 4);
}

#[test]
fn a_halfwidth_form_below_the_fullwidth_band_is_one() {
    // The F/H seam, and the band's lower edge.
    assert_eq!(run(&[vis(b"\xef\xbc\x80")]), 1);
    assert_eq!(run(&[vis(b"\xef\xbc\x81")]), 2);
    assert_eq!(run(&[vis(b"\xef\xbd\xa0")]), 2);
    assert_eq!(run(&[vis(b"\xef\xbd\xa1")]), 1);
}

#[test]
fn the_first_wide_range_is_pinned_from_below() {
    // The list's first block, both edges.
    assert_eq!(run(&[vis(b"\xe1\x83\xbf")]), 1);
    assert_eq!(run(&[vis(b"\xe1\x84\x80")]), 2);
    assert_eq!(run(&[vis(b"\xe1\x85\x9f")]), 2);
    assert_eq!(run(&[vis(b"\xe1\x85\xa0")]), 1);
}

#[test]
fn a_gap_between_two_wide_ranges_is_one() {
    // Pinned boundary rows are what keep the list minimal *and* killable: the
    // gap codepoints answer through the default arm, and each listed block's
    // edges are pinned beside them (the plan's seed lists the full Unicode
    // blocks; the implemented table keeps only ranges a row pins at an edge,
    // so the interior codepoints here answer through the default arm).
    assert_eq!(run(&[vis(b"\xe2\x84\x80")]), 1);
    assert_eq!(run(&[vis(b"\xe2\xb9\xbf")]), 1);
    assert_eq!(run(&[vis(b"\xe2\xba\x80")]), 2);
    assert_eq!(run(&[vis(b"\xe2\xba\x99")]), 2);
    assert_eq!(run(&[vis(b"\xe2\xba\x9a")]), 1);
    assert_eq!(run(&[vis(b"\xe2\xba\x9b")]), 2);
    assert_eq!(run(&[vis(b"\xe2\xbb\xb3")]), 2);
    assert_eq!(run(&[vis(b"\xe2\xbb\xb4")]), 1);
    assert_eq!(run(&[vis(b"\xe4\xb7\xbf")]), 1);
    assert_eq!(run(&[vis(b"\xe4\xb8\x80")]), 2);
    assert_eq!(run(&[vis(b"\xea\x92\x8c")]), 2);
    assert_eq!(run(&[vis(b"\xea\x92\x8d")]), 1);
    assert_eq!(run(&[vis(b"\xea\x92\x90")]), 2);
    assert_eq!(run(&[vis(b"\xea\x93\x86")]), 2);
    assert_eq!(run(&[vis(b"\xea\x93\x87")]), 1);
}

#[test]
fn an_sgr_sequence_is_zero() {
    // The rule's own arithmetic: a + b with the sequence answering 0. bash
    // counts the sequence's bytes here (the README divergence).
    assert_eq!(run(&[vis(b"a\x1b[31mb")]), 2);
}

#[test]
fn a_non_sgr_csi_is_zero() {
    // Starship #7435's shape.
    assert_eq!(run(&[vis(b"a\x1b[Kb")]), 2);
}

#[test]
fn a_csi_with_an_intermediate_is_zero() {
    // 0x28 is an intermediate, and `x` is a final byte: the terminator band,
    // not just `m`.
    assert_eq!(run(&[vis(b"a\x1b(xb")]), 2);
}

#[test]
fn a_csi_ending_on_a_non_m_final_byte_is_zero() {
    assert_eq!(run(&[vis(b"a\x1b[6nb")]), 2);
}

#[test]
fn an_esc_sequence_with_a_parameter_band_byte_is_zero() {
    // DEC private `?` = the 0x3F boundary. The second half crosses the band's
    // 0x30 edge: `0` is consumed as a band byte and `b` as the final byte, so
    // the sequence swallows the trailing b and only the a is left.
    assert_eq!(run(&[vis(b"a\x1b[?25lb")]), 2);
    assert_eq!(run(&[vis(b"a\x1b0b")]), 1);
}

#[test]
fn a_trailing_escape_byte_is_zero() {
    // The ESC byte alone at the end of input: 0 columns, nothing follows it.
    assert_eq!(run(&[vis(b"a\x1b")]), 1);
}

#[test]
fn an_incomplete_csi_cut_short_by_an_esc_is_measured_first() {
    // ESC starts a new sequence, so both sequences answer 0. Measured against
    // bash 2026-11-23: bash counts every byte (the starship #7435 defect
    // class) — README records it; this row pins fdshell's answer.
    assert_eq!(run(&[vis(b"a\x1b[3\x1b[1mb")]), 2);
}

#[test]
fn a_non_printing_run_contributes_zero() {
    // The record's kinds are what decide — D-620-1. The same bytes all visible
    // answer 4, so the NonPrinting run's two bytes are exactly the difference.
    assert_eq!(
        run(&[vis(b"a"), nonprint(b"BC"), vis(b"d")]),
        2,
        "kinds decide"
    );
    assert_eq!(
        run(&[vis(b"a"), vis(b"BC"), vis(b"d")]),
        4,
        "the same bytes all visible"
    );
}

#[test]
fn an_invalid_utf8_byte_is_one_column() {
    // Measured: bash counts it as one column (C-locale behaviour).
    assert_eq!(run(&[vis(b"a\x80b")]), 3);
}

#[test]
fn a_truncated_multibyte_is_one_column_per_byte() {
    // The documented byte-fallback rule: E6 wants two continuations, gets one
    // and a plain byte, so the two broken bytes each count their own column.
    // Measured: bash agrees.
    assert_eq!(run(&[vis(b"a\xe6\x95b")]), 4);
}

#[test]
fn a_decoded_nul_in_a_visible_run_is_one() {
    // The record can carry a NUL (the #623 pty row pins the drawn byte); bash's
    // prompt writer drops it, so this column is fdshell's own answer.
    assert_eq!(run(&[vis(b"a\0b")]), 3);
}

#[test]
fn command_substitution_output_counts() {
    // A `$( … )` in `PS1` has run by the time the renderer returns the record,
    // so its captured bytes are record bytes and count. What a hook **prints**
    // never enters the record, so it is never counted — the golden row in
    // `tests/repl.rs` is that pin.
    assert_eq!(run(&[vis(b"a"), vis(b"d"), vis(b"b")]), 3);
}

#[test]
fn a_value_run_counts_its_final_bytes() {
    // D-620-1: the rendered record's Value runs hold the provider's answer —
    // data, and data counts like any other visible byte. The second half keeps
    // the escape rule honest inside a Value run too: `m` + the sequence
    // `ESC [ 3 1 m` (0 columns) + the plain-text `e` that follows it.
    assert_eq!(run(&[value(b"me")]), 2);
    assert_eq!(run(&[value(b"m\x1b[31me")]), 2);
}

#[test]
fn a_supplementary_codepoint_counts_as_one() {
    // A well-formed four-byte sequence with no table range answers through
    // the default arm. bash measures 2 here (the data files call it W) — the
    // README divergence; the full UAX#29 clustering stays the epic's.
    assert_eq!(run(&[vis(b"a\xf0\x9f\x98\x80b")]), 3);
}

/// The escape scan's bands are exact: the introducer band's edges (`@`, `_`),
/// the parameter band's edges (space, and `@` just past it), and the final
/// band's edges (`@` and `~`, with DEL just past it). The rows probe the
/// helper itself, so a band mutant that only moves one edge shows here.
#[test]
fn escape_len_consumes_the_bands_at_their_exact_edges() {
    assert_eq!(super::escape_len(b"\x1b@3m", 0), 4);
    assert_eq!(super::escape_len(b"\x1b_3m", 0), 4);
    assert_eq!(super::escape_len(b"\x1b`3m", 0), 2);
    assert_eq!(super::escape_len(b"\x1b\x013m", 0), 1);
    assert_eq!(super::escape_len(b"\x1b[ m", 0), 4);
    assert_eq!(super::escape_len(b"\x1b[\x1fm", 0), 2);
    assert_eq!(super::escape_len(b"\x1b[@m", 0), 3);
    assert_eq!(super::escape_len(b"\x1b[3~", 0), 4);
    assert_eq!(super::escape_len(b"\x1b[3\x7f", 0), 3);
    assert_eq!(run(&[vis(b"a\x1b@3mb")]), 2);
    assert_eq!(run(&[vis(b"a\x1b[3~b")]), 2);
}

/// A lead or a tail that fails the UTF-8 shape answers `None` (the walk
/// counts the bytes alone), including a sequence truncated at the input's
/// end and a tail just outside the continuation band.
#[test]
fn codepoint_answers_none_outside_the_utf8_shape() {
    assert_eq!(super::codepoint(b"", 0), None);
    assert_eq!(super::codepoint(b"a", 1), None);
    assert_eq!(super::codepoint(b"\xe6", 0), None);
    assert_eq!(super::codepoint(b"\xc3\x7f", 0), None);
    assert_eq!(super::codepoint(b"\xc3\xc0", 0), None);
    assert_eq!(super::codepoint(b"\xc3\xa9", 0), Some((2, 1)));
}

#[test]
fn the_ascii_lead_has_its_own_decode_answer() {
    // Rule 2's probe of the helper, not of the consumer: `ascii_baseline` pins
    // the width the walk reports (one column), and that number is shared with
    // the byte fallback — which is why an old registry entry called the arm
    // equivalent. The helper's own answer for an ASCII lead is the pair
    // `(1 step, 1 column)`; deleting the arm answers `None`, and the band's top
    // edge `0x7F` is the same shape.
    assert_eq!(super::codepoint(b"A", 0), Some((1, 1)));
    assert_eq!(super::codepoint(b"\x7f", 0), Some((1, 1)));
}
