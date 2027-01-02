// mutants: --include-test fdshell --include-test local
//! One `local` operand's meaning (task #776 split, to keep
//! [`super`] under the 90-LoC cap): the dispatch, the `+=` append arm and
//! the word store.

use error_stack::Report;
use sys::{ImportedStr, ShortCStr};

use crate::array_operand::{Operand, consumed_word};
use crate::error::cmd::local::LocalError;
use crate::ident;
use crate::state::{ShellState, readonly};

/// One operand, applied in order. The readonly check runs **before** `shadow`
/// and before the name rule: a refused `local` takes no shadow, so the outer
/// value stays visible inside the call (measured `local: x: readonly
/// variable`, `[1]`). A rejected name leaves nothing behind, and bash prints
/// one line per rejected operand while the call keeps going. The name judged
/// is the **base** of a `NAME+=value` append (task #776), whose first touch
/// starts from nothing.
pub(super) fn apply(state: &mut ShellState, operand: &Operand) -> Result<bool, Report<LocalError>> {
    if let Operand::Fd(..) = operand {
        return crate::intercept::local::fd::apply_fd(state, operand);
    }
    let name = operand.name();
    if state.is_readonly(name) {
        readonly::report_labelled(state, c"local", name);
        return Ok(true);
    }
    if !ident::is_valid_identifier(name.as_bytes().unwrap_or(&[])) {
        ident::print(&ident::diagnostic(
            &state.program_name.value,
            c"local",
            &consumed_word(operand),
        ));
        return Ok(true);
    }
    let first = state
        .shadow(name)
        .map_err(|report| report.change_context(LocalError::Never))?;
    match operand {
        Operand::Array { elements, .. } => {
            // The array shape takes the **array store** entry away as well
            // (task #532), and `state/frames.rs` puts it back at the return.
            state.remove_str_array(name);
            state.set_str_array(name, elements.clone());
        }
        Operand::Word(_, value, append) if *append => {
            apply_append(state, name, value.clone(), first);
        }
        Operand::Word(_, value, _) => {
            // The word shape takes the array store away too (task #532):
            // `local a=zz` over `a=(1 2)` answers `zz` inside.
            state.remove_str_array(name);
            store(state, name, value.clone());
        }
        // `apply_fd` owns the fd form, above the match.
        Operand::Fd(..) => {}
    }
    Ok(false)
}

/// The `NAME+=value` form (task #776): a first touch starts from nothing —
/// the caller's value and array store are gone, and the environ fallback is
/// not read — while a repeat touch appends onto the frame's current value,
/// element 0 when the frame holds an array. The store goes through [`store`]
/// for the scalar shape, so the export row and the `IFS`/`OPTIND` syncs are
/// the plain form's.
fn apply_append(state: &mut ShellState, name: &ShortCStr, value: Option<ImportedStr>, first: bool) {
    let Some(value) = value else {
        return;
    };
    if first {
        let _ = state.strings.remove(name);
        state.remove_str_array(name);
        store(state, name, Some(value));
        return;
    }
    if state.holds_str_array(name) {
        let current = state
            .elements_of(name)
            .into_iter()
            .next()
            .unwrap_or_default();
        let appended = ShortCStr::concat(&[&current, &value.value]);
        let _ = state.set_str_element(name, 0i64, ImportedStr::new(appended, value.trace.clone()));
        return;
    }
    let current = state
        .strings
        .get(name)
        .map(|v| v.value.clone())
        .unwrap_or_default();
    let appended = ShortCStr::concat(&[&current, &value.value]);
    store(
        state,
        name,
        Some(ImportedStr::new(appended, value.trace.clone())),
    );
}

/// Store one shadowed word: `Some` assigns and exports it (so children forked
/// inside the call see it, as bash), `None` — the declare form `local NAME` —
/// leaves the name unset. The export attribute stays global in bash, so the
/// declare form leaves `exports` untouched.
fn store(state: &mut ShellState, name: &ShortCStr, value: Option<ImportedStr>) {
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
