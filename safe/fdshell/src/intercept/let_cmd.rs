// mutants: --include-test fdshell --include-test arith --include-test xtrace

//! `let expr [expr …]` — evaluate each argument as an arithmetic expression
//! and set the exit status from the last one (bash `let` semantics).
//!
//! The arguments are **ordinary words** (measured bash 5.3.20, task #744): the
//! argument pipeline substitutes, IFS-splits and pathname-expands them like any
//! command's words, so `set -- 3 4; let $@` and `set -- "1 2"; let $@` reach
//! bash's word list, `let *` globs, and a quoted `"$@"` keeps its **word list**
//! through the boundaries the splitter cuts (`let "x = $@"` over `3 4`
//! evaluates `x = 3`, then `4`). The braced `"${@}"`/`"${*}"` spellings behave
//! identically to the unbraced ones on this list (task #795). An expansion that
//! yields no words at all — an empty `"$@"`, a `nullglob` no-match — is bash's
//! `expression expected`.

mod help;
use crate::error::cmd::CmdError;
use crate::parse::CommandLine;
use crate::state::ShellState;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// The expanded list travels back to the frame, so `$_` is the last **expanded**
/// expression.
pub(crate) fn run_let(
    line: &[u8],
    cmdline: &CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Option<Vec<ShortCStr>>, Report<CmdError>> {
    super::validation::validate_intercept_no_builtin_traced(line, "let", cmdline, cell)?;
    // `CommandLine.args` excludes the command word, so every entry is an
    // expression; bare `let` has none and bash answers `expression expected`.
    if cmdline.args.is_empty() {
        crate::xtrace::trace_cmd(b"let", cmdline, cell);
        bail!(CmdError::LetExpressionExpected);
    }
    // The expansion re-borrows the `ForkCell` (IFS, `%fd`, the glob options), so
    // it runs **before** the state borrow — never across it (LESSONS: "Never hold
    // a ForkCell borrow across a recursive call that re-borrows").
    let words = crate::substitute::substitute_args(
        &cmdline.args,
        &cmdline.args_mask,
        &cmdline.args_span,
        &cmdline.args_quoted,
        cell,
    )
    .change_context(CmdError::Resolve)?;
    if crate::help_scan::short(&words, b"", b"", b"") {
        crate::help_scan::print(help::HELP);
        cell.borrow_mut()
            .change_context(CmdError::Never)?
            .set_last_exit(2);
        return Ok(Some(words));
    }
    crate::xtrace::trace(b"let", &words, cell);
    // bash's `expression expected` (measured `set --; let "$@"`): nothing to
    // evaluate is a usage error, not an empty expression.
    if words.is_empty() {
        bail!(CmdError::LetExpressionExpected);
    }
    let mut status = 0;
    for word in &words {
        let bytes = word.as_bytes().change_context(CmdError::Resolve)?;
        // No-fold entry: the words arrive already substituted, so a
        // `\<newline>` pair surviving in one (e.g. a single-quoted word) is
        // literal bytes and a syntax error, as in bash.
        let value = crate::arith::eval_no_fold(bytes, cell).change_context(CmdError::Resolve)?;
        status = i32::from(value == 0);
    }
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.set_last_exit(status);
    Ok(Some(words))
}
