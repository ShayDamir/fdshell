#![allow(clippy::unwrap_used)]

use alloc::boxed::Box;
use alloc::ffi::CString;
use alloc::format;
use alloc::rc::Rc;
use alloc::vec::Vec;
use std::os::unix::fs::PermissionsExt;

use sys::LocalFd;
use sys::PinnedFd;
use sys::ShortCStr;
use sys::fcntl::O_DIRECTORY;

use super::Engine;
use crate::completion::Provider;
use crate::completion::budget::{MAX_CANDIDATES, MAX_SPEC_BYTES};
use crate::completion::captured::Captured;
use crate::completion::companion::lazy::LazyCompanion;
use crate::completion::companion::{Companion, CompanionHandle, wire};
use crate::completion::decide;
use crate::completion::external::MAX_ANSWER_BYTES;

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

fn captured(bytes: &[u8]) -> Captured {
    Captured::new(PinnedFd::new(3).unwrap(), bytes)
}

fn captured_many(prefix: &str, count: usize) -> Captured {
    let mut input = Vec::new();
    for i in 0..count {
        input.extend_from_slice(format!("{prefix}{i:03}\n").as_bytes());
    }
    captured(&input)
}

fn fake_companion(candidates: Vec<Vec<u8>>) -> (Companion, LocalFd) {
    let (shell, peer) = sys::net::socketpair().unwrap();
    let response = wire::response::encode_response(&candidates).unwrap();
    peer.write_all(&response).unwrap();
    (Companion::new(shell).unwrap(), peer)
}

fn bare_engine(history_entries: &[&str]) -> Engine {
    Engine::new(
        b"/no-such-dir-942",
        None,
        history(history_entries),
        b"",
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
        b"",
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
        b"",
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
        b"",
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
    let engine = Engine::new(b"", Some(&pinned(&guard)), Vec::new(), b"", Vec::new());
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
        b"",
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
        b"",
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
        b"",
        alloc::vec![Box::new(Fixed(alloc::vec![b"extra-one ".to_vec()]))],
    );
    assert_eq!(
        ask(&engine, b"unknowncmd ", b""),
        alloc::vec![b"extra-one ".to_vec()]
    );
}

#[test]
fn a_captured_answer_merges_after_history_in_command_position() {
    let engine = Engine::new(
        b"/no-such-dir-942",
        None,
        history(&["quuxone a"]),
        b"",
        alloc::vec![Box::new(captured(b"captured-one\n"))],
    );
    assert_eq!(
        ask(&engine, b"quux", b"quux"),
        alloc::vec![b"quuxone ".to_vec(), b"captured-one".to_vec()]
    );
}

#[test]
fn a_captured_answer_merges_after_the_spec_answer_in_argument_position() {
    let guard = testutil::scratch("engine-captured-arg");
    let engine = Engine::new(
        b"/no-such-dir-942",
        Some(&pinned(&guard)),
        Vec::new(),
        b"",
        alloc::vec![Box::new(captured(b"captured-seal\n"))],
    );
    assert_eq!(
        ask(&engine, b"memfd --seal S", b"S"),
        alloc::vec![
            b"SHRINK ".to_vec(),
            b"SEAL ".to_vec(),
            b"captured-seal".to_vec()
        ]
    );
}

#[test]
fn a_captured_answer_keeps_its_place_behind_history_even_when_it_sorts_first() {
    // Providers rank their own answers; the engine does not re-rank
    // rendered answers, so `aaa` stays behind the history answer.
    let engine = Engine::new(
        b"/no-such-dir-942",
        None,
        history(&["quuxone a"]),
        b"",
        alloc::vec![Box::new(captured(b"aaa\n"))],
    );
    assert_eq!(
        ask(&engine, b"quux", b"quux"),
        alloc::vec![b"quuxone ".to_vec(), b"aaa".to_vec()]
    );
}

#[test]
fn a_captured_duplicate_keeps_the_inshell_occurrence_first() {
    let engine = Engine::new(
        b"/no-such-dir-942",
        None,
        history(&["quuxone a"]),
        b"",
        alloc::vec![Box::new(captured(b"quuxone \nzzz\n"))],
    );
    assert_eq!(
        ask(&engine, b"quux", b"quux"),
        alloc::vec![b"quuxone ".to_vec(), b"zzz".to_vec()]
    );
}

#[test]
fn two_captured_extras_share_one_cap_after_all_sources_answer() {
    let engine = Engine::new(
        b"/no-such-dir-942",
        None,
        Vec::new(),
        b"",
        alloc::vec![
            Box::new(captured_many("a", 80)),
            Box::new(captured_many("b", 80)),
        ],
    );
    let found = ask(&engine, b"zzz", b"zzz");
    assert_eq!(found.len(), MAX_CANDIDATES);
    assert_eq!(found.first(), Some(&b"a000".to_vec()));
    assert_eq!(found.get(79), Some(&b"a079".to_vec()));
    assert_eq!(found.get(80), Some(&b"b000".to_vec()));
    assert_eq!(found.last(), Some(&b"b019".to_vec()));
}

#[test]
fn an_over_cap_captured_answer_leaves_the_inshell_answer_alone() {
    let input = alloc::vec![b'a'; MAX_ANSWER_BYTES + 1];
    let engine = Engine::new(
        b"/no-such-dir-942",
        None,
        history(&["quuxone a"]),
        b"",
        alloc::vec![Box::new(captured(&input))],
    );
    assert_eq!(
        ask(&engine, b"quux", b"quux"),
        alloc::vec![b"quuxone ".to_vec()]
    );
}

#[test]
fn a_companion_answer_merges_after_history() {
    let (shell, _peer) = fake_companion(alloc::vec![b"comp-one".to_vec(), b"comp-two".to_vec()]);
    let engine = Engine::new(
        b"/no-such-dir-942",
        None,
        history(&["quuxone a"]),
        b"",
        alloc::vec![Box::new(shell)],
    );
    assert_eq!(
        ask(&engine, b"quux", b"quux"),
        alloc::vec![
            b"quuxone ".to_vec(),
            b"comp-one".to_vec(),
            b"comp-two".to_vec()
        ]
    );
}

#[test]
fn a_single_companion_candidate_inserts_through_decide() {
    let (shell, _peer) = fake_companion(alloc::vec![b"only".to_vec()]);
    let engine = Engine::new(
        b"/no-such-dir-942",
        None,
        Vec::new(),
        b"",
        alloc::vec![Box::new(shell)],
    );
    assert!(matches!(
        decide(&engine, b"zzz", 3, b"zzz", None, 80),
        crate::completion::Decision::Insert(t) if t == b"only"
    ));
}

#[test]
fn a_closed_companion_peer_leaves_the_inshell_answer_alone() {
    let (shell, peer) = sys::net::socketpair().unwrap();
    drop(peer);
    let engine = Engine::new(
        b"/no-such-dir-942",
        None,
        history(&["quuxone a"]),
        b"",
        alloc::vec![Box::new(Companion::new(shell).unwrap())],
    );
    assert_eq!(
        ask(&engine, b"quux", b"quux"),
        alloc::vec![b"quuxone ".to_vec()]
    );
}

#[test]
fn a_malformed_companion_frame_leaves_the_inshell_answer_alone() {
    let (shell, _peer) = sys::net::socketpair().unwrap();
    // Bad version, as the companion's own malformed-frame row pins.
    _peer.write_all(&[0, 0, 0, 5, 2, 0, 0, 0, 0]).unwrap();
    let engine = Engine::new(
        b"/no-such-dir-942",
        None,
        history(&["quuxone a"]),
        b"",
        alloc::vec![Box::new(Companion::new(shell).unwrap())],
    );
    assert_eq!(
        ask(&engine, b"quux", b"quux"),
        alloc::vec![b"quuxone ".to_vec()]
    );
}

#[test]
fn an_unset_lazy_companion_is_identical_to_no_extra() {
    let guard = testutil::scratch("engine-lazy-unset");
    let with_extra = Engine::new(
        b"/no-such-dir-942",
        Some(&pinned(&guard)),
        history(&["quuxone a"]),
        b"",
        alloc::vec![Box::new(LazyCompanion::new(
            Rc::new(CompanionHandle::new()),
            None,
            None,
        ))],
    );
    let plain = Engine::new(
        b"/no-such-dir-942",
        Some(&pinned(&guard)),
        history(&["quuxone a"]),
        b"",
        Vec::new(),
    );
    assert_eq!(
        ask(&with_extra, b"quux", b"quux"),
        ask(&plain, b"quux", b"quux")
    );
    assert_eq!(
        ask(&with_extra, b"memfd --seal S", b"S"),
        ask(&plain, b"memfd --seal S", b"S")
    );
    assert_eq!(
        ask(&plain, b"memfd --seal S", b"S"),
        alloc::vec![b"SHRINK ".to_vec(), b"SEAL ".to_vec()]
    );
}

#[test]
fn a_failed_launch_lazy_companion_is_identical_to_no_extra() {
    let bad: ShortCStr = c"/nonexistent/fdshell-companion".into();
    let with_extra = Engine::new(
        b"/no-such-dir-942",
        None,
        history(&["quuxone a"]),
        b"",
        alloc::vec![Box::new(LazyCompanion::new(
            Rc::new(CompanionHandle::new()),
            Some(bad),
            None,
        ))],
    );
    let plain = bare_engine(&["quuxone a"]);
    assert_eq!(
        ask(&with_extra, b"quux", b"quux"),
        ask(&plain, b"quux", b"quux")
    );
    assert_eq!(
        ask(&with_extra, b"quux", b"quux"),
        alloc::vec![b"quuxone ".to_vec()]
    );
}

const DEMO_SPEC: &[u8] =
    b"command=demo\npositional=file\nflag=-o|--output;arg=values:ONE,TWO;required;single_use\nflag=--data;arg=file;required;no_file\nflag=-h|--help\n";

#[test]
fn a_decorator_spec_answers_through_the_engine() {
    let guard = testutil::scratch("engine-external-spec");
    std::fs::write(guard.join("alpha"), b"").unwrap();
    let engine = Engine::new(
        b"/no-such-dir-942",
        Some(&pinned(&guard)),
        Vec::new(),
        DEMO_SPEC,
        Vec::new(),
    );
    assert_eq!(
        ask(&engine, b"demo --o", b"--o"),
        alloc::vec![b"--output ".to_vec()]
    );
    assert_eq!(
        ask(&engine, b"demo --output ON", b"ON"),
        alloc::vec![b"ONE ".to_vec()]
    );
    assert_eq!(
        ask(&engine, b"demo --output ONE al", b"al"),
        alloc::vec![b"alpha ".to_vec()]
    );
}

#[test]
fn a_builtin_spec_beats_an_external_one_through_the_engine() {
    let guard = testutil::scratch("engine-builtin-beats-external");
    std::fs::write(guard.join("alpha"), b"").unwrap();
    let engine = Engine::new(
        b"/no-such-dir-942",
        Some(&pinned(&guard)),
        Vec::new(),
        b"command=ls\npositional=free\n",
        Vec::new(),
    );
    // The builtin `ls` positional is `File`; the external `Free`
    // would answer nothing for `al`.
    assert_eq!(
        ask(&engine, b"ls al", b"al"),
        alloc::vec![b"alpha ".to_vec()]
    );
}

#[test]
fn a_nospec_builtin_blocks_an_external_spec_through_the_engine() {
    let guard = testutil::scratch("engine-nospec-blocks-external");
    std::fs::write(guard.join("alpha"), b"").unwrap();
    let engine = Engine::new(
        b"/no-such-dir-942",
        Some(&pinned(&guard)),
        Vec::new(),
        b"command=help\npositional=free\n",
        Vec::new(),
    );
    // `help` is a `NoSpec` builtin: the external spec is not
    // consulted, so the file fallback answers `alpha`.
    assert_eq!(
        ask(&engine, b"help al", b"al"),
        alloc::vec![b"alpha ".to_vec()]
    );
}

#[test]
fn a_malformed_external_spec_falls_back_to_files_through_the_engine() {
    let guard = testutil::scratch("engine-malformed-external");
    std::fs::write(guard.join("alpha"), b"").unwrap();
    let engine = Engine::new(
        b"/no-such-dir-942",
        Some(&pinned(&guard)),
        Vec::new(),
        b"command=demo\npositional=glob\n",
        Vec::new(),
    );
    assert_eq!(
        ask(&engine, b"demo al", b"al"),
        alloc::vec![b"alpha ".to_vec()]
    );
}

#[test]
fn an_over_cap_external_spec_falls_back_to_files_through_the_engine() {
    let guard = testutil::scratch("engine-overcap-external");
    std::fs::write(guard.join("alpha"), b"").unwrap();
    let mut input = DEMO_SPEC.to_vec();
    input.resize(MAX_SPEC_BYTES + 1, b'#');
    let engine = Engine::new(
        b"/no-such-dir-942",
        Some(&pinned(&guard)),
        Vec::new(),
        &input,
        Vec::new(),
    );
    assert_eq!(
        ask(&engine, b"demo al", b"al"),
        alloc::vec![b"alpha ".to_vec()]
    );
}
