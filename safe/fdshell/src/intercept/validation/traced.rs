// mutants: -C --lib -C --test -C xtrace -- -E 'test(/^intercept::validation::/) | binary(xtrace)'

use error_stack::Report;

use crate::capture::Capture;
use crate::error::cmd::CmdError;
use crate::parse::CommandLine;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

use super::check_captures_not_supported;
use super::validate_intercept;
use super::validate_intercept_no_builtin;

type CmdLine = CommandLine;
type Cell = ForkCell<ShellState>;

/// Run a validation check, tracing the raw words when it fails: a
/// pre-expansion bail keeps the one trace the central call used to print
/// (task #782). An expansion failure traces nothing, so this is the only
/// pre-expansion trace site.
fn traced(
    result: Result<(), Report<CmdError>>,
    command: &'static str,
    cmdline: &CmdLine,
    cell: &Cell,
) -> Result<(), Report<CmdError>> {
    match result {
        Ok(()) => Ok(()),
        Err(report) => {
            crate::xtrace::trace_cmd(command.as_bytes(), cmdline, cell);
            Err(report)
        }
    }
}

pub(crate) fn validate_intercept_traced(
    line: &[u8],
    command: &'static str,
    cmdline: &CmdLine,
    cell: &Cell,
) -> Result<(), Report<CmdError>> {
    traced(
        validate_intercept(line, command, cmdline),
        command,
        cmdline,
        cell,
    )
}

pub(crate) fn validate_intercept_no_builtin_traced(
    line: &[u8],
    command: &'static str,
    cmdline: &CmdLine,
    cell: &Cell,
) -> Result<(), Report<CmdError>> {
    traced(
        validate_intercept_no_builtin(line, command, cmdline),
        command,
        cmdline,
        cell,
    )
}

pub(crate) fn check_captures_traced(
    line: &[u8],
    command: &'static str,
    captures: &[Capture],
    cmdline: &CmdLine,
    cell: &Cell,
) -> Result<(), Report<CmdError>> {
    traced(
        check_captures_not_supported(line, command, captures),
        command,
        cmdline,
        cell,
    )
}
