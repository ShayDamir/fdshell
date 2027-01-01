#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;
use alloc::format;
use alloc::vec::Vec;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;

use sys::LocalFd;
use sys::fcntl::O_DIRECTORY;

use super::Command;
use crate::completion::Provider;
use crate::completion::budget::MAX_CANDIDATES;

fn pinned(guard: &testutil::Scratch) -> LocalFd {
    sys::openat2::open(CString::new(guard.to_str().unwrap()).unwrap(), O_DIRECTORY).unwrap()
}

fn provider(guard: &testutil::Scratch, path: &[u8]) -> Command {
    Command::new(path, Some(pinned(guard)))
}

fn ask(provider: &Command, word: &[u8]) -> Vec<Vec<u8>> {
    provider.candidates(b"", 0, word)
}

fn make(guard: &testutil::Scratch, rel: &str, mode: u32) {
    let path = guard.join(rel);
    std::fs::write(&path, b"").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn make_exe(guard: &testutil::Scratch, rel: &str) {
    make(guard, rel, 0o755);
}

fn dir_path(guard: &testutil::Scratch, rel: &str) -> Vec<u8> {
    guard.join(rel).to_str().unwrap().as_bytes().to_vec()
}

fn builtin_provider() -> Command {
    Command::new(b"/no-such-dir-939", None)
}

#[test]
fn builtin_prefix_case_insensitive_fuzzy_and_exact() {
    let provider = builtin_provider();
    // Prefix tier ranks first; substring/fuzzy builtins follow, so pin
    // the head of the answer rather than the whole ranked list.
    assert_eq!(ask(&provider, b"ec").first(), Some(&b"echo ".to_vec()));
    assert_eq!(ask(&provider, b"EC").first(), Some(&b"echo ".to_vec()));
    assert_eq!(ask(&provider, b"OpEn").first(), Some(&b"openat2 ".to_vec()));
    assert!(ask(&provider, b"opn").contains(&b"openat2 ".to_vec()));
    assert!(ask(&provider, b"eh").contains(&b"echo ".to_vec()));
    assert_eq!(ask(&provider, b"echo"), alloc::vec![b"echo ".to_vec()]);
    assert!(ask(&provider, b"zzzqq").is_empty());
}

#[test]
fn path_completes_executable_regular_files_only() {
    let guard = testutil::scratch("cmd-path-filter");
    std::fs::create_dir(guard.join("bin")).unwrap();
    make_exe(&guard, "bin/mytool");
    // `zz*` names match no builtin even fuzzily, so an empty answer
    // pins the PATH filter itself, not a ranking accident.
    make(&guard, "bin/zzplain", 0o644);
    make(&guard, "bin/xonly", 0o111);
    std::fs::create_dir(guard.join("bin/zzdir")).unwrap();
    std::fs::set_permissions(
        guard.join("bin/zzdir"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    std::os::unix::fs::symlink("mytool", guard.join("bin/linktool")).unwrap();
    std::os::unix::fs::symlink("missing", guard.join("bin/zzbroken")).unwrap();
    let bin_fd = sys::openat2::open(
        CString::new(guard.join("bin").to_str().unwrap()).unwrap(),
        O_DIRECTORY,
    )
    .unwrap();
    sys::fileat::mkfifoat(bin_fd.at(), c"zzfifo", 0o755).unwrap();
    let provider = provider(&guard, &dir_path(&guard, "bin"));
    assert_eq!(ask(&provider, b"mytool"), alloc::vec![b"mytool ".to_vec()]);
    assert_eq!(ask(&provider, b"xonly"), alloc::vec![b"xonly ".to_vec()]);
    assert_eq!(
        ask(&provider, b"linktool"),
        alloc::vec![b"linktool ".to_vec()]
    );
    assert!(ask(&provider, b"zzplain").is_empty());
    assert!(ask(&provider, b"zzdir").is_empty());
    assert!(ask(&provider, b"zzbroken").is_empty());
    assert!(ask(&provider, b"zzfifo").is_empty());
}

#[test]
fn failing_segments_yield_no_candidates_but_later_segments_still_complete() {
    let guard = testutil::scratch("cmd-path-bad-segments");
    std::fs::create_dir(guard.join("bin")).unwrap();
    make_exe(&guard, "bin/bintool");
    make(&guard, "afile", 0o644);
    let mut joined = Vec::new();
    joined.extend_from_slice(b"/no-such-dir-939:");
    joined.extend_from_slice(&dir_path(&guard, "afile"));
    joined.push(b':');
    joined.extend_from_slice(&dir_path(&guard, "bin"));
    let provider = provider(&guard, &joined);
    assert_eq!(
        ask(&provider, b"bintool"),
        alloc::vec![b"bintool ".to_vec()]
    );
}

#[test]
fn a_locked_segment_is_skipped_while_a_later_segment_completes() {
    let guard = testutil::scratch("cmd-path-locked");
    std::fs::create_dir(guard.join("locked")).unwrap();
    std::fs::create_dir(guard.join("bin")).unwrap();
    make_exe(&guard, "locked/hidden");
    make_exe(&guard, "bin/bintool");
    let mut path = dir_path(&guard, "locked");
    path.push(b':');
    path.extend_from_slice(&dir_path(&guard, "bin"));
    let provider = provider(&guard, &path);
    std::fs::set_permissions(guard.join("locked"), std::fs::Permissions::from_mode(0o000)).unwrap();
    let found = ask(&provider, b"bintool");
    let hidden = ask(&provider, b"hidden");
    std::fs::set_permissions(guard.join("locked"), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(found, alloc::vec![b"bintool ".to_vec()]);
    assert!(hidden.is_empty());
}

#[test]
fn a_nul_segment_is_skipped_while_a_later_segment_completes() {
    let guard = testutil::scratch("cmd-path-nul");
    std::fs::create_dir(guard.join("bin")).unwrap();
    make_exe(&guard, "bin/bintool");
    let mut path = Vec::from(b"/no\0dir:".as_slice());
    path.extend_from_slice(&dir_path(&guard, "bin"));
    let provider = provider(&guard, &path);
    assert_eq!(
        ask(&provider, b"bintool"),
        alloc::vec![b"bintool ".to_vec()]
    );
}

#[test]
fn an_empty_path_searches_only_the_pinned_cwd() {
    let guard = testutil::scratch("cmd-path-empty");
    make_exe(&guard, "cwdtool");
    let provider = provider(&guard, b"");
    assert_eq!(
        ask(&provider, b"cwdtool"),
        alloc::vec![b"cwdtool ".to_vec()]
    );
}

#[test]
fn empty_segments_mean_the_pinned_cwd() {
    let guard = testutil::scratch("cmd-path-colons");
    std::fs::create_dir(guard.join("bin")).unwrap();
    std::fs::create_dir(guard.join("other")).unwrap();
    make_exe(&guard, "cwdtool");
    make_exe(&guard, "bin/bintool");
    make_exe(&guard, "other/othertool");
    let bin = dir_path(&guard, "bin");
    let other = dir_path(&guard, "other");
    let cases: Vec<Vec<u8>> = alloc::vec![
        {
            let mut v = Vec::from(b":".as_slice());
            v.extend_from_slice(&bin);
            v
        },
        {
            let mut v = bin.clone();
            v.push(b':');
            v
        },
        {
            let mut v = bin.clone();
            v.push(b':');
            v.push(b':');
            v.extend_from_slice(&other);
            v
        },
    ];
    for path in &cases {
        let provider = provider(&guard, path);
        assert_eq!(
            ask(&provider, b"cwdtool"),
            alloc::vec![b"cwdtool ".to_vec()]
        );
        assert_eq!(
            ask(&provider, b"bintool"),
            alloc::vec![b"bintool ".to_vec()]
        );
    }
    let provider = provider(&guard, cases.get(2).unwrap());
    assert_eq!(
        ask(&provider, b"othertool"),
        alloc::vec![b"othertool ".to_vec()]
    );
}

#[test]
fn duplicate_segments_collapse_to_one_candidate() {
    let guard = testutil::scratch("cmd-path-duplicate-segments");
    std::fs::create_dir(guard.join("bin")).unwrap();
    make_exe(&guard, "bin/bintool");
    let mut path = dir_path(&guard, "bin");
    path.push(b':');
    path.extend_from_slice(&dir_path(&guard, "bin"));
    let provider = provider(&guard, &path);
    assert_eq!(
        ask(&provider, b"bintool"),
        alloc::vec![b"bintool ".to_vec()]
    );
}

#[test]
fn a_builtin_shadowing_a_path_executable_yields_one_candidate() {
    let guard = testutil::scratch("cmd-dedup-builtin");
    std::fs::create_dir(guard.join("bin")).unwrap();
    make_exe(&guard, "bin/echo");
    let provider = provider(&guard, &dir_path(&guard, "bin"));
    assert_eq!(ask(&provider, b"echo"), alloc::vec![b"echo ".to_vec()]);
    let found = ask(&provider, b"ec");
    assert_eq!(found.first(), Some(&b"echo ".to_vec()));
    assert_eq!(found.iter().filter(|name| **name == b"echo ").count(), 1);
}

#[test]
fn a_non_executable_first_segment_does_not_suppress_an_executable_second() {
    let guard = testutil::scratch("cmd-dedup-order");
    std::fs::create_dir(guard.join("one")).unwrap();
    std::fs::create_dir(guard.join("two")).unwrap();
    make(&guard, "one/duptool", 0o644);
    make_exe(&guard, "two/duptool");
    let mut path = dir_path(&guard, "one");
    path.push(b':');
    path.extend_from_slice(&dir_path(&guard, "two"));
    let provider = provider(&guard, &path);
    assert_eq!(
        ask(&provider, b"duptool"),
        alloc::vec![b"duptool ".to_vec()]
    );
}

#[test]
fn ranking_orders_exact_prefix_substring_then_fuzzy() {
    let guard = testutil::scratch("cmd-ranking");
    std::fs::create_dir(guard.join("bin")).unwrap();
    for name in ["gxi", "aggi", "gi", "git"] {
        make_exe(&guard, &format!("bin/{name}"));
    }
    let provider = provider(&guard, &dir_path(&guard, "bin"));
    assert_eq!(
        ask(&provider, b"gi"),
        alloc::vec![
            b"gi ".to_vec(),
            b"git ".to_vec(),
            b"aggi ".to_vec(),
            b"gxi ".to_vec()
        ]
    );
}

#[test]
fn exact_case_outranks_folded_case_within_a_tier() {
    let guard = testutil::scratch("cmd-ranking-case");
    std::fs::create_dir(guard.join("bin")).unwrap();
    make_exe(&guard, "bin/GIT");
    make_exe(&guard, "bin/git");
    let provider = provider(&guard, &dir_path(&guard, "bin"));
    assert_eq!(
        ask(&provider, b"gi"),
        alloc::vec![b"git ".to_vec(), b"GIT ".to_vec()]
    );
}

#[test]
fn a_large_directory_is_bounded_to_max_candidates() {
    let guard = testutil::scratch("cmd-cap");
    std::fs::create_dir(guard.join("bin")).unwrap();
    for i in 0..110u32 {
        make_exe(&guard, &format!("bin/f{i:03}"));
    }
    let provider = provider(&guard, &dir_path(&guard, "bin"));
    assert_eq!(ask(&provider, b"f0").len(), MAX_CANDIDATES);
}

#[test]
fn a_slash_word_answers_empty() {
    let provider = builtin_provider();
    assert!(ask(&provider, b"ec/ho").is_empty());
    assert!(ask(&provider, b"echo/x").is_empty());
}

#[test]
fn a_second_call_reuses_the_cached_listing() {
    let guard = testutil::scratch("cmd-cache");
    std::fs::create_dir(guard.join("bin")).unwrap();
    make_exe(&guard, "bin/alpha");
    let provider = provider(&guard, &dir_path(&guard, "bin"));
    let first = ask(&provider, b"alpha");
    let second = ask(&provider, b"alpha");
    assert_eq!(first, second);
    assert_eq!(provider.cache.borrow().len(), 1);
}

#[test]
fn a_dot_prefixed_executable_completes_on_a_dot_fragment() {
    let guard = testutil::scratch("cmd-hidden");
    make_exe(&guard, ".dottool");
    let provider = provider(&guard, b"");
    assert_eq!(ask(&provider, b".d"), alloc::vec![b".dottool ".to_vec()]);
}

#[test]
fn non_utf8_executable_names_pass_through_verbatim() {
    let guard = testutil::scratch("cmd-nonutf8");
    std::fs::create_dir(guard.join("bin")).unwrap();
    let name = std::ffi::OsStr::from_bytes(b"caf\xff");
    let path = guard.join("bin").join(name);
    std::fs::write(&path, b"").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    let provider = provider(&guard, &dir_path(&guard, "bin"));
    assert_eq!(ask(&provider, b"caf"), alloc::vec![b"caf\xff ".to_vec()]);
}
