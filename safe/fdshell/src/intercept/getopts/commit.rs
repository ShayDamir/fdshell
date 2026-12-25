// mutants: -C --lib -C --test -C xtrace -- -E 'test(/^intercept::getopts::/) | binary(xtrace)'

//! Committing one `getopts` call: the counters and the cursor, then `OPTARG`,
//! then the **name** and its status, the diagnostic printed at its own moment.

use error_stack::Report;
use sys::ShortCStr;

use crate::error::cmd::CmdError;
use crate::state::ShellState;

use super::{diagnostic, optstring, scan, vars};

/// Commit one call in bash's measured order (plan §3.1): the counters and the
/// cursor, then `OPTARG`, then the **name** and its status, the diagnostic printed at
/// its own moment. Each arm is one row of the matrix of plan §2, every value measured
/// on bash 5.3.9: a found option names its own character and hands `OPTARG` the
/// argument it took (or unbinds the name); a presentation error is the `diagnostic`
/// row; the end of options answers `?`, an unbound `OPTARG` and status 1.
pub(super) fn commit(
    state: &mut ShellState,
    result: &scan::Scan,
    name: &ShortCStr,
    parsed: &optstring::Optstring,
) -> Result<(), Report<CmdError>> {
    match result {
        scan::Scan::Found {
            ch,
            arg,
            next_index,
            next_char,
        } => {
            state.write_counter(*next_index)?;
            state.optchar = *next_char;
            state.write_optarg(arg.clone());
            vars::report_name(state, name, *ch, vars::REPORT_STATUS)
        }
        scan::Scan::Presentation { .. } => {
            diagnostic::presentation_row(state, name, result, parsed)
        }
        scan::Scan::End { index } => {
            state.write_counter(*index)?;
            state.write_optarg(None);
            vars::report_name(state, name, vars::QUESTION, vars::FAILURE_STATUS)
        }
    }
}
