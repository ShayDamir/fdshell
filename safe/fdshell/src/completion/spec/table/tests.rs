#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;

use super::super::kind::{ArgKind, Spec};
use super::lookup;

#[test]
fn every_seeded_command_is_found_by_name() {
    for name in [
        b"ls".as_slice(),
        b"readlink",
        b"statx",
        b"mkdirat",
        b"openat2",
        b"memfd",
        b"flock",
        b"command",
        b"type",
        b"echo",
        b"pwd",
        b"true",
        b"false",
    ] {
        let spec = lookup(name).unwrap();
        assert_eq!(spec.name, name);
    }
}

#[test]
fn an_unseeded_builtin_and_a_path_qualified_name_miss() {
    assert!(lookup(b"help").is_none());
    assert!(lookup(b"/bin/ls").is_none());
    assert!(lookup(b"./ls").is_none());
    assert!(lookup(b"").is_none());
}

fn flag<'a>(spec: &'a Spec<'a>, long: &[u8]) -> &'a super::super::kind::Flag<'a> {
    spec.find_long(long).unwrap()
}

#[test]
fn the_dir_flag_is_single_use_where_the_parser_rejects_a_second() {
    for name in [b"ls".as_slice(), b"readlink", b"statx"] {
        let dir = flag(lookup(name).unwrap(), b"--dir");
        assert!(dir.single_use);
        assert!(matches!(dir.arg.map(|arg| arg.kind), Some(ArgKind::Free)));
        assert!(dir.arg.unwrap().required);
    }
}

#[test]
fn overwrite_and_accumulate_flags_are_not_single_use() {
    assert!(!flag(lookup(b"mkdirat").unwrap(), b"--dirfd").single_use);
    assert!(!flag(lookup(b"openat2").unwrap(), b"--flags").single_use);
    assert!(!flag(lookup(b"openat2").unwrap(), b"--dirfd").single_use);
}

fn values<'a>(spec: &'a Spec<'a>, long: &[u8]) -> Vec<&'a [u8]> {
    match flag(spec, long).arg.unwrap().kind {
        ArgKind::Values(found) => found.to_vec(),
        _ => panic!("{long:?} is not a Values flag"),
    }
}

#[test]
fn enumerated_lists_hold_the_parsers_accepted_names() {
    assert!(
        values(lookup(b"mkdirat").unwrap(), b"--resolve").contains(&b"RESOLVE_BENEATH".as_slice())
    );
    assert!(values(lookup(b"openat2").unwrap(), b"--flags").contains(&b"O_CREAT".as_slice()));
    assert!(values(lookup(b"memfd").unwrap(), b"--seal").contains(&b"GROW".as_slice()));
}

#[test]
fn positional_kinds_and_boolean_flags_match_the_parsers() {
    assert_eq!(lookup(b"ls").unwrap().positional, ArgKind::File);
    assert_eq!(lookup(b"memfd").unwrap().positional, ArgKind::Free);
    assert_eq!(lookup(b"echo").unwrap().positional, ArgKind::Free);
    assert!(flag(lookup(b"openat2").unwrap(), b"--path").arg.is_none());
    assert!(flag(lookup(b"statx").unwrap(), b"--nofollow").arg.is_none());
}

#[test]
fn the_builders_carry_their_fields() {
    // The seed table evaluates these only as constants; exercise them
    // at runtime so the builders themselves are covered.
    assert_eq!(super::help().short, Some(b'h'));
    assert_eq!(super::help().long, Some(b"--help".as_slice()));
    assert_eq!(super::long_help().short, None);
    assert!(super::dir().single_use);
    assert!(
        super::dir()
            .arg
            .is_some_and(|arg| arg.kind == ArgKind::Free && arg.required)
    );
    assert_eq!(
        super::takes_long(b"--x", ArgKind::Free).arg.unwrap().kind,
        ArgKind::Free
    );
    assert_eq!(super::boolean(Some(b'z'), None).short, Some(b'z'));
    let built = super::spec(b"demo", &[], ArgKind::File);
    assert_eq!(built.name, b"demo".as_slice());
    assert_eq!(built.positional, ArgKind::File);
    assert!(!built.no_file);
}

#[test]
fn no_seeded_spec_suppresses_file_completion() {
    for name in [b"ls".as_slice(), b"statx", b"mkdirat", b"openat2", b"memfd"] {
        let spec = lookup(name).unwrap();
        assert!(!spec.no_file);
        for flag in spec.flags {
            assert!(!flag.no_file, "{name:?} {:?}", flag.long);
        }
    }
}
