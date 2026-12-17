// mutants: -C --lib -C --test -C declare -C --test -C read -C --test -C trap -- -E 'test(/^intercept::read::tests::/) | binary(declare) | binary(read) | binary(trap)'

use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::state::{ShellState, readonly};
use sys::fork_cell::ForkCell;
use sys::{ImportedStr, Origin, ScriptText, ShortCStr, Trace};

use super::words::split_fields;

/// Write the line's values into the variable store: bash's REPLY extension for
/// an empty target list, the field split for named ones. The no-name branch
/// takes the raw line — no trim, no splitting, both are named-target rules
/// (task #604) — and it is this call that guarantees `split_fields` its
/// `num_targets >= 1`; the empty-line bail (EOF/timeout, per kind) is the
/// caller's.
///
/// `assignable` is how many of the collected names the write may touch: bash
/// assigns **in order and stops at the first name it rejects** (`read v x-y`
/// assigns `v`, `read x-y v` assigns nothing), while the split itself is done for
/// the whole list — the rule `collect.rs` owns.
pub(crate) fn assign_line(
    targets: &[ShortCStr],
    data: &[u8],
    text: &ScriptText,
    origin: &Origin,
    cell: &ForkCell<ShellState>,
    assignable: usize,
) -> Result<bool, Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Read)?;
    let mut refused = false;
    if targets.is_empty() {
        let value = ShortCStr::from_vec(data.to_vec()).change_context(CmdError::Read)?;
        let reply: ShortCStr = c"REPLY".into();
        refused |= store(
            &mut state,
            reply,
            ImportedStr::new(value, Trace::at(text.start, origin.clone())),
        );
    } else {
        let ifs = state.ifs.as_bytes().change_context(CmdError::Read)?;
        let fields = split_fields(data, targets.len(), ifs);
        for (i, name) in targets.iter().enumerate().take(assignable) {
            let field = fields.get(i).map(|v| v.as_slice()).unwrap_or(&[]);
            let var_name = name.strip_prefix(b"$").unwrap_or_else(|| name.clone());
            let s = ShortCStr::from_vec(field.to_vec()).change_context(CmdError::Read)?;
            refused |= store(
                &mut state,
                var_name,
                ImportedStr::new(s, Trace::at(text.start, origin.clone())),
            );
        }
    }

    Ok(refused)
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
