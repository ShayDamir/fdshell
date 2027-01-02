#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use alloc::vec::Vec;

use crate::spec::{ArgKind, Spec};
use crate::specs::{Entry, REGISTRY, lookup};

fn spec_for(name: &[u8]) -> Spec<'static> {
    lookup(name).unwrap().spec().unwrap()
}

fn flag<'a>(spec: &'a Spec<'a>, long: &[u8]) -> &'a crate::spec::Flag<'a> {
    spec.find_long(long).unwrap()
}

#[test]
fn every_registered_name_is_found_by_name() {
    for name in [
        b"ls".as_slice(),
        b"readlink",
        b"statx",
        b"mkdirat",
        b"mkfifoat",
        b"openat2",
        b"memfd",
        b"linkat",
        b"renameat2",
        b"symlinkat",
        b"unlinkat",
        b"utimensat",
        b"fchmod",
        b"pipe",
        b"timerfd",
        b"eventfd",
        b"splice",
        b"flock",
        b"command",
        b"type",
        b"echo",
        b"pwd",
        b"true",
        b"false",
    ] {
        assert_eq!(lookup(name).unwrap().name(), name);
    }
    assert!(matches!(lookup(b"help"), Some(Entry::NoSpec(b"help"))));
    assert!(matches!(
        lookup(b"exec_fd"),
        Some(Entry::NoSpec(b"exec_fd"))
    ));
    assert!(lookup(b"nosuchcmd").is_none());
    assert!(lookup(b"/bin/ls").is_none());
    assert!(lookup(b"").is_none());
}

#[test]
fn registry_keys_are_unique_and_non_empty() {
    assert!(!REGISTRY.is_empty());
    for entry in REGISTRY {
        assert!(!entry.name().is_empty());
        assert_eq!(
            REGISTRY
                .iter()
                .filter(|other| other.name() == entry.name())
                .count(),
            1,
            "duplicate key {:?}",
            entry.name()
        );
    }
}

#[test]
fn every_real_spec_has_no_duplicate_spellings() {
    for entry in REGISTRY {
        let Some(spec) = entry.spec() else {
            continue;
        };
        for (index, flag) in spec.flags.iter().enumerate() {
            for other in &spec.flags[index + 1..] {
                assert!(
                    !flag.short.is_some_and(|short| other.short == Some(short)),
                    "{:?}",
                    spec.name
                );
                assert!(
                    !flag.long.is_some_and(|long| other.long == Some(long)),
                    "{:?}",
                    spec.name
                );
            }
        }
    }
}

#[test]
fn the_dir_flag_is_single_use_where_the_parser_rejects_a_second() {
    for name in [b"ls".as_slice(), b"readlink", b"statx"] {
        let spec = spec_for(name);
        let dir = flag(&spec, b"--dir");
        assert!(dir.single_use);
        assert!(matches!(dir.arg.map(|arg| arg.kind), Some(ArgKind::Free)));
        assert!(dir.arg.unwrap().required);
    }
}

#[test]
fn overwrite_and_accumulate_flags_are_not_single_use() {
    let mkdirat = spec_for(b"mkdirat");
    assert!(!flag(&mkdirat, b"--dirfd").single_use);
    let openat2 = spec_for(b"openat2");
    assert!(!flag(&openat2, b"--flags").single_use);
    assert!(!flag(&openat2, b"--dirfd").single_use);
    let pipe = spec_for(b"pipe");
    assert!(!flag(&pipe, b"--flags").single_use);
    let timerfd = spec_for(b"timerfd");
    assert!(!flag(&timerfd, b"--flags").single_use);
}

fn values<'a>(spec: &'a Spec<'a>, long: &[u8]) -> Vec<&'a [u8]> {
    match flag(spec, long).arg.unwrap().kind {
        ArgKind::Values(found) => found.to_vec(),
        _ => panic!("{long:?} is not a Values flag"),
    }
}

#[test]
fn enumerated_lists_hold_the_parsers_accepted_names() {
    assert!(values(&spec_for(b"mkdirat"), b"--resolve").contains(&b"RESOLVE_BENEATH".as_slice()));
    assert!(values(&spec_for(b"mkfifoat"), b"--resolve").contains(&b"RESOLVE_CACHED".as_slice()));
    assert!(values(&spec_for(b"openat2"), b"--flags").contains(&b"O_CREAT".as_slice()));
    assert!(values(&spec_for(b"memfd"), b"--seal").contains(&b"GROW".as_slice()));
    assert!(values(&spec_for(b"linkat"), b"--flags").contains(&b"AT_EMPTY_PATH".as_slice()));
    assert!(values(&spec_for(b"renameat2"), b"--flags").contains(&b"RENAME_EXCHANGE".as_slice()));
    assert!(values(&spec_for(b"unlinkat"), b"--flags").contains(&b"AT_REMOVEDIR".as_slice()));
    assert!(
        values(&spec_for(b"utimensat"), b"--flags").contains(&b"AT_SYMLINK_NOFOLLOW".as_slice())
    );
    assert!(values(&spec_for(b"pipe"), b"--flags").contains(&b"O_DIRECT".as_slice()));
    assert!(values(&spec_for(b"timerfd"), b"--flags").contains(&b"TFD_NONBLOCK".as_slice()));
    assert!(values(&spec_for(b"eventfd"), b"--flags").contains(&b"EFD_SEMAPHORE".as_slice()));
    assert!(values(&spec_for(b"splice"), b"--flags").contains(&b"SPLICE_F_MORE".as_slice()));
}

#[test]
fn positional_kinds_and_boolean_flags_match_the_parsers() {
    assert_eq!(spec_for(b"ls").positional, ArgKind::File);
    assert_eq!(spec_for(b"memfd").positional, ArgKind::Free);
    assert_eq!(spec_for(b"echo").positional, ArgKind::Free);
    assert_eq!(spec_for(b"splice").positional, ArgKind::Free);
    let openat2 = spec_for(b"openat2");
    assert!(flag(&openat2, b"--path").arg.is_none());
    let statx = spec_for(b"statx");
    assert!(flag(&statx, b"--nofollow").arg.is_none());
    let timerfd = spec_for(b"timerfd");
    assert!(flag(&timerfd, b"--periodic").arg.is_none());
}

#[test]
fn assemble_concatenates_groups_in_order() {
    // `assemble` runs only at const-eval for `REGISTRY`; call it at
    // runtime here so its loops are covered.
    let joined = super::assemble::<3>(&[
        &[Entry::NoSpec(b"a"), Entry::NoSpec(b"b")],
        &[Entry::NoSpec(b"c")],
    ]);
    assert_eq!(joined[0].name(), b"a".as_slice());
    assert_eq!(joined[1].name(), b"b".as_slice());
    assert_eq!(joined[2].name(), b"c".as_slice());
    let empty = super::assemble::<0>(&[]);
    assert!(empty.is_empty());
}

#[test]
fn no_registered_spec_suppresses_file_completion() {
    for entry in REGISTRY {
        let Some(spec) = entry.spec() else {
            continue;
        };
        assert!(!spec.no_file, "{:?}", spec.name);
        for flag in spec.flags {
            assert!(!flag.no_file, "{:?} {:?}", spec.name, flag.long);
        }
    }
}
