// mutants: -C --lib -C --test -C arith -- -E 'binary(arith)'

//! `let expr [expr …]` — evaluate each argument as an arithmetic expression
//! and set the exit status from the last one (bash `let` semantics).
//!
//! Arguments are substituted without IFS splitting or globbing (like bash's
//! `let`), which is why `substitute_text_word` is used per argument rather
//! than `substitute_args`: the `Join::Text` text cut on the `$@` boundaries
//! alone, so a quoted `"$@"` keeps its **word list** (`set -- 3 4; let "x =
//! $@"` evaluates `x = 3`, then `4` — bash parity) and an ordinary argument
//! stays one piece. A cut piece carries the join space preceding the next
//! positional (`x = 3 ` where bash's word list has `x = 3`); arithmetic
//! ignores whitespace, so no observable row differs.

use crate::error::cmd::CmdError;
use crate::parse::CommandLine;
use crate::state::ShellState;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};
use hashbrown::HashMap;
use sys::ExportedFd;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// The expanded list travels back to the frame, so `$_` is the last **expanded**
/// expression.
pub(crate) fn run_let(
    line: &[u8],
    cmdline: &CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Option<Vec<ShortCStr>>, Report<CmdError>> {
    super::validation::validate_intercept_no_builtin(line, "let", cmdline)?;
    // `CommandLine.args` excludes the command word, so every entry is an
    // expression; `args` and `args_mask` are parallel at the same offset.
    if cmdline.args.is_empty() {
        bail!(CmdError::LetExpressionExpected);
    }
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    let mut expanded_args: Vec<ShortCStr> = Vec::new();
    let mut status = 0;
    for (i, arg) in cmdline.args.iter().enumerate() {
        let mask = cmdline.args_mask.get(i).cloned().unwrap_or_default();
        let spans = cmdline.args_span.get(i).cloned().unwrap_or_default();
        let pieces = crate::substitute::substitute_text_word(arg, &mask, &spans, &mut cache, cell)
            .change_context(CmdError::Resolve)?;
        for piece in pieces {
            expanded_args.push(piece.clone());
            let bytes = piece.as_bytes().change_context(CmdError::Resolve)?;
            let value = crate::arith::eval(bytes, cell).change_context(CmdError::Resolve)?;
            status = i32::from(value == 0);
        }
    }
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.set_last_exit(status);
    Ok(Some(expanded_args))
}
