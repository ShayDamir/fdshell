// mutants: --include-test fdshell --include-test pipeline --include-test sockets --include-test hash

use crate::child::{self, Command};
use crate::parse::BuiltinPrefix;
use crate::state::{HashPin, ShellState};
use sys::fork_cell::ForkCell;

/// Best-effort: resolve an external command name (hash table, then PATH)
/// and store the result with its validated fd, so real runs populate the
/// table like bash. A failure here is not an error — the child
/// re-resolves and reports it.
pub(super) fn prehash(cmd: &Command, cell: &ForkCell<ShellState>) {
    if cmd.prefix == BuiltinPrefix::Builtin || cmd.name.contains(b'/') {
        return;
    }
    let resolved = {
        let Ok(state) = cell.borrow() else {
            return;
        };
        if child::dispatch::builtin_first(&cmd.name, &state) {
            return;
        }
        crate::exec::resolve_with_fd(&cmd.name, &state).ok()
    };
    let Some((path, fd)) = resolved else {
        return;
    };
    let Ok(fd) = crate::exec::raise_pin_fd(&fd) else {
        return;
    };
    let Ok(mut state) = cell.borrow_mut() else {
        return;
    };
    // gamma-equivalent: cond.always_true on `if !matches!(` -> `true`; invariant: re-inserting a validated pin with the same path is observably identical — a fresh clone of the same inode; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(cond.always_true, reason = "re-inserting a validated pin with the same path is observably identical — a fresh clone of the same inode", tag = "equivalent")]
    if !matches!(
        state.hash_table.get(&cmd.name),
        Some(pin) if pin.fd.is_some() && pin.path == path
    ) {
        state
            .hash_table
            .insert(cmd.name.clone(), HashPin::validated(path, fd));
    }
}
