// mutants: -C --lib -C --test -C history -- -E 'test(/^intercept::history_cmd::/) | test(/^history::commands::/) | binary(history)'

//! The four file flags of `history` (task #649): the flag's operand file when one was
//! given, `HISTFILE` otherwise, and the measured `HISTFILE: parameter null or not set`
//! answer when the name is unset or empty.

use error_stack::Report;

use crate::error::cmd::history::HistoryError;
use crate::history::commands;
use crate::state::ShellState;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use super::parse;

/// One of the four file flags against `HISTFILE` or the operand file.
pub(crate) fn file(
    cell: &ForkCell<ShellState>,
    kind: parse::Kind,
    path: Option<&ShortCStr>,
) -> Result<(), Report<HistoryError>> {
    let name = match path {
        Some(path) => path.clone(),
        None => commands::histfile_name(cell).ok_or(Report::new(HistoryError::NullHistfile))?,
    };
    match kind {
        parse::Kind::Write => commands::files::write_to(cell, &name, false),
        parse::Kind::Append => commands::files::write_to(cell, &name, true),
        parse::Kind::ReadWhole => commands::files::read_from(cell, &name, false),
        parse::Kind::ReadNew => commands::files::read_from(cell, &name, true),
    }
}
