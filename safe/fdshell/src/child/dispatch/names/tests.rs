#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;

use super::builtin_names;
use crate::child::dispatch::DISPATCH;
use crate::intercept::commands::INTERCEPTED_COMMANDS;

#[test]
fn every_dispatch_name_is_present() {
    let names = builtin_names();
    for (name, _) in DISPATCH {
        assert!(
            names.contains(name),
            "builtin_names is missing a DISPATCH name"
        );
    }
}

#[test]
fn every_intercepted_command_is_present() {
    let names = builtin_names();
    for name in INTERCEPTED_COMMANDS {
        assert!(
            names.contains(name),
            "builtin_names is missing an intercepted command"
        );
    }
}

#[test]
fn fdpass_and_parse_level_names_are_present() {
    let names = builtin_names();
    for name in [b"import_fd".as_slice(), b"export_fd", b"umask", b"unset"] {
        assert!(names.contains(&name), "builtin_names is missing a name");
    }
}

#[test]
fn names_have_no_duplicates_and_exclude_aliases() {
    let names = builtin_names();
    assert!(!names.contains(&b"quit".as_slice()));
    assert!(!names.contains(&b".".as_slice()));
    let mut seen: Vec<&[u8]> = Vec::new();
    for name in &names {
        assert!(!seen.contains(name), "duplicate builtin name");
        seen.push(name);
    }
}

#[test]
fn dispatch_names_come_first_in_table_order() {
    let names = builtin_names();
    let dispatched: Vec<&[u8]> = DISPATCH.iter().map(|(name, _)| *name).collect();
    assert_eq!(names.get(..dispatched.len()), Some(dispatched.as_slice()));
}
