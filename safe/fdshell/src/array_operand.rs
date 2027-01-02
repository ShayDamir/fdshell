// mutants: --include-test fdshell --include-test arrays --include-test declare --include-test envvars --include-test local

//! The declaration surfaces' **operand walk** (task #800): the one owner of the
//! `NAME=(w1 w2 …)` region claim at the operand level, and the door every
//! surface's operands come back through.
//!
//! `declare`, `typeset`, `readonly`, `export` and `local` hand their words here
//! and get [`Operand`]s back: a plain `NAME[=value]` word, or a claimed region
//! whose words behind the `=` stop leaking to the builtin as identifiers. The
//! claim is the statement arm's own rule — [`opens`] and [`closes`] over the
//! same borrowed word view ([`crate::parse::array_literal::words`]) — so the
//! builtin and the bare statement cannot drift apart (R6).
//!
//! Two invariants the walk inherits from the word pass it replaces: the mask
//! comes from `args_mask` **by absolute index, never `zip`**, and the whole
//! expansion runs **before** any `ForkCell` borrow (the substitution forks and
//! `assign_origin` reads state).

use alloc::vec::Vec;

use error_stack::Report;
use hashbrown::HashMap;
use sys::fork_cell::ForkCell;
use sys::{ExportedFd, ImportedStr, ScriptText, ShortCStr};

use crate::error::cmd::CmdError;
use crate::parse::array_literal::words::{WordRef, closes, opens, push};
use crate::parse::{ArrayAssign, CommandLine};
use crate::state::ShellState;

mod expand;

pub(crate) use expand::elements;
use expand::scalar;

/// One operand of a declaration surface's list.
pub(crate) enum Operand {
    /// A plain `NAME[=value]` word: the expanded name and its expanded value,
    /// plus whether a trailing `+` marked the append form `NAME+=value`.
    Word(ShortCStr, Option<ImportedStr>, bool),
    /// A `NAME=(…)` region: the name and its expanded elements, in order (R1/R2).
    Array {
        name: ShortCStr,
        elements: Vec<ImportedStr>,
    },
    /// A `%name[=%src]` fd local (task #46): the raw names, `%` included
    /// and unexpanded — `%src` names a descriptor, not a number. Only
    /// `intercept/local` produces this form.
    Fd(ShortCStr, Option<ShortCStr>),
}

impl Operand {
    /// The operand's name: the word's lhs, or the region's `NAME`.
    pub(crate) fn name(&self) -> &ShortCStr {
        let (Self::Word(name, ..) | Self::Array { name, .. } | Self::Fd(name, ..)) = self;
        name
    }
}

/// The word `$_` carries for one operand: a claimed region contributes its
/// **name**, not the whole word (measured: bash's `$_` is `m` after
/// `declare -a m=(1 2)`, `local m=(1 2)` and `export m=(1 2)` alike — R8). A
/// scalar keeps the `NAME=value` convention of #166/#632/#699.
pub(crate) fn consumed_word(operand: &Operand) -> ShortCStr {
    match operand {
        Operand::Word(name, value, append) => crate::exports::named(name, value.as_ref(), *append),
        Operand::Array { name, .. } => name.clone(),
        Operand::Fd(name, None) => name.clone(),
        Operand::Fd(name, Some(source)) => {
            ShortCStr::concat(&[name, &ShortCStr::from(c"="), source])
        }
    }
}

/// The operand list from `from` on: the region claim (R1/R4/R5/R6), then the
/// expansion of every operand — scalars through the word pass's own halves,
/// regions through [`elements`].
pub(crate) fn walk(
    cmdline: &CommandLine,
    from: usize,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<Operand>, Report<CmdError>> {
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    let mut operands = Vec::new();
    let mut i = from;
    while let Some(word) = view(cmdline, i) {
        // R4: a name ending in `+` does not open a claim — `declare -a a+=(7)`
        // keeps today's words; #776 lands the scalar `+=` operator only, the
        // region-append claim stays deferred. R5: a region with no closing
        // `)` word in the list is not claimed either.
        let claimed = opens(&word)
            .filter(|assign| !assign.append)
            .and_then(|mut assign| close(cmdline, i + 1, &mut assign).map(|next| (assign, next)));
        match claimed {
            Some((assign, next)) => {
                let elements = elements(&assign, text, cell)?;
                operands.push(Operand::Array {
                    name: assign.name,
                    elements,
                });
                i = next;
            }
            None => {
                operands.push(scalar(&word, text, &mut cache, cell)?);
                i += 1;
            }
        }
    }
    Ok(operands)
}

/// The region's words behind its opener, absorbed until the closing `)` word
/// (R1/R6). `None` when the list runs out first: an **unclosed** region is not
/// claimed — bash's row is a parse-time syntax error at rc 2 and these surfaces
/// run after parsing succeeded, so raising one here would add a new abort-channel
/// report (R5, pinned as a divergence).
fn close(cmdline: &CommandLine, from: usize, assign: &mut ArrayAssign) -> Option<usize> {
    let mut i = from;
    while let Some(word) = view(cmdline, i) {
        if closes(&word) {
            return Some(i + 1);
        }
        push(assign, &word);
        i += 1;
    }
    None
}

/// One argument as the borrowed word view the predicates read (R6). The mask and
/// spans come from the parallel arrays **by absolute index**; a missing row
/// degrades to the empty slice, the padding rule the word pass already applies.
fn view(cmdline: &CommandLine, i: usize) -> Option<WordRef<'_>> {
    Some(WordRef {
        text: cmdline.args.get(i)?,
        mask: slice_of(&cmdline.args_mask, i),
        spans: slice_of(&cmdline.args_span, i),
        quoted: cmdline.args_quoted.get(i).copied().unwrap_or(false),
    })
}

/// `rows[i]` as a slice, empty past the end.
fn slice_of<T>(rows: &[Vec<T>], i: usize) -> &[T] {
    rows.get(i).map_or(&[], Vec::as_slice)
}

#[cfg(test)]
mod tests;
