#![allow(clippy::unwrap_used)]

//! Pins for `dedup` and `rank`: tier order, exact-case before signals,
//! frequency then recency, stable ties, first-occurrence dedup.

use alloc::vec;

use super::{Candidate, Signals, dedup, rank};

fn sig(frequency: usize, recency: u64) -> Signals {
    Signals { frequency, recency }
}

fn cand<'a>(bytes: &'a [u8]) -> Candidate<'a> {
    Candidate {
        bytes,
        signals: Signals::default(),
    }
}

fn cand_sig<'a>(bytes: &'a [u8], signals: Signals) -> Candidate<'a> {
    Candidate { bytes, signals }
}

#[test]
fn dedup_keeps_the_first_occurrence() {
    assert_eq!(
        dedup(&[b"git", b"git", b"glow", b"git", b"glow"]),
        vec![&b"git"[..], &b"glow"[..]]
    );
    assert!(dedup(&[]).is_empty());
}

#[test]
fn tier_order_exact_prefix_substring_fuzzy() {
    // Reversed input order, so only the sort can order it: word "gi"
    // gives exact "gi", prefix "git", substring "aggi", fuzzy "gxi".
    let ranked = rank(
        b"gi",
        &[cand(b"gxi"), cand(b"aggi"), cand(b"gi"), cand(b"git")],
    );
    assert_eq!(
        ranked,
        vec![&b"gi"[..], &b"git"[..], &b"aggi"[..], &b"gxi"[..]]
    );
}

#[test]
fn exact_case_outranks_signals_within_a_tier() {
    let ranked = rank(
        b"gi",
        &[cand_sig(b"GIT", sig(100, 100)), cand_sig(b"git", sig(1, 1))],
    );
    assert_eq!(ranked, vec![&b"git"[..], &b"GIT"[..]]);
}

#[test]
fn frequency_beats_recency_only_within_a_tier() {
    // Older prefix beats newer fuzzy, however large the fuzzy's signals.
    let ranked = rank(
        b"gi",
        &[cand_sig(b"gxi", sig(100, 100)), cand_sig(b"git", sig(1, 1))],
    );
    assert_eq!(ranked, vec![&b"git"[..], &b"gxi"[..]]);
}

#[test]
fn frequency_then_recency_break_ties() {
    let ranked = rank(
        b"gi",
        &[
            cand_sig(b"gist", sig(1, 10)),
            cand_sig(b"git", sig(2, 1)),
            cand_sig(b"gimmick", sig(1, 20)),
        ],
    );
    assert_eq!(ranked, vec![&b"git"[..], &b"gimmick"[..], &b"gist"[..]]);
}

#[test]
fn full_ties_keep_input_order() {
    let ranked = rank(b"gi", &[cand(b"gimmick"), cand(b"git"), cand(b"gist")]);
    assert_eq!(ranked, vec![&b"gimmick"[..], &b"git"[..], &b"gist"[..]]);
}

#[test]
fn dedup_in_rank_keeps_first_signals() {
    // The second "git" has far better signals, but is discarded entirely.
    let ranked = rank(
        b"gi",
        &[
            cand_sig(b"git", sig(1, 1)),
            cand_sig(b"gist", sig(5, 5)),
            cand_sig(b"git", sig(100, 100)),
        ],
    );
    assert_eq!(ranked, vec![&b"gist"[..], &b"git"[..]]);
}

#[test]
fn non_matches_are_filtered_and_defaults_rank_by_tier_only() {
    let ranked = rank(b"gi", &[cand(b"zzz"), cand(b"gxi"), cand(b"git")]);
    assert_eq!(ranked, vec![&b"git"[..], &b"gxi"[..]]);
    assert!(rank(b"gi", &[]).is_empty());
}
