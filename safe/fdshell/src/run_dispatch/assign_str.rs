// mutants: -C --lib -C --test -C arrays -- -E 'test(/^run_dispatch::/) | binary(arrays)'
//! Bare `NAME=value` assignment storage (the `AssignStr`/`AssignStrs` arms).

use crate::error::cmd::CmdError;
use crate::parse::Assign;
use crate::parse::array_ref;
use crate::state::{ShellState, readonly};
use error_stack::{Report, ResultExt};
use hashbrown::HashMap;
use sys::fork_cell::ForkCell;
use sys::{ImportedStr, ScriptText, ShortCStr, Trace};

/// Expand and store one `NAME=value` word, tracing the value's origin like
/// any shell assignment. The value is expanded with **its own quote mask**
/// (task #217), so a `\<char>` pair written inside quotes keeps its backslash;
/// the mask `substitute_arg` returns is discarded, because the value is
/// stored whole — no field splitting, no pathname expansion. The two array
/// routings below are task #422's (`a[1]=x`, and a plain write to a name the
/// array store holds).
pub(crate) fn set(
    assign: &Assign,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    let (expanded, _) = crate::substitute::substitute_arg(
        &assign.value,
        &assign.mask,
        &assign.spans,
        &mut HashMap::new(),
        cell,
    )
    .change_context(CmdError::Resolve)?;
    let origin = crate::run_origin::assign_origin(&assign.value, text.origin.clone(), cell)?;
    let value = ImportedStr::new(expanded, Trace::at(text.start, origin));
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    // bash's bracket rule (task #422): `a[1]=x` is an **element** write, and a
    // plain write to a name the array store already holds writes element 0
    // (`a=(1 2); a=scalar; echo "${a[@]}"` → `scalar 2`). Every other name keeps
    // the scalar path exactly as it was.
    if let Some((base, index)) = array_ref::split_index_ref(&assign.name) {
        return Ok(store(&mut state, &base, |state| {
            state.set_str_element(&base, index, value)
        }));
    }
    if state.holds_str_array(&assign.name) {
        let name = assign.name.clone();
        return Ok(store(&mut state, &name, |state| {
            state.set_str_element(&name, 0, value)
        }));
    }
    // `a+=x` (task #532): a trailing `+` **appends** when the base holds no
    // array — bash's `a=hello; a+=x` → `hellox`, and `a+=x` on an unset name is
    // the value alone. The `+=(…)` array append is `parse/array_literal`'s, and
    // `a[0]+=x` stays the ordinary name (pinned as measured); the declaration
    // surfaces own their `+=` in the operand walk (task #776).
    //
    // The trailing-`+` test has a **second** owner: `parse/array_literal/words.rs`
    // recognises the same suffix with `ends_with` when it opens the `name+=(…)`
    // region, and has no base value to guard on — so the rule is spelled twice,
    // here with the non-empty-base guard it needs. Change both.
    if let Some(base) = assign.name.strip_suffix(b"+")
        && !base.is_empty()
        && !state.holds_str_array(&base)
    {
        let current = state.scalar_value(&base).cloned().unwrap_or_default();
        let appended = ShortCStr::concat(&[&current, &value.value]);
        return Ok(store(&mut state, &base, |state| {
            state.set_var(
                base.clone(),
                ImportedStr::new(appended, value.trace.clone()),
            )
        }));
    }
    Ok(store(&mut state, &assign.name, |state| {
        state.set_var(assign.name.clone(), value)
    }))
}

/// One write through the door its shape chose, and bash's bare violation line
/// when that door refuses a readonly name (task #732) — the answer is whether the
/// write was refused, which is the statement's status (measured rc 1).
fn store(
    state: &mut ShellState,
    name: &ShortCStr,
    door: impl FnOnce(&mut ShellState) -> bool,
) -> bool {
    if door(state) {
        return false;
    }
    readonly::report(state, name);
    true
}
