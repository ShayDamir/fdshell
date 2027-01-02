#![allow(clippy::unwrap_used)]

use builtins::spec::{ArgKind, Spec};
use builtins::specs::Entry;

use super::super::external::parse;
use super::lookup;

static FREE_LS: Spec = Spec {
    name: b"ls",
    flags: &[],
    positional: ArgKind::Free,
    no_file: false,
};

static FILE_LS: Spec = Spec {
    name: b"ls",
    flags: &[],
    positional: ArgKind::File,
    no_file: false,
};

fn positional<'p, 'b>(found: &'b super::Lookup<'p>) -> ArgKind<'b>
where
    'p: 'b,
{
    found.spec().unwrap().positional
}

#[test]
fn builtin_beats_external() {
    let external = parse(b"command=ls\npositional=file\n");
    let builtin = [Entry::Spec(FREE_LS)];
    let found = lookup(&builtin, &external, b"ls").unwrap();
    assert_eq!(positional(&found), ArgKind::Free);
}

#[test]
fn external_answers_when_no_builtin_entry_does() {
    let external = parse(b"command=ls\npositional=file\n");
    let found = lookup(&[], &external, b"ls").unwrap();
    assert_eq!(positional(&found), ArgKind::File);
}

#[test]
fn a_no_spec_entry_blocks_an_external_spec() {
    let external = parse(b"command=help\npositional=free\n");
    let builtin = [Entry::NoSpec(b"help")];
    let found = lookup(&builtin, &external, b"help").unwrap();
    assert_eq!(found.spec(), None);
}

#[test]
fn an_unknown_name_has_no_spec() {
    let external = parse(b"command=demo\npositional=file\n");
    assert!(lookup(&[], &external, b"nosuchcmd").is_none());
}

#[test]
fn the_first_builtin_match_wins() {
    let external = parse(b"");
    let builtin = [Entry::Spec(FREE_LS), Entry::Spec(FILE_LS)];
    let found = lookup(&builtin, &external, b"ls").unwrap();
    assert_eq!(positional(&found), ArgKind::Free);
}
