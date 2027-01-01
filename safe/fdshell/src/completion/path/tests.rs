#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;
use alloc::format;
use alloc::vec::Vec;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;

use sys::LocalFd;
use sys::fcntl::O_DIRECTORY;

use super::Path;
use crate::completion::Provider;
use crate::completion::budget::MAX_CANDIDATES;

fn pinned(guard: &testutil::Scratch) -> LocalFd {
    sys::openat2::open(CString::new(guard.to_str().unwrap()).unwrap(), O_DIRECTORY).unwrap()
}

fn provider(guard: &testutil::Scratch) -> Path {
    Path::new(Some(pinned(guard)))
}

fn ask(provider: &Path, word: &[u8]) -> Vec<Vec<u8>> {
    provider.candidates(b"", 0, word)
}

fn touch(guard: &testutil::Scratch, name: &str) {
    std::fs::write(guard.join(name), b"").unwrap();
}

fn sorted(mut found: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    found.sort_unstable();
    found
}

#[test]
fn plain_prefix_completion_in_the_pinned_cwd() {
    let guard = testutil::scratch("path-plain");
    for name in ["alpha", "alpine", "beta"] {
        touch(&guard, name);
    }
    let provider = provider(&guard);
    assert_eq!(
        sorted(ask(&provider, b"al")),
        alloc::vec![b"alpha ".to_vec(), b"alpine ".to_vec()]
    );
}

#[test]
fn nested_word_resolves_relative_to_the_pinned_fd() {
    let guard = testutil::scratch("path-nested");
    std::fs::create_dir(guard.join("sub")).unwrap();
    touch(&guard, "sub/alpha");
    touch(&guard, "sub/beta");
    let provider = provider(&guard);
    assert_eq!(
        ask(&provider, b"sub/al"),
        alloc::vec![b"sub/alpha ".to_vec()]
    );
}

#[test]
fn hidden_files_are_gated_on_a_dot_fragment() {
    let guard = testutil::scratch("path-hidden");
    touch(&guard, ".hidden");
    touch(&guard, "helper");
    let provider = provider(&guard);
    assert_eq!(ask(&provider, b"h"), alloc::vec![b"helper ".to_vec()]);
    assert_eq!(ask(&provider, b".h"), alloc::vec![b".hidden ".to_vec()]);
}

#[test]
fn directory_and_file_append_characters() {
    let guard = testutil::scratch("path-append");
    std::fs::create_dir(guard.join("sub")).unwrap();
    touch(&guard, "sub/alpha");
    touch(&guard, "alpha");
    let provider = provider(&guard);
    assert_eq!(ask(&provider, b"sub"), alloc::vec![b"sub/".to_vec()]);
    assert_eq!(ask(&provider, b"al"), alloc::vec![b"alpha ".to_vec()]);
    assert_eq!(
        ask(&provider, b"sub/a"),
        alloc::vec![b"sub/alpha ".to_vec()]
    );
}

#[test]
fn case_insensitive_prefix_and_fuzzy_match() {
    let guard = testutil::scratch("path-case");
    touch(&guard, "ALPHA");
    touch(&guard, "alpha");
    let provider = provider(&guard);
    assert_eq!(
        sorted(ask(&provider, b"al")),
        alloc::vec![b"ALPHA ".to_vec(), b"alpha ".to_vec()]
    );
    // "ap" is a subsequence of "alpha", not a prefix or substring.
    assert_eq!(
        sorted(ask(&provider, b"ap")),
        alloc::vec![b"ALPHA ".to_vec(), b"alpha ".to_vec()]
    );
}

#[test]
fn missing_directory_and_file_as_directory_answer_empty() {
    let guard = testutil::scratch("path-missing");
    touch(&guard, "alpha");
    let provider = provider(&guard);
    assert!(ask(&provider, b"nope/al").is_empty());
    assert!(ask(&provider, b"alpha/al").is_empty());
    assert!(ask(&provider, b"a\0/al").is_empty());
}

#[test]
fn the_root_slash_lists_the_root() {
    let provider = Path::new(None);
    let found = ask(&provider, b"/");
    assert!(!found.is_empty());
    assert!(found.len() <= MAX_CANDIDATES);
}

#[test]
fn absolute_word_with_no_pinned_cwd() {
    let guard = testutil::scratch("path-absolute");
    touch(&guard, "alpha");
    touch(&guard, "beta");
    let provider = Path::new(None);
    let word = format!("{}/al", guard.display()).into_bytes();
    let expected = format!("{}/alpha ", guard.display()).into_bytes();
    assert_eq!(ask(&provider, &word), alloc::vec![expected]);
}

#[test]
fn no_slash_word_with_no_pinned_cwd_uses_the_process_cwd() {
    // The unit-test cwd is the package root, which holds Cargo.toml.
    let provider = Path::new(None);
    assert_eq!(
        ask(&provider, b"Cargo"),
        alloc::vec![b"Cargo.toml ".to_vec()]
    );
}

#[test]
fn permission_failure_answers_empty() {
    let guard = testutil::scratch("path-permission");
    std::fs::create_dir(guard.join("locked")).unwrap();
    touch(&guard, "locked/alpha");
    let provider = provider(&guard);
    std::fs::set_permissions(guard.join("locked"), std::fs::Permissions::from_mode(0o000)).unwrap();
    let found = ask(&provider, b"locked/al");
    std::fs::set_permissions(guard.join("locked"), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(found.is_empty());
}

#[test]
fn a_large_directory_is_bounded_to_max_candidates() {
    let guard = testutil::scratch("path-bounded");
    for i in 0..1100u32 {
        touch(&guard, &format!("f{i:04}"));
    }
    let provider = provider(&guard);
    assert_eq!(ask(&provider, b"f").len(), MAX_CANDIDATES);
}

#[test]
fn a_second_call_reuses_the_cached_listing() {
    let guard = testutil::scratch("path-cache");
    touch(&guard, "alpha");
    touch(&guard, "beta");
    let provider = provider(&guard);
    let first = ask(&provider, b"a");
    let second = ask(&provider, b"a");
    assert_eq!(first, second);
    assert_eq!(provider.cache.borrow().len(), 1);
}

#[test]
fn non_utf8_names_pass_through_verbatim() {
    let guard = testutil::scratch("path-nonutf8");
    let name = std::ffi::OsStr::from_bytes(b"caf\xff");
    std::fs::write(guard.join(name), b"").unwrap();
    let provider = provider(&guard);
    assert_eq!(ask(&provider, b"caf"), alloc::vec![b"caf\xff ".to_vec()]);
}
