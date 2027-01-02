#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use alloc::ffi::CString;
use alloc::vec::Vec;

use builtins::spec::ArgKind;
use sys::LocalFd;
use sys::fcntl::O_DIRECTORY;

use super::entries;
use crate::child::dispatch::builtin_names;
use crate::completion::Provider;
use crate::completion::spec::SpecProvider;

fn pinned(guard: &testutil::Scratch) -> LocalFd {
    sys::openat2::open(CString::new(guard.to_str().unwrap()).unwrap(), O_DIRECTORY).unwrap()
}

fn layered<'a>(guard: &testutil::Scratch, input: &'a [u8]) -> SpecProvider<'a> {
    SpecProvider::with_layers(Some(pinned(guard)), entries(), input)
}

fn ask(provider: &SpecProvider<'_>, buffer: &[u8], word: &[u8]) -> Vec<Vec<u8>> {
    provider.candidates(buffer, buffer.len(), word)
}

fn touch(guard: &testutil::Scratch, name: &str) {
    std::fs::write(guard.join(name), b"").unwrap();
}

/// Every dispatched name appears exactly once in the registry, and
/// every registry key is a dispatched name: adding a builtin to
/// dispatch without a registry entry fails here, and so does a
/// stale entry for a builtin dispatch no longer answers.
#[test]
fn registry_covers_every_dispatched_name_exactly_once() {
    let dispatched = builtin_names();
    assert_eq!(dispatched.len(), entries().len());
    for name in &dispatched {
        assert_eq!(
            entries()
                .iter()
                .filter(|entry| entry.name() == *name)
                .count(),
            1,
            "dispatched name {name:?} must appear exactly once"
        );
    }
    for entry in entries() {
        assert!(
            dispatched.contains(&entry.name()),
            "registry key {:?} is not dispatched",
            entry.name()
        );
    }
}

#[test]
fn a_no_spec_marker_blocks_an_external_spec_through_dispatch() {
    // `help` is registered `NoSpec`: an external `positional=free`
    // spec must not answer, so the file fallback answers `alpha`
    // instead of nothing.
    let guard = testutil::scratch("spec-nospec-blocks-external");
    touch(&guard, "alpha");
    let provider = layered(&guard, b"command=help\npositional=free\n");
    assert_eq!(
        ask(&provider, b"help al", b"al"),
        alloc::vec![b"alpha ".to_vec()]
    );
    // The registry lookup itself reports the marker, not a spec.
    let external = super::super::external::parse(b"command=help\npositional=free\n");
    let found = super::super::registry::lookup(entries(), &external, b"help").unwrap();
    assert_eq!(found.spec(), None);
}

#[test]
fn a_builtin_spec_beats_an_external_one_through_dispatch() {
    // The registry `ls` positional is `File`; an external `Free`
    // spec must not override it.
    let guard = testutil::scratch("spec-registry-beats-external");
    touch(&guard, "alpha");
    let provider = layered(&guard, b"command=ls\npositional=free\n");
    assert_eq!(
        ask(&provider, b"ls al", b"al"),
        alloc::vec![b"alpha ".to_vec()]
    );
}

#[test]
fn a_migrated_delegated_builtin_completes_from_the_registry() {
    // `mkdirat --resolve` enumerates the parser's RESOLVE names
    // through `SpecProvider::new`, fed by the registry alone.
    let guard = testutil::scratch("spec-registry-mkdirat");
    let provider = SpecProvider::new(Some(pinned(&guard)));
    assert!(
        ask(&provider, b"mkdirat --resolve RES", b"RES")
            .iter()
            .any(|candidate| candidate == b"RESOLVE_BENEATH ".as_slice())
    );
    let found = builtins::specs::lookup(b"mkdirat").unwrap();
    assert_eq!(found.spec().unwrap().positional, ArgKind::File);
}
