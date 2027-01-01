#![allow(clippy::unwrap_used)]

use alloc::format;
use alloc::vec::Vec;

use super::super::super::Provider;
use super::super::kind::{ArgKind, Flag, FlagArg, Spec};
use super::{flag_names, from_kind, inline};

struct Stub;

impl Provider for Stub {
    fn candidates(&self, _buffer: &[u8], _cursor: usize, _word: &[u8]) -> Vec<Vec<u8>> {
        alloc::vec![b"stub ".to_vec()]
    }
}

fn values_of(names: &[Vec<u8>]) -> Vec<&[u8]> {
    names.iter().map(|name| name.as_slice()).collect()
}

#[test]
fn values_rank_exact_case_first_with_a_trailing_space() {
    let names: Vec<Vec<u8>> = alloc::vec![b"alpha".to_vec(), b"ALPHA".to_vec()];
    assert_eq!(
        from_kind(ArgKind::Values(&values_of(&names)), b"al", &Stub, b"", 0),
        alloc::vec![b"alpha ".to_vec(), b"ALPHA ".to_vec()]
    );
}

#[test]
fn values_are_capped_at_max_candidates() {
    let names: Vec<Vec<u8>> = (0..105).map(|i| format!("v{i}").into_bytes()).collect();
    assert_eq!(
        from_kind(ArgKind::Values(&values_of(&names)), b"", &Stub, b"", 0).len(),
        100
    );
}

#[test]
fn free_text_answers_no_candidates() {
    assert!(from_kind(ArgKind::Free, b"anything", &Stub, b"", 0).is_empty());
}

#[test]
fn a_file_kind_delegates_to_the_file_provider() {
    assert_eq!(
        from_kind(ArgKind::File, b"al", &Stub, b"ls al", 5),
        alloc::vec![b"stub ".to_vec()]
    );
}

static SHORT: Flag = Flag::boolean(Some(b't'), None);

static LONG: Flag = Flag::boolean(None, Some(b"--help"));

static DIR: Flag = Flag::takes(None, Some(b"--dir"), ArgKind::Free, true, true);

static SPEC: Spec = Spec {
    name: b"demo",
    flags: &[SHORT, LONG],
    positional: ArgKind::Free,
    no_file: false,
};

#[test]
fn flag_names_answer_short_and_long_spellings() {
    assert_eq!(flag_names(&SPEC, &[], b"-t"), alloc::vec![b"-t ".to_vec()]);
    assert_eq!(
        flag_names(&SPEC, &[], b"--h"),
        alloc::vec![b"--help ".to_vec()]
    );
}

#[test]
fn a_single_use_flag_already_seen_is_not_re_suggested() {
    let spec = Spec {
        name: b"demo",
        flags: &[DIR, LONG],
        positional: ArgKind::File,
        no_file: false,
    };
    assert_eq!(
        flag_names(&spec, &[], b"--"),
        alloc::vec![b"--dir ".to_vec(), b"--help ".to_vec()]
    );
    assert_eq!(
        flag_names(&spec, &[&DIR], b"--"),
        alloc::vec![b"--help ".to_vec()]
    );
}

#[test]
fn flag_names_are_capped_at_max_candidates() {
    let names: Vec<Vec<u8>> = (0..105).map(|i| format!("--f{i}").into_bytes()).collect();
    let flags: Vec<Flag> = names
        .iter()
        .map(|name| Flag::boolean(None, Some(name.as_slice())))
        .collect();
    let spec = Spec {
        name: b"demo",
        flags: &flags,
        positional: ArgKind::Free,
        no_file: false,
    };
    assert_eq!(flag_names(&spec, &[], b"--").len(), 100);
}

#[test]
fn the_takes_constructor_carries_the_argument() {
    let flag = Flag::takes(Some(b'x'), Some(b"--x"), ArgKind::Free, true, true);
    assert_eq!(flag.short, Some(b'x'));
    assert_eq!(flag.long, Some(b"--x".as_slice()));
    assert_eq!(
        flag.arg,
        Some(FlagArg {
            kind: ArgKind::Free,
            required: true
        })
    );
    assert!(flag.single_use);
    assert!(!flag.no_file);
}

#[test]
fn inline_prefixes_the_key_and_equals() {
    assert_eq!(
        inline(b"--resolve", alloc::vec![b"RESOLVE_BENEATH ".to_vec()]),
        alloc::vec![b"--resolve=RESOLVE_BENEATH ".to_vec()]
    );
    assert!(inline(b"--resolve", Vec::new()).is_empty());
}
