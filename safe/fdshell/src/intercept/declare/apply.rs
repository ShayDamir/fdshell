// mutants: --include-test fdshell --include-test declare --include-test local

//! One operand's meaning (task #732, extended by #800): the operand **list**'s
//! walk and dispatch, and the two arms a word can take — [`plain`] and
//! [`region`].
//!
//! The name is judged **after** expansion, as `export` judges it (task #166's
//! record), and the rejection names the **whole** word with its expanded value —
//! `declare %x=1` answers ``declare: `%x=1': not a valid identifier`` at rc 1
//! while every other operand still applies. `%` and `-` are **not** exempted
//! here (bash rejects `%x`); the option words never reach this code, because
//! [`crate::optparse`] has already parsed them.
//!
//! The order inside a declaration is **value first, mark second**: `declare -r
//! x=1` must succeed, and the gate would refuse its own mark otherwise.

use alloc::vec::Vec;

use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;
use sys::{ImportedStr, ShortCStr};

use crate::array_operand::Operand;
use crate::error::cmd::CmdError;
use crate::state::{ShellState, readonly};

use super::{doors, list, specs::Surface};

/// The named operands, applied in order; the answer is whether one was rejected.
/// A `-p` call lists the names it was given — a claimed region contributes its
/// **name**, since the display form assigns nothing.
pub(super) fn all(
    surface: &Surface,
    letters: &[u8],
    operands: &[Operand],
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    if letters.contains(&b'p') {
        let names: Vec<ShortCStr> = operands
            .iter()
            .map(|operand| operand.name().clone())
            .collect();
        return list::list(surface, letters, &names, cell);
    }
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let mut rejected = false;
    for operand in operands {
        rejected |= match operand {
            Operand::Word(name, value, append) => {
                plain(surface, letters, name, value.clone(), *append, &mut state)
            }
            Operand::Array { name, elements } => {
                region(surface, letters, name, elements, &mut state)
            }
            // Only `local` produces fd operands; the shared walk never does.
            Operand::Fd(..) => true,
        };
    }
    Ok(rejected)
}

/// The plain `NAME[=value]` operand. The answer is whether it was rejected — bash answers 1 for
/// a call with a rejected operand and applies the rest.
fn plain(
    surface: &Surface,
    letters: &[u8],
    name: &ShortCStr,
    value: Option<ImportedStr>,
    append: bool,
    state: &mut ShellState,
) -> bool {
    if append {
        doors::append_rejection(state, surface, name, value.as_ref());
        return true;
    }
    if !doors::accepts(
        state,
        surface,
        name,
        &crate::exports::named(name, value.as_ref(), false),
    ) {
        return true;
    }
    let rejected = match value {
        Some(value) => doors::store(surface, letters, name, value, state),
        None => doors::mark(surface, letters, name, state),
    };
    if letters.contains(&b'r') || surface.marks_readonly {
        state.mark_readonly(name);
    }
    rejected
}

/// The claimed `NAME=(…)` region (task #800). The store door is the **array** store with
/// or without `-a` — bash's region implies the array — the value lands first and
/// the marks second, as the plain arm does, and the refusal line is the **bare**
/// one on every surface: the array door decides, not the surface (measured —
/// `declare -a x=(2)` over a readonly `x` answers ``sh: x: readonly variable``
/// where its scalar door answers the labelled one). The report names the **name**
/// alone, since bash has no row for the shape (it is a parse error there).
fn region(
    surface: &Surface,
    letters: &[u8],
    name: &ShortCStr,
    elements: &[ImportedStr],
    state: &mut ShellState,
) -> bool {
    if !doors::accepts(state, surface, name, name) {
        return true;
    }
    if !state.set_str_array(name, elements.to_vec()) {
        readonly::report(state, name);
        return true;
    }
    if letters.contains(&b'r') || surface.marks_readonly {
        state.mark_readonly(name);
    }
    if letters.contains(&b'x') {
        state.mark_exported(name);
    }
    false
}
