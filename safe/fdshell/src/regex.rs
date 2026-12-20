// mutants: -C --lib -- -E 'test(/^regex::/) | test(/^tests::bracket::/)'

//! The `[[ x =~ pat ]]` ERE engine (task #756): a from-scratch matcher over
//! bytes, because the workspace is `#![no_std]` and carries no regex dependency
//! and bash's `=~` is POSIX ERE through the host's `regcomp`.
//!
//! The shape is the one the measured rows force: **leftmost-longest**, with
//! `BASH_REMATCH`'s groups filled by the thread that produced the longest end
//! (so `(a)*` on `aaa` captures the last iteration, not the first). A Thompson
//! NFA plus a priority thread simulation gives that in linear time — a
//! backtracking first-match engine answers `(a|ab)` with `a`, and an exhaustive
//! longest search is exponential on nested quantifiers.
//!
//! The pattern arrives as the `case` pattern surface's bytes **and their quote
//! mask**, so a quoted byte is data and an unquoted `\X` is the literal `X` —
//! the same rule `==`/`!=` already ride.

mod ast;
mod class;
mod nfa;
mod parse;
mod vm;

use alloc::vec::Vec;
use error_stack::Report;

use crate::error::cmd::CmdError;
use crate::mask::MaskBit;

/// One group's span in the subject: `None` is a group that did not participate,
/// which the reader answers as an empty string (measured: `[[ abc =~ (a)|(c) ]]`
/// fills `BASH_REMATCH` with `a`, `a` and an empty string).
pub(crate) type Hit = Vec<Option<(usize, usize)>>;

/// Match `text` against the extended regular expression `pat`. `Ok(None)` is no
/// match; `Err` is a malformed pattern, the rc-1 family the `[[ ]]` parse errors
/// already live in (bash answers rc 2 — `POSIX_COMPATIBILITY.md` records it).
pub(crate) fn match_ere(
    pat: &[u8],
    mask: &[MaskBit],
    text: &[u8],
) -> Result<Option<Hit>, Report<CmdError>> {
    let (node, groups) = parse::parse(pat, mask)?;
    let prog = nfa::compile(&node, groups)?;
    Ok(vm::run(&prog, pat, text))
}

#[cfg(test)]
mod tests;
