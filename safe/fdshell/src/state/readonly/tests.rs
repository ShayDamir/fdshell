#![allow(clippy::unwrap_used)]

use super::*;
use crate::state::ShellState;
use sys::ImportedStr;

fn s(b: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(b.to_vec()).unwrap()
}

fn bytes(string: &ShortCStr) -> Vec<u8> {
    string.as_bytes().unwrap().to_vec()
}

/// The attribute is a property of the name, and the answer is the same for a
/// marked name whether or not a frame is open — nothing here consults `frames`.
#[test]
fn the_marked_name_is_readonly_and_an_unmarked_one_is_not() {
    let mut state = ShellState::new();
    assert!(!state.is_readonly(&s(b"x")));
    state.mark_readonly(&s(b"x"));
    assert!(state.is_readonly(&s(b"x")));
    assert!(!state.is_readonly(&s(b"y")));
}

/// The three shapes, byte-exact: the bare form every unlabelled write door
/// prints, `local`/`declare`/`typeset`'s labelled one, and `unset`'s own tail.
/// `$0` is the seed's `fdshell`; the `line N:` field is dropped (the house rule).
#[test]
fn the_three_shapes_are_bashs_lines_without_the_line_field() {
    let state = ShellState::new();
    let name = s(b"x");
    assert_eq!(
        bytes(&line(&state, &[], &name, &readonly())),
        b"fdshell: x: readonly variable\n"
    );
    assert_eq!(
        bytes(&line(&state, &[s(b"local")], &name, &readonly())),
        b"fdshell: local: x: readonly variable\n"
    );
    assert_eq!(
        bytes(&line(&state, &[s(b"unset")], &name, &cannot_unset())),
        b"fdshell: unset: x: cannot unset: readonly variable\n"
    );
}

/// `$0` is the program name **as given**, so a shell run under another `$0`
/// reports that name — the same rule `ident::diagnostic` follows.
#[test]
fn the_line_names_the_program_as_given() {
    let mut state = ShellState::new();
    state.set_program_name(ImportedStr::shell(s(b"sh")));
    assert_eq!(
        bytes(&line(&state, &[], &s(b"q"), &readonly())),
        b"sh: q: readonly variable\n"
    );
}
