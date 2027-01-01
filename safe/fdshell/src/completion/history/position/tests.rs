#![allow(clippy::unwrap_used)]

use super::{byte_offset, command, preceding};

#[test]
fn ascii_cursor_is_the_byte_offset() {
    assert_eq!(byte_offset(b"git st", 0), 0);
    assert_eq!(byte_offset(b"git st", 3), 3);
    assert_eq!(byte_offset(b"git st", 6), 6);
    assert_eq!(preceding(b"git st", 6), b"git ");
    assert_eq!(preceding(b"git st", 3), b"");
}

#[test]
fn cursor_zero_has_empty_preceding() {
    assert_eq!(preceding(b"git", 0), b"");
    assert_eq!(command(preceding(b"git", 0)), None);
}

#[test]
fn cursor_past_the_end_clamps_to_the_buffer_length() {
    assert_eq!(byte_offset(b"git", 99), 3);
    assert_eq!(preceding(b"git", 99), b"");
    assert_eq!(preceding(b"git ", 99), b"git ");
}

#[test]
fn a_multi_byte_unit_before_the_cursor_counts_as_one_unit() {
    // "é gi": é is two bytes but one unit, so unit 2 starts at byte 3
    // and unit 1 at byte 2; cursor 3 lands after "é g".
    assert_eq!(byte_offset("é gi".as_bytes(), 1), 2);
    assert_eq!(byte_offset("é gi".as_bytes(), 2), 3);
    assert_eq!(byte_offset("é gi".as_bytes(), 3), 4);
    assert_eq!(preceding("é gi".as_bytes(), 3), "é ".as_bytes());
    assert_eq!(preceding("é gi".as_bytes(), 2), "é ".as_bytes());
    assert_eq!(
        command(preceding("é gi".as_bytes(), 3)),
        Some("é".as_bytes())
    );
}

#[test]
fn empty_word_after_a_command_is_argument_position() {
    assert_eq!(preceding(b"git ", 4), b"git ");
    assert_eq!(command(preceding(b"git ", 4)), Some(&b"git"[..]));
    assert_eq!(preceding(b"git  ", 5), b"git  ");
    assert_eq!(command(preceding(b"git  ", 5)), Some(&b"git"[..]));
}

#[test]
fn leading_break_bytes_are_command_position() {
    assert_eq!(preceding(b"  gi", 4), b"  ");
    assert_eq!(command(preceding(b"  gi", 4)), None);
    assert_eq!(command(b"  "), None);
    assert_eq!(command(b""), None);
}

#[test]
fn command_is_the_first_run_after_leading_break_bytes() {
    assert_eq!(command(b"  git st"), Some(&b"git"[..]));
    assert_eq!(command(b"git;ls"), Some(&b"git"[..]));
    assert_eq!(command(b"git"), Some(&b"git"[..]));
}

#[test]
fn bytes_behind_the_cursor_do_not_affect_preceding() {
    assert_eq!(preceding(b"git status", 4), b"git ");
    assert_eq!(preceding(b"git status", 3), b"");
    assert_eq!(preceding(b"git status", 4), preceding(b"git ", 4));
}

#[test]
fn a_break_byte_ends_the_current_word_run() {
    assert_eq!(preceding(b"git;st", 6), b"git;");
    assert_eq!(preceding(b"git;st", 5), b"git;");
    assert_eq!(preceding(b"a;b", 3), b"a;");
}
