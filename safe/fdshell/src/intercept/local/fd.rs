// mutants: --include-test fdshell --include-test local
//! The `%name[=%src]` fd-local form (task #46), split from `apply` for the
//! line budget: the destination goes through the fd scope's first-touch
//! save, so the call's return puts the outer binding back. The declare
//! form clears the binding; the copy form dups the source's descriptor.
//! A bad name or an unset source reports and keeps going, like the other
//! rejected operands.

use error_stack::{Report, ResultExt};
use sys::{ShortCStr, Trace};

use crate::array_operand::{Operand, consumed_word};
use crate::error::cmd::local::LocalError;
use crate::ident;
use crate::state::{FdVar, ShellState};

/// Apply one `%name` operand; the answer is whether it was rejected.
pub(super) fn apply_fd(
    state: &mut ShellState,
    operand: &Operand,
) -> Result<bool, Report<LocalError>> {
    let Operand::Fd(dest, source) = operand else {
        return Ok(false);
    };
    let Some(dest) = strip_percent(dest) else {
        return reject(state, operand);
    };
    let source = match source {
        None => None,
        Some(raw) => match strip_percent(raw) {
            Some(source) => Some(source),
            None => return reject(state, operand),
        },
    };
    match source {
        Some(src) => copy(state, &dest, &src),
        None => {
            state
                .clear_fd_var(&dest)
                .change_context(LocalError::Failed)?;
            Ok(false)
        }
    }
}

/// Dup `src`'s descriptor under `dest`, through the first-touch save.
fn copy(
    state: &mut ShellState,
    dest: &ShortCStr,
    src: &ShortCStr,
) -> Result<bool, Report<LocalError>> {
    let Some((fd, trace)) = dup_source(state, src)? else {
        print_not_set(state, src);
        return Ok(true);
    };
    state
        .set_fd_var(dest.clone(), FdVar { fd, trace })
        .change_context(LocalError::Failed)?;
    Ok(false)
}

/// The source's dup and trace, or `None` when it is unset. The borrow
/// drops before the caller writes `dest`.
fn dup_source(
    state: &ShellState,
    src: &ShortCStr,
) -> Result<Option<(sys::LocalFd, Trace)>, Report<LocalError>> {
    let Some(var) = state.fd_var(src) else {
        return Ok(None);
    };
    let fd = var.fd.try_clone().change_context(LocalError::Failed)?;
    Ok(Some((fd, var.trace.clone())))
}

/// The name after its `%`, when the raw name opens with one and the rest
/// is a valid identifier.
fn strip_percent(raw: &ShortCStr) -> Option<ShortCStr> {
    let stripped = raw.strip_prefix(b"%")?;
    ident::is_valid_identifier(stripped.as_bytes().unwrap_or(&[])).then_some(stripped)
}

/// A rejected `%name` operand: bash's identifier line, named whole.
fn reject(state: &ShellState, operand: &Operand) -> Result<bool, Report<LocalError>> {
    ident::print(&ident::diagnostic(
        &state.program_name.value,
        c"local",
        &consumed_word(operand),
    ));
    Ok(true)
}

fn print_not_set(state: &ShellState, name: &ShortCStr) {
    ident::print(&ShortCStr::concat(&[
        &state.program_name.value,
        &ShortCStr::from(c": local: %"),
        name,
        &ShortCStr::from(c": fd variable not set\n"),
    ]));
}
