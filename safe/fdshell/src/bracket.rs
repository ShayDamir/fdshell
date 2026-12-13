// mutants: -C --lib -- -E 'test(/^bracket::/) | test(/^tests::bracket::/)'

//! The `[[ … ]]` conditional command: the body reaches this module as raw
//! bytes — the statement layer made it opaque (LESSONS.md `#351`, the `((expr))`
//! model) — and it runs its own lex → parse → eval pipeline in the shell's
//! process, with the `test` primaries and the `case` pattern surface behind it.

mod eval;
mod expand;
mod lex;
mod parse;

use crate::error::cmd::CmdError;
use error_stack::Report;
use hashbrown::HashMap;
use sys::ExportedFd;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::state::ShellState;

/// Evaluate one `[[ … ]]` body: `true` when the expression holds, `false` when
/// it does not. A malformed expression is a `CmdError` the caller reports.
pub(crate) fn run(body: &[u8], cell: &ForkCell<ShellState>) -> Result<bool, Report<CmdError>> {
    let items = lex::lex(body)?;
    let ast = parse::parse(&items)?;
    // One substitution cache for the whole body, as `case` keeps its own.
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    eval::eval(&ast, &items, &mut cache, cell)
}

#[cfg(test)]
mod tests;
