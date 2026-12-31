// mutants: --include-test fdshell --include-test declare --include-test arith --include-test set_opts
//! Array-element resolution and write-back for arithmetic evaluation
//! (task #872): `name[subscript]` reads through the signed-key store and
//! writes through `ShellState::set_str_element`, so arithmetic and the
//! `a[1]=x` spelling cannot drift. The subscript is evaluated exactly once
//! by the callers; this module only takes the resulting key.

use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::state::{ShellState, readonly};

use super::ast::Ast;
use super::var;

/// Evaluate `name[subscript]`: the subscript once, then the element at the
/// key it answers.
pub(super) fn eval_elem(
    name: &ShortCStr,
    sub: &Ast,
    cell: &ForkCell<ShellState>,
    depth: u32,
) -> Result<i64, Report<ResolveError>> {
    let index = super::eval::eval_ast(sub, cell, depth + 1)?;
    eval_elem_index(name, index, cell, depth)
}

/// The element at a computed key: unset is 0, or the nounset bail naming the
/// array (bash's rule for an unset element, plan task #872). Index 0 falls
/// back to the scalar, the store's one-namespace bridge.
pub(super) fn eval_elem_index(
    name: &ShortCStr,
    index: i64,
    cell: &ForkCell<ShellState>,
    depth: u32,
) -> Result<i64, Report<ResolveError>> {
    let (value, nounset) = {
        let state = crate::substitute::borrow_state(cell)?;
        (
            state.str_element(name, index).cloned().or_else(|| {
                (index == 0)
                    .then(|| state.scalar_value(name))
                    .flatten()
                    .cloned()
            }),
            state.option_on(crate::options::NOUNSET),
        )
    };
    let Some(value) = value else {
        if nounset {
            bail!(ResolveError::UnboundVariable { var: name.clone() });
        }
        return Ok(0);
    };
    var::eval_value(name, &value, cell, depth)
}

/// One arithmetic element write-back, and whether it landed: a readonly name
/// is refused with bash's bare violation line, and the caller answers the
/// expression **0** — the `set_var` rule, mirrored.
pub(super) fn set_elem(
    name: &ShortCStr,
    index: i64,
    value: i64,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<ResolveError>> {
    let mut state = cell
        .borrow_mut()
        .change_context(ResolveError::RefNotFound)?;
    let text = super::render(value)?;
    let imported = sys::ImportedStr::new(text, sys::Trace::boundary(sys::Origin::Shell));
    let stored = state.set_str_element(name, index, imported);
    if !stored {
        readonly::report(&state, name);
    }
    Ok(stored)
}
