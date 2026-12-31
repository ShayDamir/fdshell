use super::{at_word_start, at_word_start_signed};

use alloc::vec::Vec;

fn words<'a>(list: &'a [&'a [u8]]) -> Vec<&'a [u8]> {
    list.to_vec()
}

#[test]
fn first_word_help() {
    assert!(at_word_start(&words(&[b"--help"]), b"", b"", b""));
    assert!(at_word_start(&words(&[b"--help", b"x"]), b"", b"", b""));
}

#[test]
fn help_after_accepted_option_words() {
    assert!(at_word_start(&words(&[b"-p", b"--help"]), b"p", b"", b""));
    assert!(at_word_start(&words(&[b"-LP", b"--help"]), b"LP", b"", b""));
    // A value letter's separate-word value is consumed, then help opens.
    assert!(at_word_start(
        &words(&[b"-v", b"x", b"--help"]),
        b"v",
        b"v",
        b""
    ));
    // A glued value ends the word.
    assert!(at_word_start(&words(&[b"-vx", b"--help"]), b"v", b"v", b""));
}

#[test]
fn help_as_a_value_is_not_help() {
    assert!(!at_word_start(&words(&[b"-v", b"--help"]), b"v", b"v", b""));
    assert!(!at_word_start(&words(&[b"-p", b"--help"]), b"p", b"p", b""));
}

#[test]
fn help_after_operand_or_terminator_is_not_help() {
    assert!(!at_word_start(&words(&[b"x", b"--help"]), b"", b"", b""));
    assert!(!at_word_start(&words(&[b"--", b"--help"]), b"", b"", b""));
    assert!(!at_word_start(&words(&[b"-", b"--help"]), b"", b"", b""));
}

#[test]
fn unaccepted_letter_keeps_the_surface_rejection() {
    assert!(!at_word_start(&words(&[b"-x", b"--help"]), b"p", b"", b""));
    assert!(!at_word_start(&words(&[b"-p--help"]), b"p", b"", b""));
    assert!(!at_word_start(
        &words(&[b"--dirfd", b"--help"]),
        b"",
        b"",
        b""
    ));
}

#[test]
fn no_words_is_not_help() {
    assert!(!at_word_start(&[], b"", b"", b""));
}

#[test]
fn signed_words_walk_like_dash_words_for_set() {
    // `set +o` / `set +x` answer help like the `-` forms; `+o` keeps
    // the kept-value rule on the other sign (measured on bash 5.3.20).
    assert!(at_word_start_signed(
        &words(&[b"+o", b"--help"]),
        b"xo",
        b"o",
        b"o"
    ));
    assert!(at_word_start_signed(
        &words(&[b"+x", b"--help"]),
        b"xo",
        b"o",
        b"o"
    ));
    assert!(at_word_start_signed(
        &words(&[b"+o", b"foo", b"--help"]),
        b"xo",
        b"o",
        b"o"
    ));
    // Signs mix freely, and a glued value ends the word.
    assert!(at_word_start_signed(
        &words(&[b"-x", b"+o", b"--help"]),
        b"xo",
        b"o",
        b"o"
    ));
    assert!(at_word_start_signed(
        &words(&[b"+x", b"-o", b"foo", b"--help"]),
        b"xo",
        b"o",
        b"o"
    ));
    assert!(at_word_start_signed(
        &words(&[b"+ox", b"--help"]),
        b"xo",
        b"o",
        b"o"
    ));
    // A non-kept value letter still consumes a `--help` next word.
    assert!(!at_word_start_signed(
        &words(&[b"+v", b"--help"]),
        b"v",
        b"v",
        b""
    ));
    assert!(at_word_start_signed(
        &words(&[b"+v", b"x", b"--help"]),
        b"v",
        b"v",
        b""
    ));
    // Unaccepted letters, `++`, and a lone `+` keep the surface's answer.
    assert!(!at_word_start_signed(
        &words(&[b"+z", b"--help"]),
        b"xo",
        b"o",
        b"o"
    ));
    assert!(!at_word_start_signed(
        &words(&[b"++", b"--help"]),
        b"xo",
        b"o",
        b"o"
    ));
    assert!(!at_word_start_signed(
        &words(&[b"++o", b"--help"]),
        b"xo",
        b"o",
        b"o"
    ));
    assert!(!at_word_start_signed(
        &words(&[b"+", b"--help"]),
        b"xo",
        b"o",
        b"o"
    ));
    // The unsigned spelling does not accept `+` words at all.
    assert!(!at_word_start(&words(&[b"+x", b"--help"]), b"x", b"", b""));
}

#[test]
fn kept_value_letter_keeps_a_help_next_word() {
    // `set -o`: a normal name is the value, `--help` is help.
    assert!(at_word_start(
        &words(&[b"-o", b"foo", b"--help"]),
        b"o",
        b"o",
        b"o"
    ));
    assert!(at_word_start(&words(&[b"-o", b"--help"]), b"o", b"o", b"o"));
    assert!(!at_word_start(
        &words(&[b"-o", b"foo", b"bar"]),
        b"o",
        b"o",
        b"o"
    ));
}
