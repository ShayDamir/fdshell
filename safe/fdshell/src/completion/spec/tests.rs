#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;
use alloc::vec::Vec;

use sys::LocalFd;
use sys::fcntl::O_DIRECTORY;

use builtins::spec::{ArgKind, Flag, FlagArg, Spec};
use builtins::specs::Entry;

use super::SpecProvider;
use super::answer::answer;
use super::walk::walk;
use crate::completion::Provider;

fn pinned(guard: &testutil::Scratch) -> LocalFd {
    sys::openat2::open(CString::new(guard.to_str().unwrap()).unwrap(), O_DIRECTORY).unwrap()
}

fn provider(guard: &testutil::Scratch) -> SpecProvider {
    SpecProvider::new(Some(pinned(guard)))
}

fn layered(guard: &testutil::Scratch, builtin: &'static [Entry], input: &[u8]) -> SpecProvider {
    SpecProvider::with_layers(Some(pinned(guard)), builtin, input)
}

fn ask(provider: &SpecProvider, buffer: &[u8], word: &[u8]) -> Vec<Vec<u8>> {
    provider.candidates(buffer, buffer.len(), word)
}

fn touch(guard: &testutil::Scratch, name: &str) {
    std::fs::write(guard.join(name), b"").unwrap();
}

fn sorted(mut found: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    found.sort_unstable();
    found
}

#[test]
fn a_short_flag_word_completes_the_short_flag() {
    let guard = testutil::scratch("spec-short");
    let provider = provider(&guard);
    assert_eq!(
        ask(&provider, b"type -t", b"-t"),
        alloc::vec![b"-t ".to_vec()]
    );
}

#[test]
fn a_long_flag_word_completes_the_long_flag() {
    let guard = testutil::scratch("spec-long");
    let provider = provider(&guard);
    assert_eq!(
        ask(&provider, b"statx --n", b"--n"),
        alloc::vec![b"--nofollow ".to_vec()]
    );
}

#[test]
fn a_flag_argument_completes_from_its_enumerated_values() {
    let guard = testutil::scratch("spec-values");
    let provider = provider(&guard);
    let expected: Vec<Vec<u8>> = [
        b"RESOLVE_BENEATH ".as_slice(),
        b"RESOLVE_CACHED ".as_slice(),
        b"RESOLVE_IN_ROOT ".as_slice(),
        b"RESOLVE_NO_MAGICLINKS ".as_slice(),
        b"RESOLVE_NO_SYMLINKS ".as_slice(),
        b"RESOLVE_NO_XDEV ".as_slice(),
    ]
    .map(|bytes| bytes.to_vec())
    .to_vec();
    assert_eq!(
        sorted(ask(&provider, b"mkdirat --resolve RES", b"RES")),
        expected
    );
}

#[test]
fn seal_values_rank_prefix_matches_in_table_order() {
    let guard = testutil::scratch("spec-seal");
    let provider = provider(&guard);
    assert_eq!(
        ask(&provider, b"memfd --seal S", b"S"),
        alloc::vec![b"SHRINK ".to_vec(), b"SEAL ".to_vec()]
    );
}

#[test]
fn a_free_flag_argument_answers_no_candidates() {
    let guard = testutil::scratch("spec-free");
    let provider = provider(&guard);
    assert!(ask(&provider, b"statx --dir ", b"").is_empty());
}

#[test]
fn an_equals_value_completes_the_fragment_after_the_equals() {
    // `=` is a word-break byte, so the seam hands this provider the
    // fragment `RES` with `--resolve` pending in the preceding words;
    // insertion replaces only the fragment, leaving `--resolve=` put.
    let guard = testutil::scratch("spec-inline");
    let provider = provider(&guard);
    let expected: Vec<Vec<u8>> = [
        b"RESOLVE_BENEATH ".as_slice(),
        b"RESOLVE_CACHED ".as_slice(),
        b"RESOLVE_IN_ROOT ".as_slice(),
        b"RESOLVE_NO_MAGICLINKS ".as_slice(),
        b"RESOLVE_NO_SYMLINKS ".as_slice(),
        b"RESOLVE_NO_XDEV ".as_slice(),
    ]
    .map(|bytes| bytes.to_vec())
    .to_vec();
    assert_eq!(
        sorted(ask(&provider, b"mkdirat --resolve=RES", b"RES")),
        expected
    );
}

#[test]
fn a_required_argument_consumes_the_next_word_before_positionals() {
    let guard = testutil::scratch("spec-required");
    touch(&guard, "alpha");
    let provider = provider(&guard);
    assert_eq!(
        ask(&provider, b"mkdirat --mode 755 al", b"al"),
        alloc::vec![b"alpha ".to_vec()]
    );
}

#[test]
fn a_pending_flag_consumes_a_dash_word_as_its_value() {
    let guard = testutil::scratch("spec-pending-dash");
    let provider = provider(&guard);
    assert!(ask(&provider, b"statx --dir --n", b"--n").is_empty());
}

#[test]
fn an_unknown_command_falls_back_to_file_completion() {
    let guard = testutil::scratch("spec-unknown-command");
    touch(&guard, "alpha");
    let provider = provider(&guard);
    assert_eq!(
        ask(&provider, b"nosuchcmd al", b"al"),
        alloc::vec![b"alpha ".to_vec()]
    );
}

#[test]
fn an_unknown_already_typed_flag_falls_back_to_file_completion() {
    let guard = testutil::scratch("spec-unknown-flag");
    touch(&guard, "alpha");
    let provider = provider(&guard);
    assert_eq!(
        ask(&provider, b"statx --bogus al", b"al"),
        alloc::vec![b"alpha ".to_vec()]
    );
}

#[test]
fn a_single_use_flag_is_not_re_suggested() {
    let guard = testutil::scratch("spec-single-use");
    let provider = provider(&guard);
    assert_eq!(
        ask(&provider, b"ls --", b"--"),
        alloc::vec![b"--dir ".to_vec(), b"--help ".to_vec()]
    );
    assert_eq!(
        ask(&provider, b"ls --dir %d --", b"--"),
        alloc::vec![b"--help ".to_vec()]
    );
}

#[test]
fn the_terminator_and_positionals_complete_from_files() {
    let guard = testutil::scratch("spec-positional");
    touch(&guard, "alpha");
    let provider = provider(&guard);
    assert_eq!(
        ask(&provider, b"statx -- al", b"al"),
        alloc::vec![b"alpha ".to_vec()]
    );
    assert_eq!(
        ask(&provider, b"statx al", b"al"),
        alloc::vec![b"alpha ".to_vec()]
    );
}

#[test]
fn command_position_is_not_this_providers_answer() {
    let guard = testutil::scratch("spec-command-position");
    let provider = provider(&guard);
    assert!(ask(&provider, b"ls", b"ls").is_empty());
}

struct Stub;

impl Provider for Stub {
    fn candidates(&self, _buffer: &[u8], _cursor: usize, _word: &[u8]) -> Vec<Vec<u8>> {
        alloc::vec![b"stub ".to_vec()]
    }
}

static FILE_FLAG: Flag = Flag {
    short: None,
    long: Some(b"--data"),
    arg: Some(FlagArg {
        kind: ArgKind::File,
        required: true,
    }),
    single_use: false,
    no_file: true,
};

#[test]
fn no_file_suppresses_a_file_positional() {
    let spec = Spec {
        name: b"nf",
        flags: &[],
        positional: ArgKind::File,
        no_file: true,
    };
    assert!(answer(walk(&[], b"a", &spec), &spec, &Stub, b"nf a", 4, b"a").is_empty());
    let spec = Spec {
        name: b"nf",
        flags: &[],
        positional: ArgKind::File,
        no_file: false,
    };
    assert_eq!(
        answer(walk(&[], b"a", &spec), &spec, &Stub, b"nf a", 4, b"a"),
        alloc::vec![b"stub ".to_vec()]
    );
}

static OUT: Flag = Flag::takes(
    None,
    Some(b"--out"),
    ArgKind::Values(&[b"ONE", b"TWO"]),
    true,
    false,
);

static INLINE_SPEC: Spec = Spec {
    name: b"demo",
    flags: &[OUT],
    positional: ArgKind::Free,
    no_file: false,
};

#[test]
fn an_inline_word_answers_values_prefixed_with_the_key() {
    // `=` breaks the seam's word, so the provider never sees this
    // shape; the walk still produces it and `answer` renders it.
    assert_eq!(
        answer(
            walk(&[], b"--out=ON", &INLINE_SPEC),
            &INLINE_SPEC,
            &Stub,
            b"demo --out=ON",
            13,
            b"--out=ON"
        ),
        alloc::vec![b"--out=ONE ".to_vec()]
    );
}

#[test]
fn split_words_splits_on_break_bytes_and_drops_empties() {
    assert_eq!(
        super::split_words(b"ls --dir "),
        alloc::vec![b"ls".as_slice(), b"--dir"]
    );
    assert_eq!(
        super::split_words(b"ls --dir"),
        alloc::vec![b"ls".as_slice(), b"--dir"]
    );
    assert_eq!(super::split_words(b"  ls"), alloc::vec![b"ls".as_slice()]);
    assert_eq!(
        super::split_words(b"a;b"),
        alloc::vec![b"a".as_slice(), b"b"]
    );
    assert!(super::split_words(b"").is_empty());
}

static VALUES_FLAG: Flag = Flag {
    short: None,
    long: Some(b"--values"),
    arg: Some(FlagArg {
        kind: ArgKind::Values(&[b"ONE", b"TWO"]),
        required: true,
    }),
    single_use: false,
    no_file: true,
};

#[test]
fn no_file_does_not_suppress_a_values_flag_argument() {
    let spec = Spec {
        name: b"nf",
        flags: &[VALUES_FLAG],
        positional: ArgKind::Free,
        no_file: false,
    };
    assert_eq!(
        answer(
            walk(&[b"--values"], b"ON", &spec),
            &spec,
            &Stub,
            b"nf --values ON",
            13,
            b"ON"
        ),
        alloc::vec![b"ONE ".to_vec()]
    );
}

#[test]
fn no_file_suppresses_a_pending_file_flag_argument() {
    let spec = Spec {
        name: b"nf",
        flags: &[FILE_FLAG],
        positional: ArgKind::Free,
        no_file: false,
    };
    assert!(
        answer(
            walk(&[b"--data"], b"a", &spec),
            &spec,
            &Stub,
            b"nf --data a",
            11,
            b"a"
        )
        .is_empty()
    );
}

const DEMO_SPEC: &[u8] =
    b"command=demo\npositional=file\nflag=-o|--output;arg=values:ONE,TWO;required;single_use\nflag=--data;arg=file;required;no_file\nflag=-h|--help\n";

#[test]
fn an_external_spec_completes_through_dispatch() {
    let guard = testutil::scratch("spec-external-dispatch");
    touch(&guard, "alpha");
    let provider = layered(&guard, &[], DEMO_SPEC);
    assert_eq!(
        ask(&provider, b"demo --o", b"--o"),
        alloc::vec![b"--output ".to_vec()]
    );
    assert_eq!(
        ask(&provider, b"demo --output ON", b"ON"),
        alloc::vec![b"ONE ".to_vec()]
    );
    assert_eq!(
        ask(&provider, b"demo --output ONE al", b"al"),
        alloc::vec![b"alpha ".to_vec()]
    );
}

#[test]
fn an_external_no_file_spec_suppresses_positionals_only() {
    let guard = testutil::scratch("spec-external-nofile");
    touch(&guard, "alpha");
    let provider = layered(
        &guard,
        &[],
        b"command=demo\npositional=file\nflag=--output;arg=values:ONE,TWO;required\nno_file=true\n",
    );
    assert!(ask(&provider, b"demo al", b"al").is_empty());
    assert_eq!(
        ask(&provider, b"demo --output ON", b"ON"),
        alloc::vec![b"ONE ".to_vec()]
    );
}

#[test]
fn a_malformed_external_spec_falls_back_to_files() {
    let guard = testutil::scratch("spec-external-malformed");
    touch(&guard, "alpha");
    let provider = layered(&guard, &[], b"command=demo\npositional=glob\n");
    assert_eq!(
        ask(&provider, b"demo al", b"al"),
        alloc::vec![b"alpha ".to_vec()]
    );
}

#[test]
fn an_over_cap_external_spec_falls_back_to_files() {
    let guard = testutil::scratch("spec-external-overcap");
    touch(&guard, "alpha");
    let mut input = alloc::vec::Vec::from(DEMO_SPEC);
    input.resize(crate::completion::budget::MAX_SPEC_BYTES + 1, b'#');
    let provider = layered(&guard, &[], &input);
    assert_eq!(
        ask(&provider, b"demo al", b"al"),
        alloc::vec![b"alpha ".to_vec()]
    );
}

#[test]
fn empty_external_input_keeps_builtin_dispatch() {
    let guard = testutil::scratch("spec-external-empty");
    touch(&guard, "alpha");
    let provider = layered(&guard, super::builtin::entries(), b"");
    assert_eq!(
        ask(&provider, b"ls --", b"--"),
        alloc::vec![b"--dir ".to_vec(), b"--help ".to_vec()]
    );
    assert_eq!(
        ask(&provider, b"nosuchcmd al", b"al"),
        alloc::vec![b"alpha ".to_vec()]
    );
}

static FREE_LS: Spec = Spec {
    name: b"ls",
    flags: &[],
    positional: ArgKind::Free,
    no_file: false,
};

#[test]
fn a_builtin_spec_beats_an_external_one_through_dispatch() {
    let guard = testutil::scratch("spec-precedence-builtin");
    touch(&guard, "alpha");
    static BUILTIN: [Entry; 1] = [Entry::Spec(FREE_LS)];
    let provider = layered(&guard, &BUILTIN, b"command=ls\npositional=file\n");
    // The builtin positional is `Free`; the external `File` would answer `alpha`.
    assert!(ask(&provider, b"ls al", b"al").is_empty());
}

#[test]
fn repeated_asks_over_owned_input_agree() {
    // The owned batch is re-parsed per ask, so two asks give the
    // same answer instead of consuming a parse-once state.
    let guard = testutil::scratch("spec-repeated-ask");
    let provider = layered(&guard, &[], DEMO_SPEC);
    let first = ask(&provider, b"demo --o", b"--o");
    let second = ask(&provider, b"demo --o", b"--o");
    assert_eq!(first, alloc::vec![b"--output ".to_vec()]);
    assert_eq!(first, second);
}
