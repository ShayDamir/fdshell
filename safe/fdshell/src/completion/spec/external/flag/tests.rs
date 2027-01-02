#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;

use super::super::kind::KindRef;
use super::{FlagArgRef, RawFlag, parse_flag};

fn lists() -> Vec<Vec<&'static [u8]>> {
    Vec::new()
}

fn flag(text: &[u8]) -> RawFlag<'_> {
    parse_flag(text, &mut lists()).unwrap()
}

#[test]
fn boolean_spellings_parse() {
    assert_eq!(
        flag(b"-h|--help"),
        RawFlag {
            short: Some(b'h'),
            long: Some(b"--help"),
            arg: None,
            single_use: false,
            no_file: false,
        }
    );
    assert_eq!(flag(b"--help").short, None);
    assert_eq!(flag(b"-h").long, None);
}

#[test]
fn attributes_parse_in_any_order() {
    let mut lists = lists();
    let parsed = parse_flag(
        b"-o|--output;required;arg=values:ONE,TWO;single_use",
        &mut lists,
    )
    .unwrap();
    assert_eq!(parsed.short, Some(b'o'));
    assert_eq!(
        parsed.arg,
        Some(FlagArgRef {
            kind: KindRef::Values(0),
            required: true,
        })
    );
    assert!(parsed.single_use);
    assert!(!parsed.no_file);
    let parsed = parse_flag(b"--data;arg=file;no_file", &mut lists).unwrap();
    assert_eq!(
        parsed.arg,
        Some(FlagArgRef {
            kind: KindRef::File,
            required: false,
        })
    );
    assert!(parsed.no_file);
}

#[test]
fn malformed_spellings_are_rejected() {
    for bad in [
        b"-".as_slice(),
        b"--",
        b"-ab",
        b"-o|--output|--extra",
        b"-o|",
        b"|--output",
        b"--out put",
        b"-=x",
        b"--out=put",
    ] {
        assert_eq!(parse_flag(bad, &mut lists()), None, "{bad:?}");
    }
}

#[test]
fn bad_attributes_are_rejected() {
    for bad in [
        b"-o;required".as_slice(),
        b"-o;arg=file;required;required",
        b"-o;arg=file;arg=file",
        b"-o;single_use;single_use",
        b"-o;no_file;no_file",
        b"-o;bogus",
        b"-o;",
        b"-o;arg=glob",
    ] {
        assert_eq!(parse_flag(bad, &mut lists()), None, "{bad:?}");
    }
}
