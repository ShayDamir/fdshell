// mutants: -C --lib -C --test -C declare -C --test -C read -C --test -C trap -- -E 'test(/^intercept::read::tests::/) | binary(declare) | binary(read) | binary(trap)'

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::state::{ShellState, readonly};
use sys::fork_cell::ForkCell;
use sys::{ImportedStr, Origin, ScriptText, ShortCStr, Trace};

use super::words::all_fields;
use super::words::split_fields;

/// Write the line's values into the variable store: bash's REPLY extension for
/// an empty target list, the field split for named ones, and the array for `-a`.
/// The no-name branch takes the raw line — no trim, no splitting, both are
/// named-target rules (task #604) — and it is this call that guarantees
/// `split_fields` its `num_targets >= 1`; the empty-line bail (EOF/timeout, per
/// kind) is the caller's.
///
/// `assignable` is how many of the collected names the write may touch: bash
/// assigns **in order and stops at the first name it rejects** (`read v x-y`
/// assigns `v`, `read x-y v` assigns nothing), while the split itself is done for
/// the whole list — the rule `collect.rs` owns. Under `-a` the array replaces
/// everything and no name is touched at all.
pub(crate) fn assign_line(
    targets: &[ShortCStr],
    array: Option<&ShortCStr>,
    data: Vec<u8>,
    text: &ScriptText,
    origin: &Origin,
    cell: &ForkCell<ShellState>,
    assignable: usize,
) -> Result<bool, Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Read)?;
    let mut refused = false;
    if let Some(name) = array {
        let ifs = state.ifs.as_bytes().change_context(CmdError::Read)?;
        let elements = import_fields(all_fields(&data, ifs), text, origin)?;
        refused = store_array(&mut state, name, elements);
    } else if targets.is_empty() {
        // The raw line is moved, not copied: `from_vec` inlines it or takes the
        // `Vec` as its `Arc` backing, so no throwaway allocation is paid.
        let value = ShortCStr::from_vec(data).change_context(CmdError::Read)?;
        let reply: ShortCStr = c"REPLY".into();
        refused = store(&mut state, reply, imported(value, text, origin));
    } else {
        let ifs = state.ifs.as_bytes().change_context(CmdError::Read)?;
        // Each owned field is moved into its `ShortCStr`; the iterator hands out
        // exactly `targets.len()` fields, and `assignable <= targets.len()`, so
        // `unwrap_or_default()` keeps the old missing-field-is-empty answer.
        let mut fields = split_fields(&data, targets.len(), ifs).into_iter();
        for name in targets.iter().take(assignable) {
            let field = fields.next().unwrap_or_default();
            let var_name = name.strip_prefix(b"$").unwrap_or_else(|| name.clone());
            let s = ShortCStr::from_vec(field).change_context(CmdError::Read)?;
            refused |= store(&mut state, var_name, imported(s, text, origin));
        }
    }

    Ok(refused)
}

/// The trace origin every `read` write carries: the source's origin at the
/// script text's start (task #604's rule).
fn imported(value: ShortCStr, text: &ScriptText, origin: &Origin) -> ImportedStr {
    ImportedStr::new(value, Trace::at(text.start, origin.clone()))
}

/// One target's write, and bash's bare violation line when a readonly name
/// refuses it (task #732) — the answer is whether it was refused, and `read`
/// answers 1 for the call (measured).
fn store(state: &mut ShellState, name: ShortCStr, value: ImportedStr) -> bool {
    if state.set_var(name.clone(), value) {
        return false;
    }
    readonly::report(state, &name);
    true
}

/// One array write through **the same** gate: `set_str_array` refuses a readonly
/// name, so `read -a` prints bash's line and answers 1 instead of writing
/// silently (measured: `declare -r arr; read -a arr <<< "x y"`).
fn store_array(state: &mut ShellState, name: &ShortCStr, elements: Vec<ImportedStr>) -> bool {
    if state.set_str_array(name, elements) {
        return false;
    }
    readonly::report(state, name);
    true
}

/// The `-a` elements (task #719): bash splits **all** fields, no pad and no
/// head-and-tail, and no name is written because its array branch returns before
/// the name loop. An empty line clears the array, and so does EOF (measured:
/// `arr=()` exists at rc 1).
fn import_fields(
    fields: Vec<Vec<u8>>,
    text: &ScriptText,
    origin: &Origin,
) -> Result<Vec<ImportedStr>, Report<CmdError>> {
    fields
        .into_iter()
        .map(|field| {
            let value = ShortCStr::from_vec(field).change_context(CmdError::Read)?;
            Ok(ImportedStr::new(
                value,
                Trace::at(text.start, origin.clone()),
            ))
        })
        .collect()
}
