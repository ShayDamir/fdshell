//! The history provider: command words and, after a known command,
//! argument words from previously submitted lines, ranked by the
//! ranking core on per-entry frequency and recency.
//!
//! `ShellState` is the one owner of the history list
//! (`crate::history`); this provider takes the same snapshot shape the
//! editor already receives — a `Vec<ShortCStr>`, oldest first — at
//! construction and never touches `ShellState`, `ForkCell`, or the
//! history module's internals. The editor is rebuilt per prompt and
//! `tty.rs` takes a fresh `history::snapshot` per prompt, so a
//! provider constructed per prompt is fresh by construction: there is
//! no cache, no refresh method, and no mutable state.
//!
//! Entries are split on ASCII whitespace only, keeping word bytes
//! verbatim; candidates are single words, never whole lines. The
//! command gate for argument position is byte-identical and
//! case-sensitive; ranking itself stays case-insensitive.

pub(crate) mod position;

use alloc::vec::Vec;

use sys::ShortCStr;

use super::Provider;
use super::budget::{MAX_CANDIDATES, MAX_HISTORY_ENTRIES, truncate_to};
use super::rank::{Candidate, Signals, rank};

/// Answers from a history snapshot, oldest first, as
/// `history::snapshot` yields it.
pub(crate) struct History {
    entries: Vec<ShortCStr>,
}

impl History {
    pub(crate) fn new(entries: Vec<ShortCStr>) -> Self {
        Self { entries }
    }
}

impl Provider for History {
    fn candidates(&self, buffer: &[u8], cursor: usize, word: &[u8]) -> Vec<Vec<u8>> {
        let preceding = position::preceding(buffer, cursor);
        let mut out: Vec<Vec<u8>> = rank(word, &collect(&self.entries, preceding))
            .iter()
            .map(|candidate| {
                let mut rendered = candidate.to_vec();
                rendered.push(b' ');
                rendered
            })
            .collect();
        truncate_to(&mut out, MAX_CANDIDATES);
        out
    }
}

struct Aggregate<'a> {
    bytes: &'a [u8],
    frequency: usize,
    recency: u64,
}

/// Aggregate the scan window into one candidate per distinct word, in
/// first-occurrence order. `rank` keeps a duplicate's first signals,
/// so aggregation happens here: frequency counts every occurrence
/// (a repeat inside one line counts twice) and recency is the latest
/// occurrence's index in the full snapshot.
fn collect<'a>(entries: &'a [ShortCStr], preceding: &[u8]) -> Vec<Candidate<'a>> {
    let command = position::command(preceding);
    let start = entries.len().saturating_sub(MAX_HISTORY_ENTRIES);
    // `start` saturates at the length, so the range always exists.
    let window = entries.get(start..).unwrap_or(&[]);
    let mut aggregated: Vec<Aggregate<'a>> = Vec::new();
    for (offset, entry) in window.iter().enumerate() {
        let Ok(bytes) = entry.as_bytes() else {
            continue;
        };
        let tokens = words(bytes);
        let Some((first, rest)) = tokens.split_first() else {
            continue;
        };
        match command {
            None => push(&mut aggregated, first, (start + offset) as u64),
            Some(name) if name == *first => {
                for token in rest {
                    push(&mut aggregated, token, (start + offset) as u64);
                }
            }
            Some(_) => {}
        }
    }
    aggregated
        .into_iter()
        .map(|entry| Candidate {
            bytes: entry.bytes,
            signals: Signals {
                frequency: entry.frequency,
                recency: entry.recency,
            },
        })
        .collect()
}

fn push<'a>(aggregated: &mut Vec<Aggregate<'a>>, token: &'a [u8], recency: u64) {
    if let Some(entry) = aggregated.iter_mut().find(|entry| entry.bytes == token) {
        entry.frequency += 1;
        entry.recency = recency;
        return;
    }
    aggregated.push(Aggregate {
        bytes: token,
        frequency: 1,
        recency,
    });
}

fn words(entry: &[u8]) -> Vec<&[u8]> {
    entry
        .split(|byte| byte.is_ascii_whitespace())
        .filter(|word| !word.is_empty())
        .collect()
}

#[cfg(test)]
mod tests;
