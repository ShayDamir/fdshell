// The two-stack buffer's own answers, pinned where the editor's golden rows
// cannot reach them: out-of-range byte ranges, the cursor landing of an
// empty take, and `move_to` at and past the ends.

use alloc::vec::Vec;

use crate::repl::line::keys::Key;

use super::Buffer;

fn buffer(text: &str) -> Buffer {
    let mut buffer = Buffer::new();
    for char in text.chars() {
        buffer.insert_key(Key::Char(char));
    }
    buffer
}

#[test]
fn bytes_from_answers_the_tail_and_the_ends() {
    let mut buffer = buffer("abcd");
    buffer.move_to(1);
    assert_eq!(buffer.bytes_from(0), b"abcd");
    assert_eq!(buffer.bytes_from(1), b"bcd");
    assert_eq!(buffer.bytes_from(3), b"d");
    assert_eq!(buffer.bytes_from(4), Vec::<u8>::new());
    assert_eq!(buffer.bytes_from(5), Vec::<u8>::new());
    let mut out = Vec::new();
    buffer.append_bytes_from(3, &mut out);
    assert_eq!(out, b"d");
    buffer.append_bytes_from(5, &mut out);
    assert_eq!(out, b"d");
}

#[test]
fn bytes_in_answers_regions_across_the_cursor_and_rejects_bad_ranges() {
    let mut buffer = buffer("abcd");
    buffer.move_to(1);
    assert_eq!(buffer.bytes_in(0, 4), b"abcd");
    assert_eq!(buffer.bytes_in(1, 3), b"bc");
    assert_eq!(buffer.bytes_in(2, 4), b"cd");
    assert_eq!(buffer.bytes_in(0, 2), b"ab");
    assert_eq!(buffer.bytes_in(2, 2), Vec::<u8>::new());
    assert_eq!(buffer.bytes_in(0, 0), Vec::<u8>::new());
    assert_eq!(buffer.bytes_in(2, 1), Vec::<u8>::new());
    assert_eq!(buffer.bytes_in(0, 5), Vec::<u8>::new());
    buffer.move_to(0);
    assert_eq!(buffer.bytes_in(3, 2), Vec::<u8>::new());
    assert_eq!(buffer.bytes_in(5, 5), Vec::<u8>::new());
}

#[test]
fn take_region_lands_the_cursor_and_rejects_bad_ranges() {
    let mut buffer = buffer("abcd");
    buffer.move_to(1);
    assert_eq!(buffer.take_region(1, 3), b"bc");
    assert_eq!(buffer.cursor(), 1);
    assert_eq!(buffer.bytes_out(), b"ad");
    buffer.move_to(2);
    assert_eq!(buffer.take_region(1, 1), Vec::<u8>::new());
    assert_eq!(buffer.cursor(), 1);
    buffer.move_to(2);
    assert_eq!(buffer.take_region(2, 1), Vec::<u8>::new());
    assert_eq!(buffer.cursor(), 2);
    assert_eq!(buffer.take_region(0, 3), Vec::<u8>::new());
    assert_eq!(buffer.cursor(), 2);
    assert_eq!(buffer.take_region(0, 2), b"ad");
    assert_eq!(buffer.cursor(), 0);
}

#[test]
fn move_to_walks_both_ways_stays_put_and_clamps() {
    let mut buffer = buffer("abcd");
    buffer.move_to(4);
    assert_eq!(buffer.cursor(), 4);
    buffer.move_to(0);
    assert_eq!(buffer.cursor(), 0);
    buffer.move_to(2);
    assert_eq!(buffer.cursor(), 2);
    buffer.move_to(2);
    assert_eq!(buffer.cursor(), 2);
    buffer.move_to(99);
    assert_eq!(buffer.cursor(), 4);
    buffer.move_to(0);
    assert_eq!(buffer.cursor(), 0);
}

#[test]
fn prefix_widths_answer_before_the_cursor_and_past_it() {
    let mut buffer = Buffer::new();
    buffer.insert_key(Key::Char('\u{65e5}'));
    buffer.insert_key(Key::Char('\u{301}'));
    buffer.insert_key(Key::Char('a'));
    assert_eq!(buffer.display_width(), 3);
    assert_eq!(buffer.width_before(0), 0);
    assert_eq!(buffer.width_before(1), 2);
    assert_eq!(buffer.width_before(2), 2);
    assert_eq!(buffer.width_before(3), 3);
    assert_eq!(buffer.width_before(99), 3);
    buffer.move_to(1);
    assert_eq!(buffer.width_before(2), 2);
    assert_eq!(buffer.width_before(3), 3);
}

#[test]
fn width_before_into_the_right_stack_uses_the_bottom_prefix() {
    let mut buffer = Buffer::new();
    buffer.insert_key(Key::Char('a'));
    buffer.insert_key(Key::Char('\u{65e5}'));
    buffer.insert_key(Key::Char('b'));
    buffer.move_to(1);
    assert_eq!(buffer.width_before(2), 3);
    assert_eq!(buffer.width_before(3), 4);
}

#[test]
fn width_before_at_the_cursor_and_line_end_boundaries() {
    // The cursor sits at 1, so `left` holds one unit and `right` three.
    let mut buffer = buffer("abcd");
    buffer.move_to(1);
    // `index == left.len()`: the left branch answers the last left unit's
    // width, not the right stack's bottom prefix.
    assert_eq!(buffer.width_before(1), 1);
    // `index == len`: every unit counts, and the below-prefix is empty.
    assert_eq!(buffer.width_before(4), 4);
}

#[test]
fn word_scan_primitives_answer_out_of_range_and_punctuation() {
    // The scan walks the two stacks; an index past the end answers itself,
    // a punctuation unit is its own word, and a word run walks both ways.
    let buffer = buffer("aa,bb");
    assert_eq!(buffer.run_start(99), 99);
    assert_eq!(buffer.run_start(2), 2);
    assert_eq!(buffer.run_start(4), 3);
    assert_eq!(buffer.run_start(1), 0);
    assert_eq!(buffer.skip_run(99), 99);
    assert_eq!(buffer.skip_run(2), 3);
    assert_eq!(buffer.skip_run(0), 2);
    assert_eq!(buffer.skip_run(3), 5);
}

#[test]
fn word_scan_primitives_answer_non_ascii_and_the_word_end() {
    // Non-ASCII codepoints are word units, and `word_end` on whitespace
    // answers the next word's start.
    let accented = buffer("\u{e9}\u{e9}");
    assert_eq!(accented.skip_run(0), 2);
    assert_eq!(accented.run_start(1), 0);
    let mut buffer = buffer("aa bb");
    buffer.move_to(2);
    assert_eq!(buffer.word_end(), 3);
    buffer.move_to(0);
    assert_eq!(buffer.word_end(), 2);
    buffer.move_to(5);
    assert_eq!(buffer.forward_word_start(), 5);
    assert_eq!(buffer.backward_word_start(), 3);
}

#[test]
fn first_changed_follows_edits_until_shown() {
    let mut buffer = buffer("a");
    assert_eq!(buffer.first_changed(0), 0);
    buffer.note_shown();
    assert_eq!(buffer.first_changed(1), 1);
    buffer.insert_key(Key::Char('b'));
    assert_eq!(buffer.first_changed(1), 1);
    buffer.note_shown();
    assert_eq!(buffer.first_changed(2), 2);
}
