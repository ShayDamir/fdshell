// mutants: --include-test set_cmd --include-test set_opts --include-test xtrace

//! The `set` builtin: bash's `set_builtin` walk, applied.
//!
//! Every word is an option word until `--` ends option parsing, a lone `-` ends
//! it after clearing xtrace and verbose, a lone `+` changes nothing, and the
//! first signless word ends it and becomes the first operand — the words behind
//! that become `$1..`. So **every** `set` form is intercepted: a bare `set`
//! lists variables, `-F` lists fd variables, `--stdout-capture-limit` sets the
//! capture cap, `--max-jobs` sets (or, bare, reports) the background-job cap,
//! `-o`/`+o` (alone or inside a cluster) and the POSIX short flags
//! set or clear options, and the operands rebind the positionals. Nothing falls
//! through to external lookup.
//!
//! The parse is [`super::set_scan`], the byte semantics [`super::set_short`],
//! and this file is the driver: validate, assign, trace, apply — the trace
//! reads the expanded operands but still gates on the option state in force
//! before the actions apply (task #782).

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ScriptText;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use super::set_scan::Action;
mod help;

/// `set [option …] [word …]`: `Ok(None)` is a form that ran without the
/// substitution pipeline (its `$_` is the raw last word), `Ok(Some(words))` is
/// an operand form whose expanded list the `$_` frame reports.
pub(crate) fn run_set(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<Vec<ShortCStr>>, Report<CmdError>> {
    // Signed spelling: `set +o` / `set +x` answer help like the `-`
    // forms, with `+o` keeping the kept-value rule (task #875).
    if crate::help_scan::short_signed(&cmdline.args, b"CixeuvHmoF", b"o", b"o") {
        crate::help_scan::print(help::HELP);
        cell.borrow_mut()
            .change_context(CmdError::Never)?
            .set_last_exit(2);
        return Ok(None);
    }
    let Some(first) = cmdline.args.first() else {
        super::validation::validate_intercept_traced(line, "set", cmdline, cell)?;
        crate::xtrace::trace_cmd(b"set", cmdline, cell);
        super::set_list::list_vars(cell)?;
        return Ok(None);
    };
    // A scan or validation failure is a pre-expansion bail: one raw trace.
    let scan = super::set_scan::scan(cmdline).inspect_err(|_report| {
        crate::xtrace::trace_cmd(b"set", cmdline, cell);
    })?;
    super::validation::validate_intercept_traced(line, "set", cmdline, cell)?;
    let consumed = super::set_positional::assign(cmdline, scan.assign_from, text, cell)?;
    trace_set(first, consumed.as_deref().unwrap_or(&cmdline.args), cell);
    for action in &scan.actions {
        apply(action, cell)?;
    }
    cell.borrow_mut()
        .change_context(CmdError::Never)?
        .set_last_exit(0);
    Ok(consumed)
}

/// `set -x` and `set +x` print themselves in both directions — measured bash
/// prints only the `+x` one, the divergence `tests/xtrace.rs` pins — and every
/// other form is traced only when xtrace is already on (`set -xf` does not).
fn trace_set(first: &ShortCStr, args: &[ShortCStr], cell: &ForkCell<ShellState>) {
    if first.eq_bytes(b"-x") || first.eq_bytes(b"+x") {
        crate::xtrace::trace_unconditional(b"set", args, cell);
    } else {
        crate::xtrace::trace(b"set", args, cell);
    }
}

/// Apply one action of the walk, in word order (the helpers report status 0).
fn apply(action: &Action, cell: &ForkCell<ShellState>) -> Result<(), Report<CmdError>> {
    match action {
        Action::Bit { bit, enable } => super::set_short::apply_bit(*bit, *enable, cell),
        Action::Named { name, enable } => super::set_list::run_set_named(name, *enable, cell),
        Action::ListOptions => super::set_list::list_options(cell),
        Action::ListFds => super::set_list::list_fds(cell),
        Action::CaptureLimit { raw } => super::set_limit::run_set_capture_limit(raw, cell),
        Action::MaxJobs { raw } => super::set_limit::run_set_job_limit(raw, cell),
    }
}
