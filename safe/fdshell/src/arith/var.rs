// mutants: --include-test fdshell --include-test declare --include-test arith --include-test set_opts
//! Variable resolution and write-back for arithmetic evaluation: unset values
//! are 0 — unless `set -u` bails the read — and empty values are 0; non-empty
//! values are re-evaluated as expressions (bash).

use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::state::{ShellState, readonly};

/// A variable-reference chain longer than this is treated as circular.
const MAX_DEPTH: u32 = 100;

/// An unset variable is 0, or the nounset bail under `set -u`; an empty value
/// is 0; a non-empty value is re-evaluated as an arithmetic expression (bash
/// semantics), with a circularity cap.
pub(super) fn eval_var(
    name: &ShortCStr,
    cell: &ForkCell<ShellState>,
    depth: u32,
) -> Result<i64, Report<ResolveError>> {
    // The borrow must not live across the recursive re-evaluation: the value
    // may itself reference shell state.
    let (value, nounset) = {
        let state = crate::substitute::borrow_state(cell)?;
        (
            state.var_value(name),
            state.option_on(crate::options::NOUNSET),
        )
    };
    let Some(value) = value else {
        if nounset {
            bail!(ResolveError::UnboundVariable { var: name.clone() });
        }
        return Ok(0);
    };
    eval_value(name, &value, cell, depth)
}

/// Re-evaluate a bound value as an arithmetic expression (bash semantics),
/// with a circularity cap. Shared by the scalar read and the array-element
/// read in [`super::elem`], so an element's value re-evaluates exactly the
/// way a scalar's does.
pub(super) fn eval_value(
    name: &ShortCStr,
    value: &ShortCStr,
    cell: &ForkCell<ShellState>,
    depth: u32,
) -> Result<i64, Report<ResolveError>> {
    if value.is_empty() {
        return Ok(0);
    }
    if depth + 1 > MAX_DEPTH {
        bail!(ResolveError::ArithCircular { var: name.clone() });
    }
    let bytes = value.as_bytes().change_context(ResolveError::Never)?;
    match super::eval_body(bytes, cell, depth + 1) {
        Ok(v) => Ok(v),
        Err(report) => {
            // A value that is not a parseable expression is "not an integer";
            // deeper evaluation errors (div-by-zero, …) keep their identity.
            if matches!(report.current_context(), ResolveError::ArithSyntax) {
                bail!(ResolveError::ArithNotInteger { var: name.clone() });
            }
            Err(report)
        }
    }
}

/// One arithmetic write-back, and whether it landed: a readonly name is refused
/// with bash's bare violation line (task #732), and the caller answers the
/// expression **0** so `let x=0` and `((x=0))` report rc 1 like bash measures.
pub(super) fn set_var(
    name: &ShortCStr,
    value: i64,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<ResolveError>> {
    let mut state = cell
        .borrow_mut()
        .change_context(ResolveError::RefNotFound)?;
    let text = super::render(value)?;
    let imported = sys::ImportedStr::new(text, sys::Trace::boundary(sys::Origin::Shell));
    let stored = state.set_var(name.clone(), imported);
    if !stored {
        readonly::report(&state, name);
    }
    Ok(stored)
}
