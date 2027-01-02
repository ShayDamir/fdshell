// mutants: --include-test fdshell --include-test local

//! The `local` word pass (task #800): `local`'s own name gate over the raw words,
//! then the shared operand walk.
//!
//! `local` has **no** option parsing, so its words reach the gate raw and `-a`
//! stays a rejected name (the pinned divergence of #699's surface). The gate runs
//! over every raw word **before** the walk expands any of them, which is the
//! ordering today's pins keep: a call `local` rejects takes no substitution
//! side-effect behind the bad word.
//!
//! `%name` operands (task #46) do not go through the walk: expanding a
//! `%name=%src` word would turn `%src` into a number, and the binding needs
//! the source's descriptor. They are read raw, one word at a time.

use alloc::vec::Vec;
use error_stack::{Report, bail};
use sys::fork_cell::ForkCell;
use sys::{ScriptText, ShortCStr};

use crate::array_operand::{self, Operand};
use crate::error::cmd::local::LocalError;
use crate::parse::CommandLine;
use crate::state::ShellState;

/// `local`'s operand list: the name gate first, then the walk — which claims a
/// `NAME=(…)` region as one operand and expands every plain word with the shared
/// halves. A list holding a `%name` operand is built word by word instead, so
/// the fd names stay raw.
pub(super) fn operands(
    cmdline: &CommandLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<Operand>, Report<LocalError>> {
    for word in &cmdline.args {
        if let Some(name) = bad_name(word) {
            bail!(LocalError::BadName { name });
        }
    }
    if cmdline.args.iter().any(is_fd_word) {
        return fd_operands(cmdline, text, cell);
    }
    super::to_local(array_operand::walk(cmdline, 0, text, cell))
}

/// Build the operand list for a call holding `%name` words: fd words raw,
/// every other word through the shared walk on a one-word view of its row.
fn fd_operands(
    cmdline: &CommandLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<Operand>, Report<LocalError>> {
    let mut out = Vec::new();
    for i in 0..cmdline.args.len() {
        let Some(word) = cmdline.args.get(i) else {
            break;
        };
        if is_fd_word(word) {
            out.push(fd_operand(word));
        } else {
            out.extend(super::to_local(array_operand::walk(
                &one_word(cmdline, i),
                0,
                text,
                cell,
            ))?);
        }
    }
    Ok(out)
}

/// A `%name` operand, raw: the destination and, for `%name=%src`, the
/// source, both with their `%`. Validation is `apply`'s, so a bad name
/// reports and keeps going like the other rejected operands.
fn fd_operand(word: &ShortCStr) -> Operand {
    let (name, source) = match word.split_once_byte(b'=') {
        Some((name, source)) => (name, Some(source)),
        None => (word.clone(), None),
    };
    Operand::Fd(name, source)
}

/// `cmdline` reduced to its `i`-th row, so the shared walk expands that one
/// word with its own mask and spans.
fn one_word(cmdline: &CommandLine, i: usize) -> CommandLine {
    let mut single = cmdline.clone();
    single.args = cmdline
        .args
        .get(i)
        .map(|word| alloc::vec![word.clone()])
        .unwrap_or_default();
    single.args_mask = cmdline
        .args_mask
        .get(i)
        .map(|mask| alloc::vec![mask.clone()])
        .unwrap_or_default();
    single.args_span = cmdline
        .args_span
        .get(i)
        .map(|span| alloc::vec![span.clone()])
        .unwrap_or_default();
    single.args_quoted = cmdline
        .args_quoted
        .get(i)
        .map(|quoted| alloc::vec![*quoted])
        .unwrap_or_default();
    single
}

/// A word whose name part opens with `%`: the fd-local shape.
fn is_fd_word(word: &ShortCStr) -> bool {
    let name = word
        .split_once_byte(b'=')
        .map_or_else(|| word.clone(), |(name, _)| name);
    name.starts_with(b"%") && name.len() > 1
}

/// The house gate: a name is non-empty, `%` alone (or `%=` with no name)
/// carries no name, and not an option word, so `-r`/`-a`/`-n` are rejected
/// as names. `%name` words themselves are task #46's fd locals. `Some` is
/// the offending name.
fn bad_name(word: &ShortCStr) -> Option<ShortCStr> {
    let name = word
        .split_once_byte(b'=')
        .map_or_else(|| word.clone(), |(name, _)| name);
    (name.is_empty() || name.starts_with(b"-") || (name.starts_with(b"%") && name.len() == 1))
        .then_some(name)
}
