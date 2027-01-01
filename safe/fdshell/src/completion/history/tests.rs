#![allow(clippy::unwrap_used)]

use alloc::format;
use alloc::sync::Arc;
use alloc::vec::Vec;

use sys::ShortCStr;

use super::History;
use crate::completion::Provider;
use crate::completion::budget::MAX_CANDIDATES;

fn history(entries: &[&str]) -> History {
    History::new(
        entries
            .iter()
            .map(|entry| ShortCStr::from_slice(entry.as_bytes()).unwrap())
            .collect(),
    )
}

fn ask(provider: &History, buffer: &[u8], cursor: usize, word: &[u8]) -> Vec<Vec<u8>> {
    provider.candidates(buffer, cursor, word)
}

fn at_end(provider: &History, buffer: &[u8], word: &[u8]) -> Vec<Vec<u8>> {
    ask(provider, buffer, buffer.len(), word)
}

#[test]
fn first_word_completion_prefers_the_frequent_word() {
    let provider = history(&["git status", "ls -la", "git log"]);
    assert_eq!(
        at_end(&provider, b"gi", b"gi"),
        alloc::vec![b"git ".to_vec()]
    );
    assert_eq!(
        at_end(&provider, b"", b""),
        alloc::vec![b"git ".to_vec(), b"ls ".to_vec()]
    );
}

#[test]
fn frequency_beats_recency_within_a_tier() {
    let provider = history(&["gim one", "git two", "git three"]);
    assert_eq!(
        at_end(&provider, b"gi", b"gi"),
        alloc::vec![b"git ".to_vec(), b"gim ".to_vec()]
    );
}

#[test]
fn an_older_prefix_beats_a_newer_fuzzy_however_frequent() {
    let provider = history(&["git x", "gxi a", "gxi b", "gxi c"]);
    assert_eq!(
        at_end(&provider, b"gi", b"gi"),
        alloc::vec![b"git ".to_vec(), b"gxi ".to_vec()]
    );
}

#[test]
fn recency_breaks_frequency_ties() {
    let provider = history(&["gist a", "git b"]);
    assert_eq!(
        at_end(&provider, b"gi", b"gi"),
        alloc::vec![b"git ".to_vec(), b"gist ".to_vec()]
    );
    let provider = history(&["git a", "gist b"]);
    assert_eq!(
        at_end(&provider, b"gi", b"gi"),
        alloc::vec![b"gist ".to_vec(), b"git ".to_vec()]
    );
}

#[test]
fn full_ties_keep_first_occurrence_order() {
    // Same entry, same frequency and recency: first occurrence wins.
    let provider = history(&["git beta alpha"]);
    assert_eq!(
        at_end(&provider, b"git ", b""),
        alloc::vec![b"beta ".to_vec(), b"alpha ".to_vec()]
    );
}

#[test]
fn a_repeat_inside_one_line_counts_twice() {
    let provider = history(&["git dup dup", "git other"]);
    assert_eq!(
        at_end(&provider, b"git ", b""),
        alloc::vec![b"dup ".to_vec(), b"other ".to_vec()]
    );
}

#[test]
fn frequency_is_counted_across_entries() {
    let provider = history(&["freq a", "freq b", "freq c", "once d"]);
    assert_eq!(
        at_end(&provider, b"", b""),
        alloc::vec![b"freq ".to_vec(), b"once ".to_vec()]
    );
}

#[test]
fn argument_position_only_from_the_preceding_command() {
    let provider = history(&[
        "git checkout main",
        "git cherry-pick x",
        "ls checkout y",
        "git status",
    ]);
    // Recency breaks the frequency tie: cherry-pick's entry is newer.
    assert_eq!(
        at_end(&provider, b"git che", b"che"),
        alloc::vec![b"cherry-pick ".to_vec(), b"checkout ".to_vec()]
    );
    // Every word after `git`, recency first; same-entry ties keep
    // first-occurrence order (cherry-pick before x, checkout before main).
    assert_eq!(
        at_end(&provider, b"git ", b""),
        alloc::vec![
            b"status ".to_vec(),
            b"cherry-pick ".to_vec(),
            b"x ".to_vec(),
            b"checkout ".to_vec(),
            b"main ".to_vec()
        ]
    );
    assert!(at_end(&provider, b"svn che", b"che").is_empty());
    assert!(at_end(&provider, b"Git che", b"che").is_empty());
}

#[test]
fn candidates_are_single_words_never_whole_lines() {
    let provider = history(&["git status -sb"]);
    assert_eq!(
        at_end(&provider, b"git", b"git"),
        alloc::vec![b"git ".to_vec()]
    );
    assert_eq!(
        at_end(&provider, b"git st", b"st"),
        alloc::vec![b"status ".to_vec()]
    );
}

#[test]
fn the_scan_window_keeps_only_the_newest_entries() {
    let entries: Vec<ShortCStr> = (0..1001)
        .map(|i| ShortCStr::from_slice(format!("cmd{i:04} arg").as_bytes()).unwrap())
        .collect();
    let provider = History::new(entries);
    assert!(at_end(&provider, b"cmd0000", b"cmd0000").is_empty());
    assert_eq!(
        at_end(&provider, b"cmd0001", b"cmd0001"),
        alloc::vec![b"cmd0001 ".to_vec()]
    );
    let entries: Vec<ShortCStr> = (0..1000)
        .map(|i| ShortCStr::from_slice(format!("cmd{i:04} arg").as_bytes()).unwrap())
        .collect();
    let provider = History::new(entries);
    assert_eq!(
        at_end(&provider, b"cmd0000", b"cmd0000"),
        alloc::vec![b"cmd0000 ".to_vec()]
    );
}

#[test]
fn the_answer_is_capped_at_max_candidates() {
    let entries: Vec<ShortCStr> = (0..120)
        .map(|i| ShortCStr::from_slice(format!("w{i:03} arg").as_bytes()).unwrap())
        .collect();
    let found = at_end(&History::new(entries), b"", b"");
    assert_eq!(found.len(), MAX_CANDIDATES);
    assert_eq!(found.first(), Some(&b"w119 ".to_vec()));
    assert_eq!(found.last(), Some(&b"w020 ".to_vec()));
}

#[test]
fn empty_history_and_blank_entries_answer_nothing() {
    let provider = history(&[]);
    assert!(at_end(&provider, b"gi", b"gi").is_empty());
    assert!(at_end(&provider, b"git ", b"").is_empty());
    let provider = history(&["", "   ", "git status"]);
    assert_eq!(at_end(&provider, b"", b""), alloc::vec![b"git ".to_vec()]);
    assert_eq!(
        at_end(&provider, b"git ", b""),
        alloc::vec![b"status ".to_vec()]
    );
}

#[test]
fn tab_separated_entries_split_like_spaces() {
    let provider = history(&["git\tstatus"]);
    assert_eq!(
        at_end(&provider, b"git st", b"st"),
        alloc::vec![b"status ".to_vec()]
    );
}

#[test]
fn bytes_behind_the_cursor_do_not_change_position() {
    let provider = history(&["git status", "git log"]);
    // Cursor after `git` is command position; after `git ` is argument
    // position with the empty word; the bytes behind either do not matter.
    assert_eq!(
        ask(&provider, b"git status", 3, b"git"),
        alloc::vec![b"git ".to_vec()]
    );
    assert_eq!(
        ask(&provider, b"git status", 4, b""),
        alloc::vec![b"log ".to_vec(), b"status ".to_vec()]
    );
    assert_eq!(
        ask(&provider, b"git status", 10, b"status"),
        alloc::vec![b"status ".to_vec()]
    );
}

#[test]
fn an_unreadable_entry_is_skipped() {
    let bad = ShortCStr::Arc {
        arc: Arc::new(b"hi".to_vec()),
        offset: 0,
        length: 100,
    };
    let good = ShortCStr::from_slice(b"git status").unwrap();
    let provider = History::new(alloc::vec![bad, good]);
    assert_eq!(
        at_end(&provider, b"gi", b"gi"),
        alloc::vec![b"git ".to_vec()]
    );
}
