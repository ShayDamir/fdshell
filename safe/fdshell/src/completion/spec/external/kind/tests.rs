#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;

use super::{KindRef, parse_kind, valid_name};

fn lists() -> Vec<Vec<&'static [u8]>> {
    Vec::new()
}

#[test]
fn free_and_file_parse() {
    let mut lists = lists();
    assert_eq!(parse_kind(b"free", &mut lists), Some(KindRef::Free));
    assert_eq!(parse_kind(b"file", &mut lists), Some(KindRef::File));
    assert!(lists.is_empty());
}

#[test]
fn values_parse_into_the_arena() {
    let mut lists = lists();
    assert_eq!(
        parse_kind(b"values:ONE,TWO", &mut lists),
        Some(KindRef::Values(0))
    );
    assert_eq!(
        lists.first().unwrap(),
        &alloc::vec![b"ONE".as_slice(), b"TWO"]
    );
    assert_eq!(
        parse_kind(b"values:Solo", &mut lists),
        Some(KindRef::Values(1))
    );
}

#[test]
fn malformed_kinds_are_rejected() {
    let mut lists = lists();
    for bad in [
        b"glob".as_slice(),
        b"values:",
        b"values:ONE,,TWO",
        b"values:ONE,",
        b"values:ON E",
        b"values:ON;E",
        b"values:ON|E",
        b"values:ON:E",
        b"values",
        b"FREE",
    ] {
        assert_eq!(parse_kind(bad, &mut lists), None, "{bad:?}");
    }
    assert!(lists.is_empty());
}

#[test]
fn command_names_validate() {
    assert!(valid_name(b"demo"));
    assert!(valid_name(b"a-b_c.d"));
    for bad in [
        b"".as_slice(),
        b"-demo",
        b"de mo",
        b"de=mo",
        b"de;mo",
        b"de|mo",
        b"de:mo",
        b"de\tmo",
    ] {
        assert!(!valid_name(bad), "{bad:?}");
    }
}
