#![allow(clippy::unwrap_used)]

use alloc::boxed::Box;
use alloc::ffi::CString;
use alloc::format;
use alloc::vec::Vec;
use std::os::unix::fs::PermissionsExt;

use sys::LocalFd;
use sys::ShortCStr;
use sys::fcntl::O_DIRECTORY;

use super::Engine;
use crate::completion::Provider;
use crate::completion::budget::MAX_CANDIDATES;
use crate::completion::decide;

/// The extra provider the rows use: a fixed answer, whatever is asked.
struct Fixed(Vec<Vec<u8>>);

impl Provider for Fixed {
    fn candidates(&self, _buffer: &[u8], _cursor: usize, _word: &[u8]) -> Vec<Vec<u8>> {
        self.0.clone()
    }
}

fn pinned(guard: &testutil::Scratch) -> LocalFd {
    sys::openat2::open(CString::new(guard.to_str().unwrap()).unwrap(), O_DIRECTORY).unwrap()
}

fn history(entries: &[&str]) -> Vec<ShortCStr> {
    entries
        .iter()
        .map(|entry| ShortCStr::from_slice(entry.as_bytes()).unwrap())
        .collect()
}

fn dir_path(guard: &testutil::Scratch, rel: &str) -> Vec<u8> {
    guard.join(rel).to_str().unwrap().as_bytes().to_vec()
}

fn make_exe(guard: &testutil::Scratch, rel: &str) {
    let path = guard.join(rel);
    std::fs::write(&path, b"").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn ask(engine: &Engine, buffer: &[u8], word: &[u8]) -> Vec<Vec<u8>> {
    engine.candidates(buffer, buffer.len(), word)
}

fn bare_engine(history_entries: &[&str]) -> Engine {
    Engine::new(
        b"/no-such-dir-942",
        None,
        history(history_entries),
        Vec::new(),
    )
}

#[test]
fn first_word_merges_command_before_history_and_deduplicates() {
    let guard = testutil::scratch("engine-merge");
    std::fs::create_dir(guard.join("bin")).unwrap();
    make_exe(&guard, "bin/quux");
    let engine = Engine::new(
        &dir_path(&guard, "bin"),
        None,
        history(&["quux arg", "quux2 arg"]),
        Vec::new(),
    );
    // `Command` answers `quux ` first; `History` answers `quux2 ` then
    // `quux ` (recency) — the duplicate collapses to its first place.
    assert_eq!(
        ask(&engine, b"quux", b"quux"),
        alloc::vec![b"quux ".to_vec(), b"quux2 ".to_vec()]
    );
}

#[test]
fn first_word_keeps_historys_ranked_order() {
    let engine = bare_engine(&["quuxone a", "quuxtwo b", "quuxthree c"]);
    assert_eq!(
        ask(&engine, b"quux", b"quux"),
        alloc::vec![
            b"quuxthree ".to_vec(),
            b"quuxtwo ".to_vec(),
            b"quuxone ".to_vec()
        ]
    );
}

#[test]
fn argument_position_dispatches_to_the_spec_table_only() {
    let guard = testutil::scratch("engine-spec");
    let engine = Engine::new(
        b"/no-such-dir-942",
        Some(&pinned(&guard)),
        history(&["memfd --seal SABLE"]),
        Vec::new(),
    );
    // `SABLE` would answer from `History`; the spec table alone answers.
    assert_eq!(
        ask(&engine, b"memfd --seal S", b"S"),
        alloc::vec![b"SHRINK ".to_vec(), b"SEAL ".to_vec()]
    );
}

#[test]
fn an_unknown_command_falls_back_to_files_through_the_engine() {
    let guard = testutil::scratch("engine-fallback");
    std::fs::write(guard.join("alpha.txt"), b"").unwrap();
    let engine = Engine::new(
        b"/no-such-dir-942",
        Some(&pinned(&guard)),
        Vec::new(),
        Vec::new(),
    );
    assert_eq!(
        ask(&engine, b"unknowncmd al", b"al"),
        alloc::vec![b"alpha.txt ".to_vec()]
    );
}

#[test]
fn the_pinned_cwd_reaches_the_command_provider() {
    let guard = testutil::scratch("engine-cwd");
    make_exe(&guard, "cwdtool");
    let engine = Engine::new(b"", Some(&pinned(&guard)), Vec::new(), Vec::new());
    assert_eq!(
        ask(&engine, b"cwdtool", b"cwdtool"),
        alloc::vec![b"cwdtool ".to_vec()]
    );
}

#[test]
fn a_single_candidate_inserts_with_its_append_character() {
    let engine = bare_engine(&["quuxone arg"]);
    assert!(matches!(
        decide(&engine, b"quuxone", 7, b"quuxone", None, 80),
        crate::completion::Decision::Insert(t) if t == b"quuxone "
    ));
}

#[test]
fn no_candidates_is_empty_and_silent() {
    let engine = bare_engine(&[]);
    assert!(ask(&engine, b"zzzqq", b"zzzqq").is_empty());
    assert!(matches!(
        decide(&engine, b"zzzqq", 5, b"zzzqq", None, 80),
        crate::completion::Decision::Nothing
    ));
}

#[test]
fn the_merge_cap_cuts_an_overlong_extra_answer() {
    let extra = Fixed((0..150).map(|i| format!("zz{i:03}").into_bytes()).collect());
    let engine = Engine::new(
        b"/no-such-dir-942",
        None,
        Vec::new(),
        alloc::vec![Box::new(extra)],
    );
    let found = ask(&engine, b"zxzx", b"zxzx");
    assert_eq!(found.len(), MAX_CANDIDATES);
    assert_eq!(found.first(), Some(&b"zz000".to_vec()));
    assert_eq!(found.last(), Some(&b"zz099".to_vec()));
}

#[test]
fn extra_answers_after_the_builtins_in_both_positions() {
    let engine = Engine::new(
        b"/no-such-dir-942",
        None,
        Vec::new(),
        alloc::vec![Box::new(Fixed(alloc::vec![b"extra-one ".to_vec()]))],
    );
    let found = ask(&engine, b"ec", b"ec");
    assert_eq!(found.first(), Some(&b"echo ".to_vec()));
    assert_eq!(found.last(), Some(&b"extra-one ".to_vec()));
    let guard = testutil::scratch("engine-extra-arg");
    let engine = Engine::new(
        b"/no-such-dir-942",
        Some(&pinned(&guard)),
        Vec::new(),
        alloc::vec![Box::new(Fixed(alloc::vec![b"extra-one ".to_vec()]))],
    );
    assert_eq!(
        ask(&engine, b"unknowncmd ", b""),
        alloc::vec![b"extra-one ".to_vec()]
    );
}
