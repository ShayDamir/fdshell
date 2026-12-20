// mutants: -C --lib -C --test -C local -- -E 'test(/^intercept::local::/) | binary(local)'
//! `local NAME[=value] …` — string variables scoped to the current function
//! call. A value is expanded with `substitute_arg` and the value word's own
//! quote mask (no IFS splitting, no globbing — the bare-assignment rule, as
//! `run_dispatch/assign_str.rs`), and the name comes from the raw word. A bare
//! `NAME` declares the variable unset for the call; `local` with no arguments
//! lists the call's locals.
//!
//! The shadowed values are restored when the function call returns
//! (`state/frames.rs`), which is why `local` is legal only inside a function.
//!
//! Each operand's name is judged by the identifier rule of `crate::ident`
//! (task #699): a rejected name prints bash's line, leaves no shadow and no
//! store behind, the call's other operands are still applied in order, and the
//! status becomes 1 while the script keeps running. The empty / `%` /
//! leading-`-` names keep the house report of `expand.rs::split_name`, and the
//! `+=` append form is task #776's.

mod expand;
mod list;

use alloc::vec::Vec;
use error_stack::{Report, ResultExt, ensure};
use sys::fork_cell::ForkCell;
use sys::{ImportedStr, ScriptText, ShortCStr};

use crate::error::cmd::CmdError;
use crate::ident;
use crate::parse::CommandLine;
use crate::state::{ShellState, readonly};

pub(crate) fn run_local(
    line: &[u8],
    cmdline: &CommandLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<Vec<ShortCStr>>, Report<CmdError>> {
    super::validation::validate_intercept_no_builtin(line, "local", cmdline)?;
    {
        // A shared borrow, scoped so it is dropped before any later borrow.
        let state = cell.borrow().change_context(CmdError::Never)?;
        ensure!(state.in_frame(), CmdError::LocalOutsideFunction);
    }
    if cmdline.args.is_empty() {
        list::list_locals(cell)?;
        return Ok(Some(Vec::new()));
    }
    let words = expand::expand_words(cmdline, text, cell)?;
    let consumed = consumed_words(&words);
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let mut rejected = false;
    for (name, value) in &words {
        // The readonly check runs **before** `shadow` and before the name rule:
        // a refused `local` takes no shadow, so the outer value stays visible
        // inside the call (measured `local: x: readonly variable`, `[1]`).
        if state.is_readonly(name) {
            readonly::report_labelled(&state, c"local", name);
            rejected = true;
            continue;
        }
        let bytes = name.as_bytes().unwrap_or(&[]);
        if !ident::is_valid_identifier(bytes) {
            // bash prints one line per rejected operand, skips its store and
            // keeps going (measured): the word leaves nothing behind.
            ident::print(&ident::diagnostic(
                &state.program_name.value,
                c"local",
                &named(name, value.as_ref()),
            ));
            rejected = true;
            continue;
        }
        state.shadow(name)?;
        store(&mut state, name, value.clone());
    }
    state.set_last_exit(if rejected { 1 } else { 0 });
    Ok(Some(consumed))
}

/// The words `local` consumed, rebuilt with the **expanded** values, because
/// bash's `$_` is the last argument after expansion (`x=hello` for
/// `local "x=$V"`). A word whose value did not expand rebuilds to the raw word,
/// and a bare name is reported as-is, so the existing pins stay put. Rejected
/// operands count as consumed too — bash measures `$_` as the rejected word.
fn consumed_words(words: &[(ShortCStr, Option<ImportedStr>)]) -> Vec<ShortCStr> {
    words
        .iter()
        .map(|(name, value)| named(name, value.as_ref()))
        .collect()
}

/// The whole word the diagnostic names: the name and the **expanded** value it
/// would have stored (`local x-y=$v` with `v=q` names `x-y=q` — export's
/// convention). A bare operand is the name alone. The export surface keeps its
/// own copy — each surface keeps its own wording (task #692).
fn named(name: &ShortCStr, value: Option<&ImportedStr>) -> ShortCStr {
    let eq: ShortCStr = c"=".into();
    match value {
        Some(v) => ShortCStr::concat(&[name, &eq, &v.value]),
        None => name.clone(),
    }
}

/// Store one shadowed word: `Some` assigns and exports it (so children forked
/// inside the call see it, as bash), `None` — the declare form `local NAME` —
/// leaves the name unset. The export attribute stays global in bash, so the
/// declare form leaves `exports` untouched.
///
/// Both forms take the **array store** entry away as well (task #532): bash's
/// `local a` over `a=(1 2)` answers `[]` inside and `1 2` outside, and
/// `local a=zz` answers `zz` inside — the store is shadowed with the string, and
/// `state/frames.rs` puts it back at the call's return.
fn store(state: &mut ShellState, name: &ShortCStr, value: Option<ImportedStr>) {
    state.remove_str_array(name);
    match value {
        Some(v) => {
            state.set_var(name.clone(), v.clone());
            let _ = state.exports.insert(name.clone(), Some(v));
        }
        None => {
            let _ = state.strings.remove(name);
        }
    }
}

#[cfg(test)]
mod tests;
