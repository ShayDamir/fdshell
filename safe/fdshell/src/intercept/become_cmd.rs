// mutants: --include-test fdshell --include-test readme_example
use crate::error::cmd::CmdError;
use crate::parse::CommandLine;
use crate::state::ShellState;
use core::fmt::Write;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;

mod help;

pub(crate) fn run_become(
    line: &[u8],
    cmdline: &CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    run_replace(line, cmdline, "become", cell)
}

/// `exec` with no operands is POSIX's command-omitted rule, with or without
/// redirections: the redirections apply to the shell's own fds, the status is
/// set to `0`, and the shell continues (bash measures `exec; echo rc=$?` as
/// `rc=0` and runs the rest of the script). `become` is fdshell's own verb,
/// with no POSIX counterpart, and keeps its missing-argument error.
pub(crate) fn run_exec(
    line: &[u8],
    cmdline: &CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    if crate::help_scan::short(&cmdline.args, b"cl", b"a", b"") {
        // `--help` at a word start (task #875): the long documentation
        // at rc 2, before any replacement is attempted.
        super::validation::check_captures_not_supported(line, "exec", &cmdline.captures)?;
        crate::help_scan::print(help::HELP);
        let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
        state.set_last_exit(2);
        return Ok(true);
    }
    if cmdline.args.is_empty() {
        super::validation::check_captures_not_supported(line, "exec", &cmdline.captures)?;
        apply_redirects(cmdline, cell)?;
        let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
        state.set_last_exit(0);
        return Ok(true);
    }
    run_replace(line, cmdline, "exec", cell)
}

/// `exec`'s redirections, applied to the shell's own fds; a no-op for an empty list.
fn apply_redirects(
    cmdline: &CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    let opened = crate::redirect::open_redirect_files(&cmdline.redirects, cell)
        .change_context(CmdError::Redirect)?;
    let resolved = crate::redirect::resolve_redirects(&cmdline.redirects, &opened, &[], cell)
        .change_context(CmdError::Redirect)?;
    for r in &resolved {
        r.export().change_context(CmdError::Redirect)?;
    }
    // The cloned local fds in `resolved`/`opened` close on drop; the dup2'd
    // targets stay open in the shell.
    Ok(())
}

fn run_replace(
    line: &[u8],
    cmdline: &CommandLine,
    name: &'static str,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    super::validation::check_captures_not_supported(line, name, &cmdline.captures)?;

    let args = cmdline.args.clone();
    let args_mask = cmdline.args_mask.clone();
    let args_span = cmdline.args_span.clone();
    let args_quoted = cmdline.args_quoted.clone();
    let redirects = &cmdline.redirects;

    match crate::replacer::execute(&args, &args_mask, &args_span, &args_quoted, redirects, cell) {
        Ok(code) => sys::exit(code),
        Err(report) => {
            let _ = writeln!(crate::io::Stderr, "{report:?}");
            sys::exit(report.current_context().exit_code());
        }
    }
}

#[cfg(test)]
mod tests;
