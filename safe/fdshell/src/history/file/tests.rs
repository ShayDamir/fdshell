#![allow(clippy::unwrap_used)]

use alloc::collections::VecDeque;
use alloc::sync::Arc;
use alloc::{vec, vec::Vec};

use sys::ShortCStr;
use sys::fcntl::{O_APPEND, O_CREAT, O_TRUNC, O_WRONLY};

use super::{Bound, flags, payload, should_write, to_write};
use crate::history::policy::{control, record};

/// The reading's rules, kept apart from the syscall so they stay pinnable in-process: one
/// entry per line, in the order the file holds them (the order they were submitted), a line
/// the file left empty is no entry, and the bound drops the oldest end. All measured
/// (bash 5.3.9, this host, 2026-11-25).
fn entries_of(text: &[u8], bound: &Bound) -> VecDeque<ShortCStr> {
    super::entries(Arc::new(text.to_vec()), bound)
}

#[test]
fn one_entry_per_line_oldest_first() {
    let text = b"echo one\necho two\necho three\n";
    let seeded = entries_of(text, &Bound::All);
    assert_eq!(
        deque_bytes_of(&seeded),
        vec![
            b"echo one".to_vec(),
            b"echo two".to_vec(),
            b"echo three".to_vec()
        ]
    );
    let bounded = entries_of(text, &Bound::Keep(2));
    assert_eq!(
        deque_bytes_of(&bounded),
        vec![b"echo two".to_vec(), b"echo three".to_vec()]
    );
    assert_eq!(
        deque_bytes_of(&entries_of(b"a\n\n\nb\n", &Bound::All)),
        vec![b"a".to_vec(), b"b".to_vec()]
    );
    assert!(entries_of(b"", &Bound::All).is_empty());
    // A final line with no newline is still an entry.
    assert_eq!(
        deque_bytes_of(&entries_of(b"a\nb", &Bound::All)),
        vec![b"a".to_vec(), b"b".to_vec()]
    );
}

#[test]
fn a_long_line_does_not_swallow_the_next_one() {
    let long = b"1234567890123456789012345678901"; // 31 bytes
    let mut text = long.to_vec();
    text.extend_from_slice(b"\nshort\n");
    assert_eq!(
        deque_bytes_of(&entries_of(&text, &Bound::All)),
        vec![long.to_vec(), b"short".to_vec()]
    );
    // The bound still drops the oldest end over a long line.
    assert_eq!(
        deque_bytes_of(&entries_of(&text, &Bound::Keep(1))),
        vec![b"short".to_vec()]
    );
}

#[test]
fn a_nul_in_one_line_drops_only_that_line() {
    assert_eq!(
        deque_bytes_of(&entries_of(b"bad\0line\ngood\n", &Bound::All)),
        vec![b"good".to_vec()]
    );
    assert_eq!(
        deque_bytes_of(&entries_of(b"good\nbad\0line\n", &Bound::All)),
        vec![b"good".to_vec()]
    );
}

/// The default (`histappend` off) **replaces** the file's content with the whole list —
/// measured, a pre-populated file came back holding only this session's commands.
#[test]
fn the_default_replaces_the_content() {
    let entries = VecDeque::from(words_of(&[c"seed", c"echo a", c"echo b"]));
    assert_eq!(
        bytes_of(&to_write(false, &entries, 1)),
        vec![b"seed".to_vec(), b"echo a".to_vec(), b"echo b".to_vec()]
    );
}

/// With `histappend` on, the file keeps its own content and only the entries added during
/// this session are appended — measured on a pre-populated file, and on a `HISTFILE` assigned
/// mid-session, where every entry is new.
#[test]
fn histappend_appends_only_this_sessions_entries() {
    let entries = VecDeque::from(words_of(&[c"seed", c"echo a", c"echo b"]));
    assert_eq!(
        bytes_of(&to_write(true, &entries, 1)),
        vec![b"echo a".to_vec(), b"echo b".to_vec()]
    );
    assert_eq!(
        bytes_of(&to_write(true, &entries, 0)),
        deque_bytes_of(&entries)
    );
    assert!(to_write(true, &entries, 9).is_empty());
}

/// Whether the write touches the filesystem at all, both rules measured: the default leaves a
/// file whose name it did not know at startup **alone**, and nothing to write means no syscall
/// — bash created no file when it had recorded nothing at all (`HISTSIZE=0`).
#[test]
fn a_file_it_did_not_know_at_startup_stays_and_nothing_to_write_stays_untouched() {
    let entries = words_of(&[c"echo a"]);
    assert!(!should_write(false, false, &entries));
    assert!(should_write(false, true, &entries));
    assert!(!should_write(false, true, &[]));
    assert!(!should_write(false, false, &[]));
    assert!(should_write(true, false, &entries));
    assert!(should_write(true, true, &entries));
    assert!(!should_write(true, true, &[]));
}

/// The payload is every entry **verbatim** plus the newline every measurement shows on every
/// line, capped to the newest `cap` of them; a cap of `0` answers nothing and no cap keeps
/// everything.
#[test]
fn every_entry_line_ends_with_a_newline_and_the_cap_keeps_the_newest() {
    let entries = words_of(&[c"echo one", c"echo two", c"echo three"]);
    assert_eq!(
        payload(&Bound::All, &entries),
        b"echo one\necho two\necho three\n".to_vec()
    );
    assert_eq!(
        payload(&Bound::Keep(2), &entries),
        b"echo two\necho three\n".to_vec()
    );
    assert_eq!(payload(&Bound::Keep(0), &entries), Vec::<u8>::new());
    assert_eq!(
        payload(&Bound::All, &words_of(&[c"echo one", c"multi\nline"])),
        b"echo one\nmulti\nline\n".to_vec()
    );
}

/// The open flags the two write shapes get, both measured (`histappend` appends, the default
/// truncates), and the mode bash gives a file it creates — `0600`, while an existing file keeps
/// its own mode (also measured, and pinned by a pty row).
#[test]
fn histappend_appends_and_the_default_truncates() {
    assert_eq!(flags(true), O_WRONLY + O_CREAT + O_APPEND);
    assert_eq!(flags(false), O_WRONLY + O_CREAT + O_TRUNC);
    assert_eq!(super::MODE, 0o600);
}

/// The policy answers through this layer too: the dedup default is "record", and `ignoreboth`
/// is both flags at once (measured).
#[test]
fn the_policy_answers_through_the_file_layer_too() {
    let entries = VecDeque::from(words_of(&[c"a"]));
    assert!(record(&control(None), &entries, &word(c"a")));
    let both = control(Some(&word(c"ignoreboth")));
    assert!(!record(&both, &entries, &word(c"a")));
    assert!(!record(&both, &VecDeque::new(), &word(c" ls")));
}

fn word(literal: &'static core::ffi::CStr) -> ShortCStr {
    ShortCStr::from(literal)
}

fn words_of(words: &[&'static core::ffi::CStr]) -> Vec<ShortCStr> {
    words.iter().map(|word| ShortCStr::from(*word)).collect()
}

fn bytes_of(entries: &[ShortCStr]) -> Vec<Vec<u8>> {
    entries
        .iter()
        .map(|entry| entry.as_bytes().unwrap().to_vec())
        .collect()
}

fn deque_bytes_of(entries: &VecDeque<ShortCStr>) -> Vec<Vec<u8>> {
    entries
        .iter()
        .map(|entry| entry.as_bytes().unwrap().to_vec())
        .collect()
}
