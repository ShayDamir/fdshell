#![allow(clippy::unwrap_used)]

use super::*;
use crate::state::ShellState;
use alloc::vec;
use sys::ShortCStr;

fn s(b: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(b.to_vec()).unwrap()
}

/// The three names resolve to their own surface, and a fourth does not.
#[test]
fn the_command_word_picks_its_surface() {
    assert_eq!(specs::of(b"declare").map(|s| s.name), Some("declare"));
    assert_eq!(specs::of(b"readonly").map(|s| s.name), Some("readonly"));
    assert_eq!(specs::of(b"typeset").map(|s| s.name), Some("typeset"));
    assert!(specs::of(b"export").is_none());
}

/// `readonly` marks every operand (its optstring has no `r`) and is the one name
/// whose violation line carries no label; the other two are labelled.
#[test]
fn readonly_marks_and_reports_bare_and_the_others_do_not() {
    assert!(specs::of(b"readonly").unwrap().marks_readonly);
    assert!(specs::of(b"readonly").unwrap().bare_violation);
    assert!(!specs::of(b"declare").unwrap().marks_readonly);
    assert!(!specs::of(b"declare").unwrap().bare_violation);
    assert!(!specs::of(b"typeset").unwrap().bare_violation);
}

/// `-p` selects the prefixed form, and so does **any** attribute letter (bash's
/// `declare -a`/`-x`/`-r` all list `declare <attrs> NAME=value`); `readonly` is
/// prefixed whatever it is given and forces the readonly filter.
#[test]
fn the_mode_carries_the_prefix_and_the_filters() {
    let plain = list::Mode::of(specs::of(b"declare").unwrap(), &[]);
    assert!(!plain.prefixed && !plain.arrays && !plain.exports && !plain.readonly);
    let display = list::Mode::of(specs::of(b"declare").unwrap(), b"p");
    assert!(display.prefixed && !display.arrays && !display.exports && !display.readonly);
    for letter in [b'a', b'r', b'x'] {
        let mode = list::Mode::of(specs::of(b"declare").unwrap(), &[letter]);
        assert!(mode.prefixed, "-{letter} displays the prefixed form");
    }
    let all = list::Mode::of(specs::of(b"declare").unwrap(), b"axr");
    assert!(all.arrays && all.exports && all.readonly);
    let readonly = list::Mode::of(specs::of(b"readonly").unwrap(), &[]);
    assert!(readonly.prefixed && readonly.readonly);
}

/// The letters filter the name set: `-a` the arrays, `-x` the exports, `-r` the
/// readonly names, and no letter keeps nothing.
#[test]
fn the_letters_filter_the_listed_names() {
    let mut state = ShellState::new();
    state
        .strings
        .insert(s(b"x"), sys::ImportedStr::shell(s(b"1")));
    state.str_arrays.insert(s(b"a"), Default::default());
    state
        .exports
        .insert(s(b"e"), Some(sys::ImportedStr::shell(s(b"1"))));
    state.readonly.insert(s(b"r"), ());
    let all = list::Mode::of(specs::of(b"declare").unwrap(), &[]);
    for name in [b"x", b"a", b"e", b"r"] {
        assert!(
            list::keeps(&state, &all, &s(name)),
            "{name:?} is listed with no letter"
        );
    }
    let arrays = list::Mode::of(specs::of(b"declare").unwrap(), b"a");
    assert!(list::keeps(&state, &arrays, &s(b"a")));
    assert!(!list::keeps(&state, &arrays, &s(b"x")));
    let exports = list::Mode::of(specs::of(b"declare").unwrap(), b"x");
    assert!(list::keeps(&state, &exports, &s(b"e")));
    assert!(!list::keeps(&state, &exports, &s(b"a")));
    let readonly = list::Mode::of(specs::of(b"declare").unwrap(), b"r");
    assert!(list::keeps(&state, &readonly, &s(b"r")));
    assert!(!list::keeps(&state, &readonly, &s(b"x")));
}

/// The attribute letters come in bash's alphabetical order, and a name carrying
/// none renders `--` — which is the prefixed form's "no attribute" spelling.
#[test]
fn the_attributes_render_in_bashs_order() {
    let mut state = ShellState::new();
    state.str_arrays.insert(s(b"a"), Default::default());
    state.readonly.insert(s(b"r"), ());
    state
        .exports
        .insert(s(b"x"), Some(sys::ImportedStr::shell(s(b"1"))));
    state
        .strings
        .insert(s(b"p"), sys::ImportedStr::shell(s(b"1")));
    assert_eq!(display::attributes(&state, &s(b"a")), vec![b'a']);
    assert_eq!(display::attributes(&state, &s(b"x")), vec![b'x']);
    assert_eq!(display::attributes(&state, &s(b"p")), Vec::new());
    assert_eq!(display::attributes(&state, &s(b"both")), Vec::new());
}

/// `known` is the four stores: a name none of them holds is the caller's
/// `not found` report, and a name only the readonly set knows renders as its
/// attributes and no value.
#[test]
fn a_name_only_the_readonly_set_knows_is_known() {
    let mut state = ShellState::new();
    let name = s(b"a");
    assert!(!display::known(&state, &name));
    state.readonly.insert(name.clone(), ());
    assert!(display::known(&state, &name));
    let mode = list::Mode::of(specs::of(b"declare").unwrap(), b"p");
    assert_eq!(
        display::line(&state, &mode, &name).map(|l| l.as_bytes().unwrap().to_vec()),
        Some(b"declare -r a".to_vec())
    );
}
