// mutants: -C --lib -- -E 'test(/^history::expand::words::/)'

//! The word split and the word designators, measured against bash 5.3.20 on this host
//! (2026-12-05) with a seeded list, one designator per session.
//!
//! Words are whitespace runs of the named text with the source bytes kept: `!3:2` answered
//! `'quoted two'` (a quoted span is one word, printed with its quotes), `!4:1` answered
//! `"d one"`, `!5:1` answered the escape pair whole (`a\ b`), and a multi-word pick joins
//! with **single** spaces even where the source ran had doubles (`!3:*` → `qword 'quoted two'
//! last`). Splitting is asked of the pipeline's own state — the quote, escape and word-break
//! rules the scanner already owns ([`ScanState`], [`crate::bytes::word_break`]) — because the
//! tokenizer is that rule's owner and a second one here would drift; the break set is the
//! tokenizer's, so a lone `;` in an event line is its own word (`!4:*` on
//! `echo aaa; echo bbb` joined `aaa ; echo bbb`, measured 2026-12-05).
//!
//! A single-word pick landing past the end answers the bad-word-specifier failure naming the
//! designator **as typed, colon included** (`!1:9` → `:9`); so does a reversed range
//! (`!1:2-1`), one running past the end (`!1:1-9`), and `!#` on its own word slot
//! (`echo !#:1` — the line up to the `!` holds one word). `^` is word 1, `$` the last word,
//! `*` words 1 to the end, and `n-m` / `n-$` the pair as written; a dash closing nothing
//! answers its left side alone (the scan's tail grammar decides that).

use alloc::vec;
use alloc::vec::Vec;

use error_stack::Report;

use crate::error::cmd::CmdError;
use crate::scan::ScanState;

use super::as_typed;
use super::words::select::{range, word};

/// A bound of a pick: the number as the scanner parsed it (`^` is word 1), or the last word.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Pick {
    Index(usize),
    Last,
}

/// One word designator: what it picks, and its bytes as typed for the failure message.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Item<'a> {
    pub(crate) text: &'a [u8],
    pub(crate) sel: Sel,
}

/// The pick a designator makes: one word, or a range (`to` `None` runs to the end, which is
/// what `*` is). A range whose bounds are out of order or out of the list is a failure, not
/// an empty answer (measured: `!1:2-1`, `!1:1-9`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Sel {
    One(Pick),
    /// A range: the right bound is a number or the last word (`n-$`); `to` `None` runs to the
    /// end, which is what `*` is. A reversed or over-long range is a failure (measured).
    Range(Pick, Option<Pick>),
}

impl Item<'_> {
    /// The text the designator picks out of `words`, joined the way bash joins a multi-word
    /// answer; the failure names the designator exactly as typed.
    pub(crate) fn apply(&self, words: &[&[u8]]) -> Result<Vec<u8>, Report<CmdError>> {
        let picked: Vec<&[u8]> = match &self.sel {
            Sel::One(pick) => vec![word(words, pick).ok_or_else(|| self.bad())?],
            Sel::Range(from, to) => range(words, from, to.as_ref(), self)?,
        };
        Ok(join(&picked))
    }

    /// The bad-word-specifier report, naming this designator's bytes as they were typed.
    fn bad(&self) -> Report<CmdError> {
        match as_typed(self.text) {
            Ok(typed) => Report::new(CmdError::BadWordSpecifier(typed)),
            Err(report) => report,
        }
    }
}

/// The word list of one text, its bytes kept as they stand, walked with the pipeline's own
/// quote state so a quoted span, an escape pair and a substitution stay single words.
pub(crate) fn split(text: &[u8]) -> Vec<&[u8]> {
    let mut state = ScanState::new();
    let mut found: Vec<&[u8]> = Vec::new();
    let mut start: Option<usize> = None;
    let mut at = 0;
    while let Some(&byte) = text.get(at) {
        let bare =
            !state.in_quote && !state.in_single && !state.in_backtick && state.paren_depth == 0;
        let ends_word = bare && crate::bytes::word_break(byte);
        if ends_word {
            close(&mut start, &mut found, text, at);
            metacharacter(&mut found, text, at, byte);
        } else if start.is_none() {
            start = Some(at);
        }
        at = state.advance(text, at);
    }
    close(&mut start, &mut found, text, text.len());
    found
}

/// A break byte that is not whitespace — a `;` say — stands as a word of its own, which is what
/// the measured `!1:2` on `echo aaa; echo bbb` answered (the whitespace breaks only separate).
fn metacharacter<'a>(found: &mut Vec<&'a [u8]>, text: &'a [u8], at: usize, byte: u8) {
    if !byte.is_ascii_whitespace()
        && let Some(at_end) = at.checked_add(1)
        && let Some(run) = text.get(at..at_end)
    {
        found.push(run);
    }
}

/// Close the word open at `at`, if one is open.
fn close<'a>(start: &mut Option<usize>, found: &mut Vec<&'a [u8]>, text: &'a [u8], at: usize) {
    if let Some(from) = start.take()
        && let Some(word) = text.get(from..at)
    {
        found.push(word);
    }
}

/// The picked words, joined by the single space every measured multi-word answer used.
fn join(picked: &[&[u8]]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for (n, picked_word) in picked.iter().enumerate() {
        if n > 0 {
            out.push(b' ');
        }
        out.extend_from_slice(picked_word);
    }
    out
}

mod select;

#[cfg(test)]
mod tests;
