#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use alloc::vec;

// `cat <<EOF\nbody\nEOF\necho x`: the body span is `body\n` (10..15) and
// the delimiter line is `EOF` (15..18).
const LINE: &[u8] = b"cat <<EOF\nbody\nEOF\necho x";

#[test]
fn build_is_none_for_a_plain_statement() {
    assert!(HeredocMask::build(b"echo hi").is_none());
    assert!(HeredocMask::build(b"cat <<<hi\necho x").is_none());
}

#[test]
fn build_records_the_body_region_and_the_delimiter_span() {
    let mask = HeredocMask::build(LINE).unwrap();
    assert_eq!(mask.regions, vec![(10, 15)]);
    assert_eq!(mask.terminators, vec![(15, 18)]);
}

// A missing delimiter line claims the rest of the stream, so the
// terminator span is empty and must be filtered out of `terminators`
// (an empty span would still be harmless to `byte`, but the filter's
// contract is pinned here).
#[test]
fn build_drops_the_empty_terminator_span_of_a_missing_delimiter() {
    let line = b"cat <<T; echo hi\nb\nNOPE";
    let mask = HeredocMask::build(line).unwrap();
    assert_eq!(mask.regions, vec![(17, 23)]);
    assert!(mask.terminators.is_empty());
}

#[test]
fn byte_masks_every_body_byte_and_keeps_command_and_delimiter_words() {
    let mask = HeredocMask::build(LINE).unwrap();
    assert_eq!(mask.byte(LINE, 0), Some(b'c'));
    assert_eq!(mask.byte(LINE, 10), Some(b' '));
    assert_eq!(mask.byte(LINE, 14), Some(b' '));
    // The region ends at the delimiter start: the first delimiter
    // byte is a word byte and survives.
    assert_eq!(mask.byte(LINE, 15), Some(b'E'));
    assert_eq!(mask.byte(LINE, 17), Some(b'F'));
    assert_eq!(mask.byte(LINE, 18), Some(b'\n'));
    assert_eq!(mask.byte(LINE, 19), Some(b'e'));
}

#[test]
fn byte_is_none_past_the_end() {
    let mask = HeredocMask::build(LINE).unwrap();
    assert_eq!(mask.byte(LINE, LINE.len()), None);
    assert_eq!(mask.byte(LINE, LINE.len() + 9), None);
}

// The `<<-` form indents the delimiter line with a tab: the tab is a
// structural byte inside the terminator span, so it is masked while
// the delimiter word behind it is kept.
#[test]
fn byte_masks_structural_bytes_inside_a_tab_indented_delimiter() {
    let line = b"cat <<-EOF\n\tbody\n\tEOF\necho x";
    let mask = HeredocMask::build(line).unwrap();
    assert_eq!(mask.terminators, vec![(17, 21)]);
    assert_eq!(mask.byte(line, 17), Some(b' '));
    assert_eq!(mask.byte(line, 18), Some(b'E'));
}

#[test]
fn next_masked_finds_the_first_body_byte() {
    let mask = HeredocMask::build(LINE).unwrap();
    assert_eq!(mask.next_masked(LINE, 0), Some(10));
    assert_eq!(mask.next_masked(LINE, 10), Some(10));
    assert_eq!(mask.next_masked(LINE, 11), Some(11));
}

#[test]
fn next_masked_skips_unmasked_delimiter_words_and_stops_at_the_end() {
    let mask = HeredocMask::build(LINE).unwrap();
    assert_eq!(mask.next_masked(LINE, 15), None);
    assert_eq!(mask.next_masked(LINE, LINE.len()), None);
    assert_eq!(mask.next_masked(LINE, LINE.len() + 3), None);
}

#[test]
fn next_masked_finds_a_masked_tab_in_a_delimiter_span() {
    let line = b"cat <<-EOF\n\tbody\n\tEOF\necho x";
    let mask = HeredocMask::build(line).unwrap();
    assert_eq!(mask.next_masked(line, 17), Some(17));
    assert_eq!(mask.next_masked(line, 18), None);
}

#[test]
fn masked_suffix_blanks_the_body_and_keeps_the_rest() {
    let mask = HeredocMask::build(LINE).unwrap();
    assert_eq!(
        mask.masked_suffix(LINE, 0),
        b"cat <<EOF\n     EOF\necho x".to_vec()
    );
    assert_eq!(mask.masked_suffix(LINE, 12), b"   EOF\necho x".to_vec());
    assert_eq!(mask.masked_suffix(LINE, 15), b"EOF\necho x".to_vec());
}

#[test]
fn masked_suffix_past_the_end_is_empty() {
    let mask = HeredocMask::build(LINE).unwrap();
    assert!(mask.masked_suffix(LINE, LINE.len()).is_empty());
    assert!(mask.masked_suffix(LINE, LINE.len() + 5).is_empty());
}
