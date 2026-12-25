// mutants: -C --lib -C --test -C local -- -E 'test(/^intercept::local::/) | binary(local)'

//! The `local` word pass (task #800): `local`'s own name gate over the raw words,
//! then the shared operand walk.
//!
//! `local` has **no** option parsing, so its words reach the gate raw and `-a`
//! stays a rejected name (the pinned divergence of #699's surface). The gate runs
//! over every raw word **before** the walk expands any of them, which is the
//! ordering today's pins keep: a call `local` rejects takes no substitution
//! side-effect behind the bad word.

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
/// halves.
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
    super::to_local(array_operand::walk(cmdline, 0, text, cell))
}

/// The house gate: a name is non-empty, outside the `%` fd-var namespace (fd
/// scoping is task #46), and not an option word, so `-r`/`-a`/`-n` are rejected
/// as names. `Some` is the offending name.
fn bad_name(word: &ShortCStr) -> Option<ShortCStr> {
    let name = word
        .split_once_byte(b'=')
        .map_or_else(|| word.clone(), |(name, _)| name);
    (name.is_empty() || name.starts_with(b"%") || name.starts_with(b"-")).then_some(name)
}
