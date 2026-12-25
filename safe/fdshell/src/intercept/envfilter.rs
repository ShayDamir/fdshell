// mutants: -C --lib -C --test -C envvars -C --test -C xtrace -- -E 'test(/^intercept::envfilter/) | binary(envvars) | binary(xtrace)'

use builtins::error::Suggestion;
use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::intercept::validation::err_at;
use crate::state::ShellState;
use crate::substitute::PercentArm;
use alloc::vec::Vec;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use super::envfilter_display::rules_text;

mod helpers;
mod parse;
mod values;

pub(crate) fn run_envfilter(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    super::validation::validate_intercept_traced(line, "envfilter", cmdline, cell)?;
    // The patterns expand before the grammar reads them (task #632 R1); the `%`
    // arm is off — no envfilter operand is an fd variable (R2).
    let fields = super::expanded_words(cmdline, PercentArm::Off, cell)?;
    crate::xtrace::trace(b"envfilter", &fields, cell);

    if fields.is_empty() {
        return Err(
            err_at(line, 0, CmdError::EnvfilterNoArgs).attach_opaque(Suggestion(
                "valid flags: --allow, --deny, --list, --clear, --help",
            )),
        );
    }

    let parsed = parse::parse_args(&fields, line)?;

    if parsed.do_clear {
        let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
        state.env_filter.clear();
        return Ok(fields);
    }

    if !parsed.allow_patterns.is_empty() || !parsed.deny_patterns.is_empty() {
        let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
        state.env_filter.allow.extend(parsed.allow_patterns);
        state.env_filter.deny.extend(parsed.deny_patterns);
    }

    if parsed.do_list {
        let state = cell.borrow().change_context(CmdError::Never)?;
        let text = rules_text(&state.env_filter);
        let bytes = text.as_bytes().change_context(CmdError::Never)?;
        sys::OUT
            .write_all(bytes)
            .change_context(CmdError::ListingWriteFailed("envfilter"))?;
    }

    Ok(fields)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
