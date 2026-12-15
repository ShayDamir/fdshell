// mutants: -C --lib -C --test -C history -- -E 'test(/^intercept::history_cmd::/) | test(/^history::commands::/) | binary(history)'

//! The `history` command's grammar, measured against bash 5.3.20 on this host: a bare
//! `history` lists the whole list, `history n` the last `n` entries with their own numbers,
//! and the flags are `-c` (clear), `-d N` / `-d N-M` (delete, both ends inclusive), `-s
//! WORDS` (one entry), and one of `-a`/`-n`/`-r`/`-w` with an optional file name. Flag
//! letters cluster (`-an` is bash's `cannot use more than one of -anrw`, rc 1), an unknown
//! letter is the invalid-option line plus the usage line (rc 2), and a count word after a
//! flag word is `too many arguments` (rc 2) while a count after `-c` is ignored.
//!
//! One action runs per command, chosen by the precedence the measured rows give (see
//! `words`); the numbers themselves are `spec`'s.

use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};

use crate::error::cmd::history::HistoryError;
use sys::ShortCStr;

use super::spec;
use super::words;
use super::words::Words;

/// What the words ask for.
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(crate) enum Action {
    /// `history [n]`: the whole list, or its last `n` entries.
    List(Option<usize>),
    /// `history -c`.
    Clear,
    /// `history -d N` or `-d N-M`, both ends inclusive; a negative end counts back.
    Delete { start: i64, end: i64 },
    /// `history -s WORDS`: the operands as one entry.
    Push(Vec<ShortCStr>),
    /// `history -a`/`-n`/`-r`/`-w`, with the operand file when one was given.
    File { kind: Kind, path: Option<ShortCStr> },
}

/// Which of the four file flags ran.
#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(crate) enum Kind {
    /// `-w`: write the whole list.
    Write,
    /// `-a`: append this session's lines.
    Append,
    /// `-n`: read the lines the file holds beyond the list.
    ReadNew,
    /// `-r`: read the whole file.
    ReadWhole,
}

/// The words as an action; every failure is a measured message.
pub(crate) fn parse(args: &[ShortCStr]) -> Result<Action, Report<HistoryError>> {
    let mut found = Words::default();
    let mut at = 0;
    while let Some(word) = args.get(at) {
        if is_flag(word) {
            if found.count.is_some() {
                bail!(HistoryError::TooMany);
            }
            at += letters(word, args, at, &mut found)?;
        } else {
            words::operand(&mut found, word)?;
            at += 1;
        }
    }
    words::action(found)
}

/// A word that opens with `-` and is not a bare `-`.
fn is_flag(word: &ShortCStr) -> bool {
    word.starts_with(b"-") && word.len() > 1
}

/// One flag word's letters; `-d` takes the next word and `-s` takes every word after it.
/// Returns how many words the word consumed.
fn letters(
    word: &ShortCStr,
    args: &[ShortCStr],
    at: usize,
    found: &mut Words,
) -> Result<usize, Report<HistoryError>> {
    let bytes = word.as_bytes().change_context(HistoryError::Never)?;
    for flag in bytes.get(1..).unwrap_or(&[]) {
        match flag {
            b'c' => found.clear = true,
            b's' => {
                let rest = args.get(at + 1..).unwrap_or(&[]);
                found.push = Some(rest.to_vec());
                return Ok(1 + rest.len());
            }
            b'd' => {
                found.delete = Some(spec::span(args.get(at + 1), word)?);
                return Ok(2);
            }
            b'a' => found.file = Some((words::first(found, Kind::Append)?, None)),
            b'n' => found.file = Some((words::first(found, Kind::ReadNew)?, None)),
            b'r' => found.file = Some((words::first(found, Kind::ReadWhole)?, None)),
            b'w' => found.file = Some((words::first(found, Kind::Write)?, None)),
            _ => bail!(HistoryError::InvalidOption { flag: word.clone() }),
        }
    }
    Ok(1)
}
