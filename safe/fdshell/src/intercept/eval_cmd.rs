// mutants: --include-test fdshell --include-test xtrace

mod help;
use crate::error::cmd::CmdError;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;
use sys::{ScriptText, ShortCStr};

/// `eval`: join the substituted args and run them as a script in this shell.
/// The control and the **substituted** list travel together: the frame call in
/// `try_intercept` lands after this handler returns, so `$_` is the last field
/// `eval` consumed, and the inner run stays inside the `with_eval_frame` rule.
pub(crate) fn run_eval(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<super::Handled, Report<CmdError>> {
    super::validation::validate_intercept_traced(line, "eval", cmdline, cell)?;
    let substituted = crate::substitute::substitute_args(
        &cmdline.args,
        &cmdline.args_mask,
        &cmdline.args_span,
        &cmdline.args_quoted,
        cell,
    )
    .change_context(CmdError::Resolve)?;
    crate::xtrace::trace(
        cmdline.command.as_bytes().unwrap_or(&[]),
        &substituted,
        cell,
    );
    if crate::help_scan::short(&substituted, b"", b"", b"") {
        crate::help_scan::print(help::HELP);
        cell.borrow_mut()
            .change_context(CmdError::Never)?
            .set_last_exit(2);
        return Ok((None, Some(substituted)));
    }
    let script = join_space(&substituted);
    if script.is_empty() {
        let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
        state.set_last_exit(0);
        return Ok((None, Some(substituted)));
    }
    let script_text = ScriptText::new(script, text.start, text.origin.clone());
    let control = super::last_arg_frame::with_eval_frame(cell, || {
        // Count each eval level toward the nesting cap (a self-eval would
        // otherwise recurse through run_script until the stack overflows).
        crate::nest::deeper(cell, CmdError::NestingTooDeep, || {
            crate::script::run_script(&script_text, cell)
        })
    })?;
    Ok((control, Some(substituted)))
}

fn join_space(args: &[ShortCStr]) -> ShortCStr {
    let mut out = ShortCStr::new();
    for (i, arg) in args.iter().enumerate() {
        if i > 0 {
            out.push(c" ");
        }
        out.push(arg);
    }
    out
}

#[cfg(test)]
mod tests;
