//! Running a `name=(w1 w2 …)` statement (task #422). Every element word goes
//! through the ordinary per-word pipeline — substitution, `IFS` splitting,
//! globbing — so bash's element semantics come free: `a=($(echo 1 2))` is two
//! elements, `a=("x y")` one, `a=("*")` one, `a=(*.nonexistent)` the literal
//! pattern. Indices are then sequential from 0, in the order written.
//!
//! The statement's redirections open **after** the application (task #612, bash
//! `A=(1) >d` → `[1] rc=1`): a failing open keeps the array and is converted to
//! status 1 by `failing::pass` at the dispatch arm, which stays unchanged. The
//! block executors open their scope first, on purpose — their body needs it.

// mutants: -C --lib -C --test -C arrays -C --test -C redirect -- -E 'binary(arrays) | binary(redirect)'

use alloc::vec::Vec;

use core::slice;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;
use sys::{ImportedStr, ScriptText, Trace};

use crate::error::cmd::CmdError;
use crate::parse::{ArrayAssign, ArrayWord};
use crate::redirect::RedirectDef;
use crate::state::{ShellState, readonly};

/// Run the whole statement, then leave the state a bare assignment leaves it
/// (`$_` cleared, exit status zeroed — [`super::state::finish_assignment`]), then
/// open the statement's redirect scope and restore it at the statement's end
/// (POSIX #2.4).
pub(crate) fn run(
    assigns: &[ArrayAssign],
    redirects: &[RedirectDef],
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    let mut refused = false;
    for assign in assigns {
        let elements = expand(assign, text, cell)?;
        let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
        let stored = if assign.append {
            state.append_str_array(&assign.name, elements)
        } else {
            state.set_str_array(&assign.name, elements)
        };
        if !stored {
            readonly::report(&state, &assign.name);
            refused = true;
        }
    }
    super::state::finish_assignment(cell, refused)?;
    super::scoped::run(redirects, cell, || Ok(()))
}

/// One region's elements, in the order the words were written, each with the
/// origin its own word earned — the same trace bookkeeping a plain assignment
/// keeps ([`crate::run_origin::assign_origin`]).
fn expand(
    assign: &ArrayAssign,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ImportedStr>, Report<CmdError>> {
    let mut out: Vec<ImportedStr> = Vec::new();
    for word in &assign.elements {
        out.extend(expand_word(word, text, cell)?);
    }
    Ok(out)
}

/// One element word through the argument pipeline: the word's own mask, spans
/// and quoted flag, one element per field the pipeline produces (`a=(x y)` is
/// two elements, `a=("x y")` one).
fn expand_word(
    word: &ArrayWord,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ImportedStr>, Report<CmdError>> {
    let fields = crate::substitute::substitute_args(
        slice::from_ref(&word.text),
        slice::from_ref(&word.mask),
        slice::from_ref(&word.spans),
        slice::from_ref(&word.quoted),
        cell,
    )
    .change_context(CmdError::Resolve)?;
    let origin = crate::run_origin::assign_origin(&word.text, text.origin.clone(), cell)?;
    Ok(fields
        .into_iter()
        .map(|field| ImportedStr::new(field, Trace::at(text.start, origin.clone())))
        .collect())
}
