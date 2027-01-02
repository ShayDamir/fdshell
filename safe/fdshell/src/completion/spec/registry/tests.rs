#![allow(clippy::unwrap_used)]

use super::super::external::parse;
use super::super::kind::{ArgKind, Spec};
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
    found.spec().positional
}

#[test]
fn builtin_beats_external_beats_seed() {
    let external = parse(b"command=ls\npositional=file\n");
    let builtin = [FREE_LS];
    let found = lookup(&builtin, &external, b"ls").unwrap();
    assert_eq!(positional(&found), ArgKind::Free);
    let found = lookup(&[], &external, b"ls").unwrap();
    assert_eq!(positional(&found), ArgKind::File);
}

#[test]
fn external_beats_the_seed() {
    // The seed `ls` positional is `File`; an external `Free` wins.
    let external = parse(b"command=ls\npositional=free\n");
    let found = lookup(&[], &external, b"ls").unwrap();
    assert_eq!(positional(&found), ArgKind::Free);
}

#[test]
fn the_seed_answers_when_no_other_layer_does() {
    let external = parse(b"");
    let found = lookup(&[], &external, b"ls").unwrap();
    assert_eq!(positional(&found), ArgKind::File);
}

#[test]
fn an_unknown_name_has_no_spec() {
    let external = parse(b"command=demo\npositional=file\n");
    assert!(lookup(&[], &external, b"nosuchcmd").is_none());
}

#[test]
fn the_first_builtin_match_wins() {
    let external = parse(b"");
    let builtin = [FREE_LS, FILE_LS];
    let found = lookup(&builtin, &external, b"ls").unwrap();
    assert_eq!(positional(&found), ArgKind::Free);
}
