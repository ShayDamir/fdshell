#![allow(clippy::unwrap_used)]

use super::{ArgKind, Flag, Spec};

static HELP: Flag = Flag::boolean(Some(b'h'), Some(b"--help"));

static OUT: Flag = Flag::takes(None, Some(b"--out"), ArgKind::Free, true, false);

static DEMO: Spec = Spec {
    name: b"demo",
    flags: &[HELP, OUT],
    positional: ArgKind::File,
    no_file: false,
};

#[test]
fn find_long_finds_a_long_spelling_and_misses_others() {
    assert_eq!(DEMO.find_long(b"--help").unwrap().short, Some(b'h'));
    assert!(DEMO.find_long(b"--out").unwrap().arg.is_some());
    assert!(DEMO.find_long(b"--missing").is_none());
}

#[test]
fn find_short_finds_a_short_spelling_and_misses_others() {
    assert_eq!(
        DEMO.find_short(b'h').unwrap().long,
        Some(b"--help".as_slice())
    );
    assert!(DEMO.find_short(b'o').is_none());
}

#[test]
fn boolean_and_takes_carry_their_fields() {
    let flag = Flag::boolean(None, Some(b"--shared"));
    assert!(flag.arg.is_none());
    assert!(!flag.single_use);
    assert!(!flag.no_file);
    let flag = Flag::takes(Some(b'o'), None, ArgKind::File, true, true);
    assert!(flag.single_use);
    assert_eq!(flag.arg.unwrap().kind, ArgKind::File);
    assert!(flag.arg.unwrap().required);
}
