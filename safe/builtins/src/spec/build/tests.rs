#![allow(clippy::unwrap_used)]

use super::{boolean, dir, help, long_help, spec, takes_long};
use crate::spec::ArgKind;

#[test]
fn the_builders_carry_their_fields() {
    // The registry evaluates these only as constants; exercise them
    // at runtime so the builders themselves are covered.
    assert_eq!(help().short, Some(b'h'));
    assert_eq!(help().long, Some(b"--help".as_slice()));
    assert_eq!(long_help().short, None);
    assert!(dir().single_use);
    assert!(
        dir()
            .arg
            .is_some_and(|arg| arg.kind == ArgKind::Free && arg.required)
    );
    assert_eq!(
        takes_long(b"--x", ArgKind::Free).arg.unwrap().kind,
        ArgKind::Free
    );
    assert_eq!(boolean(Some(b'z'), None).short, Some(b'z'));
    let built = spec(b"demo", &[], ArgKind::File);
    assert_eq!(built.name, b"demo".as_slice());
    assert_eq!(built.positional, ArgKind::File);
    assert!(!built.no_file);
}
